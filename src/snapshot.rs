//! Studio can start from files on disk without committing, staging or
//! initializing the user's project. Only mOne owns the repository in .fon/bases.
use crate::{Result, Task, directory, git, protection, tr, workspace};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Start {
    pub base: String,
    pub local: bool,
}

impl Start {
    pub fn committed(base: String) -> Self {
        Self { base, local: false }
    }

    pub fn capture(root: &Path) -> Result<Self> {
        directory(root)?;
        let git_project = root.join(".git").try_exists()?;
        // Alpha.8 kept plain folders in a private Git repo. Keep resolving
        // those IDs while Git is installed, so pending work reopens in place.
        let legacy = !git_project
            && root.join(".fon/bases/.git").is_dir()
            && !root.join(".fon/native").exists();
        if (!git_project && !legacy) || !crate::native::available_git() {
            validate_location(&root.canonicalize()?, git_project)?;
            return Self::folder(root);
        }
        Self::git_start(root, git_project)
    }

    fn git_start(root: &Path, git_project: bool) -> Result<Self> {
        let origin = if git_project {
            let head = git::revision(root)?;
            git::check_index(root)?;
            if let Some(id) = &head {
                if !git::pending(root)? && !tracked_secrets(root)? {
                    return Ok(Self::committed(id.clone()));
                }
            }
            if !git::output(git::command(root).args(["ls-files", "--unmerged", "-z"]))?.is_empty() {
                return Err(tr(
                    "Resolve Git conflicts before opening this project.",
                    "项目有合并冲突，请先处理冲突再打开。",
                )
                .into());
            }
            head.unwrap_or_else(|| "unborn".into())
        } else {
            validate_location(&root.canonicalize()?, false)?;
            "folder".into()
        };
        workspace::ensure_storage(root)?;
        let repo = root.join(".fon/bases");
        if !repo.try_exists()? {
            git::output(
                git::command(root)
                    .args(["init", "--quiet", "--"])
                    .arg(&repo),
            )?;
        }
        directory(&repo)?;
        directory(&repo.join(".git"))?;
        let tree = capture_tree(root, &repo, git_project)?;
        // Equal files on the same source revision must reopen the same copy.
        // Timestamps live on the task, never in this content identifier.
        let id = git::output(
            git::command(&repo)
                .env("GIT_AUTHOR_NAME", "mOne")
                .env("GIT_COMMITTER_NAME", "mOne")
                .env("GIT_AUTHOR_EMAIL", "snapshot@mOne.invalid")
                .env("GIT_COMMITTER_EMAIL", "snapshot@mOne.invalid")
                .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
                .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
                .args([
                    "commit-tree",
                    &tree,
                    "-m",
                    &format!("mOne local snapshot {origin}"),
                ]),
        )?;
        Ok(Self {
            base: String::from_utf8(id)?.trim().into(),
            local: true,
        })
    }

    pub(crate) fn folder(root: &Path) -> Result<Self> {
        workspace::ensure_storage(root)?;
        let tree = crate::native::Tree::scan(root, true, None)?;
        Ok(Self {
            base: tree.save(root)?,
            local: true,
        })
    }
    pub fn create(&self, root: &Path, name: &str) -> Result<Task> {
        self.fork(root, name, None)
    }

    pub fn fork(&self, root: &Path, name: &str, parent: Option<&Task>) -> Result<Task> {
        workspace::validate(name)?;
        if parent.is_some_and(|p| p.base != self.base) {
            return Err(tr(
                "Source files changed. Restore a save to keep working on an older copy.",
                "原项目已有变化。若要继续旧副本，请从存档恢复。",
            )
            .into());
        }
        workspace::ensure_storage(root)?;
        Task::build(root, name, &self.base, |dest| {
            if self.base.starts_with('n') {
                if let Some(source) = parent {
                    return source.trees()?.1.export(dest);
                }
                return crate::native::Tree::load(root, &self.base)?.export(dest);
            }
            if self.local {
                // Keep the base reachable after a task is archived or Git collects loose objects.
                let repo = root.join(".fon/bases");
                git::output(git::command(&repo).args([
                    "update-ref",
                    &format!("refs/fon/{}", self.base),
                    &self.base,
                ]))?;
                git::checkout_saved(&repo, dest, &self.base)?;
            } else {
                git::checkout(root, dest, &self.base)?;
            }
            if let Some(source) = parent {
                git::apply(dest, &source.patch(None)?, false)?;
            }
            Ok(())
        })
    }
}

