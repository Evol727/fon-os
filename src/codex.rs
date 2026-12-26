//! Local Codex handoff. Inspect session metadata only, never copy a transcript
//! into the repository or guess a conversation with a global --last.
mod adapter;
mod branch;
pub(crate) mod bridge;
pub(crate) mod local;
pub(crate) mod provider;
pub(crate) mod turn;
use crate::{Result, Task, directory, tr};
use chrono::{DateTime, Local};
use serde::Deserialize;
use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Copy,
    Project,
}

#[derive(Clone, Debug)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub origin: Origin,
    updated: SystemTime,
    file: PathBuf,
    copy_stamp: SystemTime,
    forked_from_id: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "type")]
    kind: String,
    payload: Metadata,
}

#[derive(Deserialize)]
struct Metadata {
    id: String,
    cwd: PathBuf,
    timestamp: String,
    source: String,
    thread_source: Option<String>,
    parent_thread_id: Option<String>,
    forked_from_id: Option<String>,
    runtime_workspace_roots: Option<Vec<PathBuf>>,
}

#[derive(Deserialize)]
struct Title {
    id: String,
    thread_name: String,
}

fn home() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("CODEX_HOME").filter(|s| !s.is_empty()) {
        let path = PathBuf::from(dir);
        return path.is_absolute().then_some(path);
    }
    let dir = PathBuf::from(env::var_os(if cfg!(windows) {
        "USERPROFILE"
    } else {
        "HOME"
    })?);
    dir.is_absolute().then(|| dir.join(".codex"))
}

fn uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

// Compare only to the two known directories. Never follow paths from a log.
fn normalized(path: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(s) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if let Some(unc) = s.strip_prefix(r"UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        return PathBuf::from(s);
    }
    path.to_owned()
}

// Windows can expand short names or change the spelling of a path when
// canonicalizing it. Codex may have recorded the original absolute path.
struct KnownDir {
    canonical: PathBuf,
    original: Option<PathBuf>,
}

impl KnownDir {
    fn new(path: &Path) -> Option<Self> {
        Some(Self {
            canonical: normalized(&path.canonicalize().ok()?),
            original: (cfg!(windows) && path.is_absolute()).then(|| normalized(path)),
        })
    }

    fn matches(&self, recorded: &Path) -> bool {
        let path = normalized(recorded);
        path == self.canonical || self.original.as_ref() == Some(&path)
    }
}

struct Scope {
    project: KnownDir,
    work: KnownDir,
    copy_stamp: SystemTime,
}

impl Scope {
    fn new(root: &Path, task: &Task) -> Option<Self> {
        Some(Self {
            project: KnownDir::new(root)?,
            work: KnownDir::new(&task.work())?,
            copy_stamp: task.created().ok()?,
        })
    }

    fn read(&self, path: &Path) -> Option<Chat> {
        let file = path.symlink_metadata().ok()?;
        if !file.is_file() {
            return None;
        }
        let mut line = Vec::new();
        BufReader::new(fs::File::open(path).ok()?)
            .take(256 * 1024)
            .read_until(b'\n', &mut line)
            .ok()?;
        let header: Header = serde_json::from_slice(&line).ok()?;
        let m = header.payload;
        if header.kind != "session_meta"
            || !uuid(&m.id)
            || !path
                .file_name()?
                .to_str()?
                .ends_with(&format!("-{}.jsonl", m.id))
            || !matches!(
                m.source.as_str(),
                "cli" | "vscode" | "appServer" | "app_server" | "exec"
            )
            || m.thread_source.as_deref().is_some_and(|s| s != "user")
            || m.parent_thread_id.is_some()
        {
            return None;
        }
        let origin = if self.work.matches(&m.cwd) {
            if m.runtime_workspace_roots
                .as_ref()
                .is_some_and(|roots| roots.iter().any(|path| !self.work.matches(path)))
            {
                return None;
            }
            // An archived copy can be replaced by another with the same name.
            if DateTime::parse_from_rfc3339(&m.timestamp)
                .ok()?
                .timestamp_millis()
                < DateTime::<chrono::Utc>::from(self.copy_stamp).timestamp_millis()
            {
                return None;
            }
            Origin::Copy
        } else if self.project.matches(&m.cwd) {
            Origin::Project
        } else {
            return None;
        };
        Some(Chat {
            title: String::new(),
            id: m.id,
            origin,
            updated: file.modified().ok()?,
            file: path.to_owned(),
            copy_stamp: self.copy_stamp,
            forked_from_id: m.forked_from_id,
        })
    }
}

