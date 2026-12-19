//! Project-local, append-only mailbox and shared memory. Only explicitly
//! addressed data crosses workspaces. Never scrape logs, prompts or files.
use crate::{Result, Task, directory, tr, workspace::validate};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_TEXT: usize = 2048;
const MAX_RECORD: usize = 3072;
const ENV_LIMIT: usize = 12 * 1024;

fn invalid() -> &'static str {
    tr(
        "Invalid or unsafe relay data.",
        "协作记录无效或路径不安全。",
    )
}

fn nonce() -> Result<String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    Ok(format!(
        "{:032x}{:08x}{:016x}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

fn check_id(id: &str) -> Result<()> {
    if id.len() != 56 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid().into());
    }
    Ok(())
}

fn read_file(path: &Path) -> Result<String> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_RECORD as u64 {
        return Err(invalid().into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 || !fon_appcontainer::single_link(path)? {
            return Err(invalid().into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(invalid().into());
        }
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(MAX_RECORD as u64 + 1)
        .read_to_string(&mut text)?;
    if text.len() > MAX_RECORD {
        return Err(invalid().into());
    }
    Ok(text)
}

fn exists(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn record(dir: &Path) -> Result<String> {
    directory(dir)?;
    read_file(&dir.join("data"))
}

// A completed, nonempty directory cannot be replaced by another directory
// rename on Windows or Unix. Racing writers retry at the next sequence.
// A crash before publication leaves only an invisible staging directory.
fn publish(parent: &Path, name: &str, data: &str) -> Result<bool> {
    directory(parent)?;
    let target = parent.join(name);
    if exists(&target)? {
        record(&target)?;
        return Ok(false);
    }
    let temp = parent.join(format!(".writing-{}", nonce()?));
    fs::create_dir(&temp)?;
    let result = (|| {
        let mut file = fs::File::create_new(temp.join("data"))?;
        file.write_all(data.as_bytes())?;
        file.sync_all()?;
        drop(file);
        match fs::rename(&temp, &target) {
            Ok(()) => Ok(true),
            Err(_) if exists(&target)? => {
                record(&target)?;
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(temp.join("data"));
        let _ = fs::remove_dir(temp);
    }
    result
}

// Keep identity separate from the working tree. A fork, restored copy or
// replacement with the same display name gets a new inbox.
fn identity(parent: &Path) -> Result<String> {
    directory(parent)?;
    let dir = parent.join("relay-id");
    if !exists(&dir)? {
        publish(parent, "relay-id", &nonce()?)?;
    }
    let id = record(&dir)?;
    check_id(&id)?;
    Ok(id)
}

pub(crate) struct Endpoint {
    root: PathBuf,
    log: PathBuf,
    project: String,
    name: String,
    id: String,
    base: String,
}

impl Endpoint {
    pub fn open(task: &Task) -> Result<Self> {
        let root = task.dir.ancestors().nth(3).ok_or_else(invalid)?.to_owned();
        let name = task
            .dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?
            .to_owned();
        validate(&name)?;
        let log = root.join(".fon/relay");
        match fs::create_dir(&log) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        let project = identity(&log)?;
        let id = identity(&task.dir)?;
        Ok(Self {
            root,
            log,
            project,
            name,
            id,
            base: task.base.clone(),
        })
    }

    fn latest(&self) -> Result<u64> {
        directory(&self.log)?;
        let mut last = 0;
        for entry in fs::read_dir(&self.log)? {
            let file = entry?.file_name();
            let name = file.to_str().ok_or_else(invalid)?;
            if name == "relay-id" || name.starts_with(".writing-") {
                continue;
            }
            let n = name.parse::<u64>()?;
            if n == 0 || n.to_string() != name {
                return Err(invalid().into());
            }
            last = last.max(n);
        }
        Ok(last)
    }

    fn post(&self, kind: &str, target: &str, text: &str) -> Result<Post> {
        let text = text.trim();
        check_text(text)?;
        let dest = match kind {
            "send" => identity(&Task::open(&self.root, target)?.dir)?,
            "share" => {
                check_key(target)?;
                "-".into()
            }
            _ => return Err(invalid().into()),
        };
        let data = format!(
            "{}\t{}\t{}\t{}\t{kind}\t{target}\t{dest}\t{text}",
            self.project, self.name, self.id, self.base
        );
        Ok(Post { data })
    }

    fn commit(&self, post: Post) -> Result<u64> {
        let active = Task::open(&self.root, &self.name)?;
        if identity(&active.dir)? != self.id || identity(&self.log)? != self.project {
            return Err(tr(
                "Workspace changed. Message cancelled.",
                "副本已变更，消息未发送。",
            )
            .into());
        }
        let mut seq = self.latest()?;
        loop {
            seq = seq.checked_add(1).ok_or_else(invalid)?;
            if publish(&self.log, &seq.to_string(), &post.data)? {
                return Ok(seq);
            }
        }
    }

    fn context(&self, after: u64) -> Result<Context> {
        let cursor = self.latest()?;
        if after > cursor {
            return Err(tr(
                "Cursor is ahead of this project.",
                "序号超出了本项目的记录范围。",
            )
            .into());
        }
        let mut events = Vec::new();
        let mut memory = BTreeMap::new();
        for seq in 1..=cursor {
            let data = record(&self.log.join(seq.to_string()))?;
            let parts = data.split('\t').collect::<Vec<_>>();
            let [project, from, sender, base, kind, target, dest, text] = parts.as_slice() else {
                return Err(invalid().into());
            };
            if *project != self.project
                || !matches!(base.len(), 40 | 64)
                || !base.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(invalid().into());
            }
            validate(from)?;
            check_id(sender)?;
            check_text(text)?;
            let entry = Entry {
                seq,
                from: from.to_string(),
                sender: sender.to_string(),
                base: base.to_string(),
                text: text.to_string(),
                key: None,
            };
            match *kind {
                "send" => {
                    validate(target)?;
                    check_id(dest)?;
                    if *dest == self.id && seq > after {
                        events.push(entry);
                    }
                }
                "share" if *dest == "-" => {
                    check_key(target)?;
                    memory.insert(
                        target.to_string(),
                        Entry {
                            key: Some(target.to_string()),
                            ..entry
                        },
                    );
                }
                _ => return Err(invalid().into()),
            }
        }
        events.extend(memory.into_values());
        events.sort_unstable_by_key(|item| item.seq);
        Ok(Context { cursor, events })
    }

    pub fn entries(&self) -> Result<Vec<Entry>> {
        let mut entries = self.context(0)?.events;
        entries.reverse();
        Ok(entries)
    }

    pub fn write(&self, kind: &str, target: &str, value: &str) -> Result<u64> {
        self.commit(self.post(kind, target, value)?)
    }

    fn json(&self, after: u64, bounded: bool) -> Result<String> {
        let ctx = self.context(after)?;
        let mut messages = Vec::new();
        let mut memory = Vec::new();
        let mut remaining = ENV_LIMIT - 512;
        let mut truncated = false;
        for event in ctx.events.iter().rev() {
            let value = format!(
                r#"{{"seq":{},"from":"{}","sender":"{}","base":"{}","value":"{}"}}"#,
                event.seq,
                event.from,
                event.sender,
                event.base,
                event.text.replace('\\', "\\\\").replace('"', "\\\"")
            );
            let (out, json) = match &event.key {
                Some(key) => (&mut memory, format!(r#""{key}":{value}"#)),
                None => (&mut messages, value),
            };
            if bounded && json.len() + 1 > remaining {
                truncated = true;
                break;
            }
            remaining = remaining.saturating_sub(json.len() + 1);
            out.push(json);
        }
        messages.reverse();
        memory.reverse();
        Ok(format!(
            r#"{{"version":1,"project":"{}","task":"{}","instance":"{}","cursor":{},"truncated":{},"messages":[{}],"memory":{{{}}}}}"#,
            self.project,
            self.name,
            self.id,
            ctx.cursor,
            truncated,
            messages.join(","),
            memory.join(",")
        ))
    }
}

pub(crate) struct Post {
    data: String,
}

struct Context {
    cursor: u64,
    events: Vec<Entry>,
}

pub struct Entry {
    pub seq: u64,
    pub from: String,
    sender: String,
    pub base: String,
    pub text: String,
    pub key: Option<String>,
}

fn check_key(key: &str) -> Result<()> {
    if key.is_empty()
        || key.len() > 64
        || !key.as_bytes()[0].is_ascii_alphanumeric()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || matches!(key, "constructor" | "prototype")
        || sensitive(&format!("{key}="))
    {
        return Err(invalid().into());
    }
    Ok(())
}

fn sensitive(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let compact = lower.replace([' ', '\'', '"', '-', '_'], "");
    [
        "password",
        "passwd",
        "apikey",
        "accesstoken",
        "secret",
        "privatekey",
        "authorization:",
        "bearer",
        "token=",
        "token:",
        "密码",
        "密钥",
    ]
    .iter()
    .any(|p| compact.contains(p))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
            .any(|word| {
                ["sk-", "ghp_", "github_pat_", "xoxb-", "akia", "eyjh"]
                    .iter()
                    .any(|p| word.starts_with(p))
            })
}

fn check_text(text: &str) -> Result<()> {
    if text.is_empty()
        || text.len() > MAX_TEXT
        || text.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(tr(
            "Use one line of 1–2048 UTF-8 bytes.",
            "请使用单行文字，长度为 1 到 2048 个 UTF-8 字节。",
        )
        .into());
    }
    if sensitive(text) {
        return Err(tr(
            "Possible credential. Nothing shared.",
            "疑似含凭据，已拒绝共享。",
        )
        .into());
    }
    Ok(())
}

fn inside_workspace(cwd: &Path) -> Option<(&Path, &str)> {
    for work in cwd.ancestors() {
        if work.file_name().is_some_and(|n| n == "work") {
            let slot = work.parent()?;
            let tasks = slot.parent()?;
            let store = tasks.parent()?;
            if tasks.file_name()? == "tasks" && store.file_name()? == ".fon" {
                return Some((store.parent()?, slot.file_name()?.to_str()?));
            }
        }
    }
    None
}

pub fn cli(cwd: &Path, args: &[&str]) -> Result<()> {
    let usage = tr(
        "Use send [FROM] TO TEXT, share [FROM] KEY VALUE, or context [TASK] [--after ID].",
        "用法  send [来源] 目标 内容、share [来源] 键 值、context [副本] [--after 序号]。副本内自动识别来源。",
    );
    let (root, name, rest) = if let Some((root, name)) = inside_workspace(cwd) {
        (root, name, &args[1..])
    } else {
        let [_, name, rest @ ..] = args else {
            return Err(usage.into());
        };
        (cwd, *name, rest)
    };
    let endpoint = Endpoint::open(&Task::open(root, name)?)?;
    match (args[0], rest) {
        ("context", []) => println!("{}", endpoint.json(0, false)?),
        ("context", ["--after", cursor]) => println!("{}", endpoint.json(cursor.parse()?, false)?),
        (op @ ("send" | "share"), [target, text]) => {
            println!("{}", endpoint.write(op, target, text)?);
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}

// One explicit result per invocation. The program supplies only the destination
// and data. Fon binds the author to the workspace before starting the process.
pub struct Outbox {
    endpoint: Endpoint,
    path: PathBuf,
}

impl Outbox {
    pub fn new(task: &Task, dir: &Path, cmd: &mut Command) -> Result<Self> {
        let endpoint = Endpoint::open(task)?;
        let path = dir.join(format!(".fon-out-{}", nonce()?));
        if exists(&path)? {
            return Err(invalid().into());
        }
        cmd.env("FON_CONTEXT", endpoint.json(0, true)?);
        if dir == task.dir {
            cmd.env("FON_CLI", std::env::current_exe()?);
        }
        if cfg!(windows) || dir == task.dir {
            cmd.env("FON_OUTBOX", &path);
        } else {
            cmd.env(
                "FON_OUTBOX",
                Path::new("/work").join(path.file_name().ok_or_else(invalid)?),
            );
        }
        Ok(Self { endpoint, path })
    }

    pub fn take(&self) -> Result<Option<Post>> {
        directory(self.path.parent().ok_or_else(invalid)?)?;
        if !exists(&self.path)? {
            return Ok(None);
        }
        let data = read_file(&self.path)?;
        fs::remove_file(&self.path)?;
        let line = data
            .strip_suffix("\r\n")
            .or_else(|| data.strip_suffix('\n'))
            .unwrap_or(&data);
        let mut parts = line.trim_start_matches('\u{feff}').splitn(3, ' ');
        let (Some(kind), Some(target), Some(text)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid().into());
        };
        self.endpoint.post(kind, target, text).map(Some)
    }

    pub fn commit(&self, post: Post) -> Result<()> {
        self.endpoint.commit(post)?;
        Ok(())
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        // No recursion. In particular never follow a child-supplied directory.
        if self.path.parent().is_some_and(|p| directory(p).is_ok()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