fn tracked_secrets(root: &Path) -> Result<bool> {
    let names = git::output(git::command(root).args(["ls-files", "-z"]))?;
    Ok(names.split(|b| *b == 0).any(protection::sensitive_path))
}

fn validate_location(path: &Path, allow_git_root: bool) -> Result<()> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .and_then(|p| fs::canonicalize(p).ok());
    if path.parent().is_none()
        || home.as_ref().is_some_and(|p| p.starts_with(path))
        || path.ancestors().any(|p| {
            ((!allow_git_root || p != path) && p.join(".git").exists())
                || p.file_name().is_some_and(|n| {
                    n.eq_ignore_ascii_case(".fon")
                        || n.eq_ignore_ascii_case(".git")
                        || protection::sensitive(&n.to_string_lossy())
                })
        })
    {
        return Err(tr(
            "Choose a project folder, not a drive, home, protected folder or Git subdirectory.",
            "请选具体的项目目录，避开整盘、用户主目录、敏感目录和 Git 项目内部目录。",
        )
        .into());
    }
    Ok(())
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || name.chars().count() > 100
    {
        return Err(tr(
            "Use a folder name up to 100 characters, without a path.",
            "请填写 1 到 100 字的文件夹名称，不含路径或特殊符号。",
        )
        .into());
    }
    directory(parent)?;
    validate_location(&parent.canonicalize()?.join(name), false)?;
    let folder = parent.join(name);
    match fs::create_dir(&folder) {
        Ok(()) => Ok(folder),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(tr(
            "That name is taken. Open the existing folder or choose a new name.",
            "已有同名文件或目录。请换个名字，或返回选择已有目录。",
        )
        .into()),
        Err(e) => Err(e.into()),
    }
}

fn capture_tree(root: &Path, repo: &Path, git_project: bool) -> Result<String> {
    let db = repo.join(".git");
    let index = db.join(format!("mOne-snapshot-{}", std::process::id()));
    let indexed = || {
        let mut cmd = git::command(root);
        cmd.env("GIT_DIR", &db)
            .env("GIT_WORK_TREE", root)
            .env("GIT_INDEX_FILE", &index)
            .args([
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=/dev/null",
            ]);
        cmd
    };
    let result = (|| {
        git::output(indexed().args(["read-tree", "--empty"]))?;
        let mut list = if git_project {
            git::command(root)
        } else {
            indexed()
        };
        list.args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ]);
        // -x affects only untracked paths. Keep tracked source even under target/.
        for pattern in [
            "/.fon/",
            "node_modules/",
            "target/",
            ".venv/",
            "__pycache__/",
            ".cache/",
            ".codex/",
            ".claude/",
            ".gemini/",
        ] {
            list.args(["-x", pattern]);
        }
        let names = git::output(&mut list)?;
        let visible = visible_paths(root, &names)?;
        if !visible.is_empty() {
            git::stage_paths(indexed, &visible)?;
        }
        let tree = git::output(indexed().arg("write-tree"))?;
        Ok(String::from_utf8(tree)?.trim().to_owned())
    })();
    let _ = fs::remove_file(index);
    result
}

fn visible_paths(root: &Path, names: &[u8]) -> Result<Vec<u8>> {
    let mut visible = Vec::new();
    let mut bytes = 0u64;
    let mut files = 0usize;
    let mut checked = std::collections::HashSet::new();
    for raw in names.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        if protection::sensitive_path(raw) {
            continue;
        }
        let name = std::str::from_utf8(raw)?;
        if name.ends_with('/')
            || name
                .split('/')
                .any(|c| c.eq_ignore_ascii_case(".git") || c.eq_ignore_ascii_case(".fon"))
        {
            return Err(tr(
                "Open one project at a time. Choose a folder without nested repositories.",
                "请选择单个项目，当前文件夹中还有其他仓库。",
            )
            .into());
        }
        let path = root.join(name);
        // A tracked file can have a directory replaced by a link since the
        // last commit. Check parents before looking up the leaf.
        let mut parent = root.to_owned();
        for part in name.split('/').take(name.matches('/').count()) {
            parent.push(part);
            if checked.insert(parent.clone()) {
                match parent.symlink_metadata() {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    _ => directory(&parent)?,
                }
            }
        }
        let meta = match path.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let regular = meta.is_file();
        #[cfg(windows)]
        let regular = {
            use std::os::windows::fs::MetadataExt;
            regular && meta.file_attributes() & 0x400 == 0
        };
        if !regular {
            return Err(format!(
                "{} {name}",
                tr("Unsupported link or special file", "暂不支持链接或特殊文件")
            )
            .into());
        }
        files += 1;
        bytes = bytes.saturating_add(meta.len());
        if files > 20000 || bytes > 512 * 1024 * 1024 {
            return Err(tr("Snapshot exceeds 20,000 files or 512 MiB. Select a smaller folder or use .gitignore.", "快照超过 2 万个文件或 512 MiB。请选择更小的目录，或用 .gitignore 忽略生成文件。").into());
        }
        visible.extend_from_slice(raw);
        visible.push(0);
    }
    Ok(visible)
}