// Only inspect the dated sessions/YYYY/MM/DD layout, newest files first.
// Never traverse archived_sessions, unrelated folders or linked directories.
fn visit(dir: &Path, depth: usize, left: &mut usize, read: &mut impl FnMut(&Path)) {
    if *left == 0 || directory(dir).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let valid = if depth == 3 {
                name.starts_with("rollout-") && name.ends_with(".jsonl")
            } else {
                name.len() == if depth == 0 { 4 } else { 2 }
                    && name.bytes().all(|b| b.is_ascii_digit())
            };
            valid.then(|| entry.path())
        })
        .collect::<Vec<_>>();
    paths.sort_unstable();
    for path in paths.into_iter().rev() {
        if *left == 0 {
            break;
        }
        if depth < 3 {
            visit(&path, depth + 1, left, read);
        } else {
            *left -= 1;
            read(&path);
        }
    }
}

fn load_titles(home: &Path, chats: &mut [Chat]) {
    let path = home.join("session_index.jsonl");
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 8 * 1024 * 1024)
    {
        return;
    }
    let Ok(file) = fs::File::open(path) else {
        return;
    };
    let mut names = chats
        .iter_mut()
        .map(|c| (c.id.as_str(), &mut c.title))
        .collect::<HashMap<_, _>>();
    for line in BufReader::new(file.take(8 * 1024 * 1024))
        .lines()
        .map_while(std::result::Result::ok)
    {
        if let Ok(row) = serde_json::from_str::<Title>(&line) {
            if let Some(title) = names.get_mut(row.id.as_str()) {
                **title = row
                    .thread_name
                    .chars()
                    .filter(|c| {
                        !c.is_control()
                            && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                    .take(100)
                    .collect();
            }
        }
    }
}

pub fn discover(root: &Path, task: &Task) -> Vec<Chat> {
    home().map_or_else(Vec::new, |dir| discover_in(&dir, root, task))
}

pub(crate) fn discover_in(home: &Path, root: &Path, task: &Task) -> Vec<Chat> {
    let Some(scope) = Scope::new(root, task) else {
        return vec![];
    };
    let mut chats = Vec::new();
    let mut remaining = 1024;
    visit(&home.join("sessions"), 0, &mut remaining, &mut |path| {
        if let Some(chat) = scope.read(path) {
            chats.push(chat);
        }
    });
    chats.sort_by_key(|chat| (chat.origin, std::cmp::Reverse(chat.updated)));
    if !chats.is_empty() {
        load_titles(home, &mut chats);
        // The local server can leave a fresh fork untitled. Reuse only the
        // matching original project's label, never another project's title.
        let count = chats.partition_point(|chat| chat.origin == Origin::Copy);
        let (copies, originals) = chats.split_at_mut(count);
        let titles = originals
            .iter()
            .map(|chat| (chat.id.as_str(), chat.title.as_str()))
            .collect::<HashMap<_, _>>();
        for chat in copies.iter_mut().filter(|c| c.title.trim().is_empty()) {
            if let Some(name) = chat.forked_from_id.as_deref().and_then(|id| titles.get(id)) {
                chat.title = (*name).to_owned();
            }
        }
    }
    chats
}

impl Chat {
    // UUIDv7 prefixes are timestamps, often shared by nearby sessions.
    pub fn short_id(&self) -> &str {
        &self.id[self.id.len() - 8..]
    }

    pub fn label(&self) -> &'static str {
        match self.origin {
            Origin::Copy => tr("Resume copy", "继续副本"),
            Origin::Project => tr("Fork project", "接入原项目"),
        }
    }

    pub fn when(&self) -> String {
        DateTime::<Local>::from(self.updated)
            .format("%m-%d %H:%M")
            .to_string()
    }

    pub fn name(&self) -> &str {
        if self.title.trim().is_empty() {
            tr("Untitled chat", "未命名对话")
        } else {
            &self.title
        }
    }

    pub fn configure(&self, root: &Path, task: &Task, cmd: &mut Command) -> Result<()> {
        self.configure_in(home().as_deref(), root, task, cmd, branch::create)
    }

    fn configure_in(
        &self,
        dir: Option<&Path>,
        root: &Path,
        task: &Task,
        cmd: &mut Command,
        fork: impl FnOnce(&str, &Path, &str) -> Result<String>,
    ) -> Result<()> {
        // Recheck only the selection. Don't parse the user's entire index a
        // second time, or accidentally replace a moved chat with a newer one.
        let sessions = dir
            .ok_or(tr("Missing Codex home", "找不到 Codex 配置目录"))?
            .join("sessions");
        let valid = {
            self.file.starts_with(&sessions)
                && self
                    .file
                    .ancestors()
                    .skip(1)
                    .take(4)
                    .all(|p| directory(p).is_ok())
                && Scope::new(root, task)
                    .and_then(|scope| scope.read(&self.file))
                    .is_some_and(|chat| {
                        chat.id == self.id
                            && chat.origin == self.origin
                            && chat.copy_stamp == self.copy_stamp
                    })
        };
        if !valid {
            return Err(tr(
                "Chat or workspace changed. Select again with F7.",
                "对话或副本已变化，请按 F7 重新选择。",
            )
            .into());
        }
        let id = match self.origin {
            Origin::Copy => self.id.clone(),
            Origin::Project => {
                let program = cmd
                    .get_program()
                    .to_str()
                    .ok_or(tr("Invalid Codex path", "Codex 路径无效"))?;
                let work = normalized(&task.work().canonicalize()?);
                let id = fork(program, &work, &self.id)?;
                // The helper has exited. Check that Codex persisted a new
                // thread for this specific source and this exact copy.
                let scope = Scope::new(root, task).ok_or(tr("Missing copy", "找不到副本"))?;
                let mut verified = false;
                let suffix = format!("-{id}.jsonl");
                let mut remaining = 1024;
                visit(&sessions, 0, &mut remaining, &mut |p| {
                    if p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.ends_with(&suffix))
                    {
                        verified = scope.read(p).is_some_and(|chat| {
                            chat.origin == Origin::Copy
                                && chat.id == id
                                && chat.copy_stamp == self.copy_stamp
                                && chat.forked_from_id.as_deref() == Some(self.id.as_str())
                        });
                    }
                });
                if !verified {
                    return Err(tr(
                        "Could not verify the new chat. Refresh with F7.",
                        "未能核对新对话，请按 F7 刷新列表。",
                    )
                    .into());
                }
                id
            }
        };
        cmd.args(["--cd", ".", "resume", &id]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(windows)]
    #[test]
    fn chat_paths_match_only_known_windows_spellings() {
        let root = crate::demo::create_temp_project("MixedCase").unwrap();
        let supplied = root.with_file_name(root.file_name().unwrap().to_ascii_uppercase());
        if supplied.is_dir() {
            let dir = KnownDir::new(&supplied).unwrap();
            assert!(dir.matches(&supplied));
            assert!(dir.matches(&root.canonicalize().unwrap()));
            assert!(!dir.matches(&supplied.join("other")));
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn only_matching_user_chats_can_be_forked_or_resumed() {
        let root = crate::demo::create_temp_project("chat-test").unwrap();
        let home = root.join("test home");
        let sessions = home.join("sessions/2026/12/19");
        let task = Task {
            dir: root.join("copy A"),
            base: "0".repeat(40),
        };
        fs::create_dir_all(task.work()).unwrap();
        fs::write(task.dir.join("base"), &task.base).unwrap();
        fs::create_dir_all(&sessions).unwrap();
        let stamp = chrono::Utc::now().to_rfc3339();
        let id = |i: u8| format!("00000000-1111-4222-8333-{i:012}");
        let record = |n: u8, cwd: &Path| {
            json!({
                "type": "session_meta",
                "payload": { "id": id(n), "source": "vscode", "thread_source":"user", "timestamp":stamp, "cwd": cwd }
            })
        };
        let save = |n, data: serde_json::Value| {
            let path = sessions.join(format!("rollout-2026-12-19T10-00-00-{}.jsonl", id(n)));
            fs::write(&path, format!("{data}\n")).unwrap();
            path
        };
        let copy = save(1, record(1, &task.work()));
        // A fork includes a second, inherited session header. The first wins.
        fs::write(
            &copy,
            format!("{}\n{}\n", record(1, &task.work()), record(2, &root)),
        )
        .unwrap();
        let project = save(2, record(2, &root));
        save(3, record(3, &root.join("copy B")));
        let mut child = record(4, &root);
        child["payload"]["thread_source"] = json!("guardian_review");
        save(4, child);
        let mut stale = record(5, &task.work());
        stale["payload"]["timestamp"] = json!("2000-01-01T00:00:00Z");
        save(5, stale);
        save(6, record(2, &root));
        let mut invalid = record(7, &root);
        invalid["payload"]["id"] = json!("--last");
        save(7, invalid);
        let mut nested = record(8, &root);
        nested["payload"]["source"] = json!({"subagent":{}});
        save(8, nested);
        let mut child = record(9, &root);
        child["payload"]["parent_thread_id"] = json!(id(2));
        save(9, child);
        let mut oversized = record(10, &root);
        oversized["payload"]["oversized"] = json!("a".repeat(256 * 1024));
        save(10, oversized);
        let mut extra = record(13, &task.work());
        extra["payload"]["runtime_workspace_roots"] = json!([task.work(), root]);
        save(13, extra);
        let archived = home.join("archived_sessions");
        fs::create_dir(&archived).unwrap();
        let path = save(11, record(11, &root));
        fs::rename(&path, archived.join(path.file_name().unwrap())).unwrap();
        fs::write(
            home.join("session_index.jsonl"),
            json!({"id":id(2),"thread_name":"体验\n对话\u{202e}"}).to_string(),
        )
        .unwrap();
        let list = discover_in(&home, &root, &task);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].origin, Origin::Copy);
        assert_eq!(list[1].origin, Origin::Project);
        assert_eq!(list[1].title, "体验对话");
        for chat in &list {
            let mut cmd = crate::execution::program(&task, "A", &["codex"]);
            chat.configure_in(Some(&home), &root, &task, &mut cmd, |_, work, source| {
                assert_eq!(source, id(2));
                let mut fork = record(12, work);
                fork["payload"]["forked_from_id"] = json!(source);
                save(12, fork);
                Ok(id(12))
            })
            .unwrap();
            assert_eq!(cmd.get_current_dir(), Some(task.work().as_path()));
            let expected = if chat.origin == Origin::Copy {
                id(1)
            } else {
                id(12)
            };
            assert_eq!(
                cmd.get_args().collect::<Vec<_>>(),
                ["--cd", ".", "resume", &expected]
            );
        }
        assert!(
            discover_in(&home, &root, &task)
                .iter()
                .any(|c| c.id == id(12) && c.title == "体验对话")
        );
        let mut cmd = Command::new("codex");
        // A directory or thread change between confirmation and fork must
        // never cause an implicit blank chat or resume the source in place.
        for other in [id(1), id(2), id(13), id(14)] {
            assert!(
                list[1]
                    .configure_in(Some(&home), &root, &task, &mut cmd, |_, _, _| Ok(other))
                    .is_err()
            );
        }
        fs::remove_file(project).unwrap();
        assert!(
            list[1]
                .configure_in(Some(&home), &root, &task, &mut cmd, |_, _, _| panic!(
                    "invalid chat"
                ))
                .is_err()
        );
        fs::write(copy, format!("{}\n", record(1, &root))).unwrap();
        assert!(
            list[0]
                .configure_in(Some(&home), &root, &task, &mut cmd, |_, _, _| panic!(
                    "invalid chat"
                ))
                .is_err()
        );
        assert_eq!(cmd.get_args().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }
}