// Saves from older versions still resolve against the original Git repository.
pub fn source(root: &Path, base: &str) -> Result<PathBuf> {
    let repo = root.join(".fon/bases");
    if repo.try_exists()? {
        directory(&repo)?;
        directory(&repo.join(".git"))?;
        let id = git::output(git::command(&repo).args([
            "for-each-ref",
            "--format=%(objectname)",
            &format!("refs/fon/{base}"),
        ]))?;
        if String::from_utf8(id)?.trim() == base {
            return Ok(repo);
        }
    }
    Ok(root.to_owned())
}

pub fn verify(root: &Path, base: &str) -> Result<()> {
    let current = if base.starts_with('n') {
        Some(crate::native::Tree::scan(root, true, None)?.id()?)
    } else if source(root, base)? == root {
        git::check_index(root)?;
        if git::pending(root)? {
            None
        } else {
            git::revision(root)?
        }
    } else {
        Some(Start::git_start(root, root.join(".git").try_exists()?)?.base)
    };
    if current.as_deref() != Some(base) {
        return Err(tr(
            "Original files changed. Reopen the project. Your copy is kept.",
            "原项目已变化，已停止操作并保留副本。请重开项目。",
        )
        .into());
    }
    Ok(())
}

pub fn check_edits(work: &Path, patch: &[u8]) -> Result<()> {
    let paths = git::input(git::command(work).args(["apply", "--numstat", "-z"]), patch)?;
    for row in paths.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let path = row
            .splitn(3, |b| *b == b'\t')
            .nth(2)
            .ok_or("Invalid patch path")?;
        if protection::sensitive_path(path) {
            return Err(tr(
                "Protected file changed. Remove it from the copy before applying.",
                "副本改动包含敏感路径。请先撤销这些改动再写回。",
            )
            .into());
        }
    }
    if patch
        .split(|b| *b == b'\n')
        .any(|l| l == b"new file mode 120000")
    {
        return Err(tr("Cannot apply symbolic links.", "不支持写回符号链接。").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo::create_temp_project, save::Save};

    fn open(root: &Path) -> Task {
        let start = Start::capture(root).unwrap();
        assert!(start.local);
        start.create(root, "A").unwrap()
    }

    #[test]
    fn alpha_eight_plain_folder_preserves_its_pending_copy() {
        let root = create_temp_project("legacy").unwrap();
        fs::write(root.join("file"), "before\n").unwrap();
        let start = Start::git_start(&root, false).unwrap();
        let task = start.create(&root, "A").unwrap();
        fs::write(task.work().join("file"), "after\n").unwrap();
        assert_eq!(Start::capture(&root).unwrap().base, task.base);
        // A native snapshot may have been created on a different machine.
        assert!(Start::folder(&root).unwrap().base.starts_with('n'));
        task.apply(&root, false).unwrap();
        // Legacy copies keep the user's Git checkout line-ending policy.
        let restored = fs::read_to_string(root.join("file")).unwrap();
        assert!(matches!(restored.as_str(), "after\n" | "after\r\n"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_folder_accepts_a_first_file_then_opens_the_next_round() {
        let root = create_temp_project("plain").unwrap();
        let first = open(&root);
        let p = "中文 文件.md";
        fs::write(first.work().join(p), "first\n").unwrap();
        let diff = first.patch(None).unwrap();
        assert!(String::from_utf8_lossy(&diff).contains(p));
        assert!(!root.join(p).exists());
        first.apply_reviewed(&root, &diff).unwrap();
        assert_eq!(fs::read_to_string(root.join(p)).unwrap().trim(), "first");
        let next = Start::capture(&root).unwrap();
        assert_ne!(first.base, next.base);
        let second = next.create(&root, "B").unwrap();
        assert!(second.patch(None).unwrap().is_empty());
        fs::write(second.work().join(p), "second\n").unwrap();
        second.apply(&root, false).unwrap();
        assert_eq!(fs::read_to_string(root.join(p)).unwrap().trim(), "second");
        assert!(!root.join(".git").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_git_project_keeps_unborn_branch_and_user_index() {
        let root = create_temp_project("unborn").unwrap();
        git::output(git::command(&root).args(["init", "-q"])).unwrap();
        fs::write(root.join("file"), "staged\n").unwrap();
        git::output(git::command(&root).args(["add", "file"])).unwrap();
        let index = fs::read(root.join(".git/index")).unwrap();
        fs::write(root.join("file"), "current\n").unwrap();
        let task = open(&root);
        assert_eq!(
            fs::read_to_string(task.work().join("file")).unwrap().trim(),
            "current"
        );
        fs::write(task.work().join("file"), "updated\n").unwrap();
        task.apply(&root, false).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("file")).unwrap().trim(),
            "updated"
        );
        assert_eq!(index, fs::read(root.join(".git/index")).unwrap());
        assert!(git::revision(&root).unwrap().is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dirty_project_edits_only_reviewed_files_and_restores_after_source_changes() {
        let root = create_temp_project("dirty").unwrap();
        git::output(git::command(&root).args(["init", "-q"])).unwrap();
        git::output(git::command(&root).args([
            "-c",
            "user.name=mOne",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "--allow-empty",
            "-qm",
            "start",
        ]))
        .unwrap();
        fs::create_dir(root.join("src")).unwrap();
        let head = git::head(&root).unwrap();
        let file = "src/lib.rs";
        fs::write(root.join(file), "staged\n").unwrap();
        git::output(git::command(&root).args(["add", file])).unwrap();
        let index = fs::read(root.join(".git/index")).unwrap();
        fs::write(root.join(file), "latest\n").unwrap();
        fs::write(root.join("extra.txt"), "mine\n").unwrap();
        fs::write(root.join(".env"), "local\n").unwrap();
        let task = open(&root);
        assert_eq!(Start::capture(&root).unwrap().base, task.base);
        assert!(!task.work().join(".env").exists());
        assert_eq!(
            fs::read_to_string(task.work().join(file)).unwrap().trim(),
            "latest"
        );
        assert!(task.patch(None).unwrap().is_empty());
        let save = Save::before_agent(&root, "A", "test").unwrap();
        fs::write(task.work().join(file), "assistant\n").unwrap();
        let patch = task.patch(None).unwrap();
        assert!(!String::from_utf8_lossy(&patch).contains("extra.txt"));
        fs::write(root.join("extra.txt"), "after opening\n").unwrap();
        assert!(task.apply_reviewed(&root, &patch).is_err());
        assert_eq!(
            fs::read_to_string(root.join(file)).unwrap().trim(),
            "latest"
        );
        fs::write(root.join("extra.txt"), "mine\n").unwrap();
        task.apply_reviewed(&root, &patch).unwrap();
        assert_eq!(
            fs::read_to_string(root.join(file)).unwrap().trim(),
            "assistant"
        );
        assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), "local\n");
        assert_eq!(git::head(&root).unwrap(), head);
        assert_eq!(index, fs::read(root.join(".git/index")).unwrap());
        task.archive(&root, "A").unwrap();
        let restored = save.load(&root, "B").unwrap();
        assert_eq!(
            fs::read_to_string(restored.work().join(file))
                .unwrap()
                .trim(),
            "latest"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ignores_generated_and_private_files_and_blocks_sensitive_writeback() {
        let root = create_temp_project("protected").unwrap();
        fs::write(root.join(".gitignore"), "*.local\n").unwrap();
        fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
        let hidden = [
            "private.local",
            "node_modules/tool/index.js",
            "target/test.exe",
            ".env.test",
            ".codex/settings",
            "id_rsa",
        ];
        for file in hidden {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "keep\n").unwrap();
        }
        let task = open(&root);
        assert!(task.work().join("main.rs").exists());
        for file in hidden {
            assert!(!task.work().join(file).exists(), "{file}");
        }
        fs::write(task.work().join("test.pem"), "should stay local\n").unwrap();
        fs::write(task.work().join("main.rs"), "changed\n").unwrap();
        assert!(task.apply(&root, false).is_err());
        assert!(!root.join("test.pem").exists());
        assert_eq!(
            fs::read_to_string(root.join("main.rs")).unwrap(),
            "fn main() {}\n"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
