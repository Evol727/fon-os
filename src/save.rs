//! A save holds the binary diff against a specific commit plus the expected Git tree.
//! Titles never become paths. A load is only published after verifying the restored tree.
use crate::{Result, Task, directory, git, tr, workspace};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Save {
    pub id: u64,
    pub name: String,
    pub source: String,
    pub base: String,
    tree: String,
}

fn validate_title(name: &str) -> Result<()> {
    if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err(tr(
            "Use 1–48 characters for the save title.",
            "存档名需要 1 到 48 个字符。",
        )
        .into());
    }
    Ok(())
}

fn saves_dir(root: &Path) -> Result<PathBuf> {
    workspace::storage(root)?;
    let path = root.join(".fon/saves");
    if path.try_exists()? {
        directory(&path)?;
    }
    Ok(path)
}

fn read_file(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = dir.join(name);
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err(tr("Invalid save file.", "存档文件异常。").into());
    }
    Ok(fs::read(path)?)
}

fn write_file(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(dir.join(name))?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl Save {
    pub fn create(root: &Path, source: &str, title: &str) -> Result<Self> {
        let name = title.trim();
        validate_title(name)?;
        let task = Task::open(root, source)?;
        let work = task.work();
        let tree = git::snapshot(&work, &task.base)?;
        let patch = git::patch_from_tree(&work, &task.base, tree.clone(), None)?;
        let saves = saves_dir(root)?;
        match fs::create_dir(&saves) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => directory(&saves)?,
            Err(e) => return Err(e.into()),
        }
        let mut save = Self {
            id: now(),
            source: source.into(),
            name: name.into(),
            base: task.base,
            tree,
        };
        let temp = saves.join(format!(".writing-{}-{}", save.id, std::process::id()));
        fs::create_dir(&temp)?;
        let publish = || -> Result<Self> {
            let header = format!(
                "fon-save-v1\n{}\n{}\n{source}\n{name}\n",
                save.base, save.tree
            );
            write_file(&temp, "info", header.as_bytes())?;
            write_file(&temp, "changes.patch", &patch)?;
            loop {
                let path = saves.join(save.id.to_string());
                if !path.try_exists()? {
                    match fs::rename(&temp, &path) {
                        Ok(()) => return Ok(save),
                        Err(_) if path.try_exists()? => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                save.id += 1;
            }
        };
        let result = publish();
        if result.is_err() {
            let _ = fs::remove_dir_all(temp);
        }
        result
    }

    fn read(saves: &Path, id: u64) -> Result<Self> {
        let dir = saves.join(id.to_string());
        directory(&dir)?;
        let info = String::from_utf8(read_file(&dir, "info")?)?;
        let invalid = tr("Invalid save record.", "存档记录损坏。");
        let fields: Vec<_> = info.lines().collect();
        let ["fon-save-v1", base, tree, source, name] = fields.as_slice() else {
            return Err(invalid.into());
        };
        if !matches!(base.len(), 40 | 64)
            || base.len() != tree.len()
            || !base
                .bytes()
                .chain(tree.bytes())
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid.into());
        }
        workspace::validate(source)?;
        validate_title(name)?;
        Ok(Self {
            id,
            source: source.to_string(),
            name: name.to_string(),
            base: base.to_string(),
            tree: tree.to_string(),
        })
    }

    pub fn list(root: &Path) -> Result<Vec<Self>> {
        if !root.join(".fon").try_exists()? {
            return Ok(vec![]);
        }
        let saves = saves_dir(root)?;
        if !saves.try_exists()? {
            return Ok(vec![]);
        }
        let mut rows = vec![];
        for entry in fs::read_dir(&saves)? {
            let file = entry?.file_name();
            let Ok(id) = file.to_string_lossy().parse::<u64>() else {
                continue;
            };
            if let Ok(save) = Self::read(&saves, id) {
                rows.push(save);
            }
        }
        rows.sort_unstable_by_key(|s| std::cmp::Reverse(s.id));
        Ok(rows)
    }

    pub fn find(root: &Path, query: &str) -> Result<Self> {
        let saves = Self::list(root)?;
        if let Some(saved) = saves.iter().find(|s| s.id.to_string() == query) {
            return Ok(saved.clone());
        }
        let mut matching = saves.into_iter().filter(|s| s.name == query);
        let item = matching.next().ok_or(tr(
            "Save not found. Run 'fon saves'.",
            "未找到存档，请查看 fon saves。",
        ))?;
        if matching.next().is_some() {
            return Err(tr(
                "Several saves have that title. Use the ID.",
                "有同名存档，请使用编号。",
            )
            .into());
        }
        Ok(item)
    }

    pub fn age(&self) -> String {
        let minutes = now().saturating_sub(self.id) / 60_000;
        match minutes {
            0 => tr("just now", "刚刚").into(),
            1..60 => format!("{minutes}{}", tr("m ago", " 分钟前")),
            60..1440 => format!("{}{}", minutes / 60, tr("h ago", " 小时前")),
            _ => format!("{}{}", minutes / 1440, tr("d ago", " 天前")),
        }
    }

    pub fn load(&self, root: &Path, target: &str) -> Result<Task> {
        let saves = saves_dir(root)?;
        let invalid = tr(
            "Save changed or damaged. Load cancelled.",
            "存档有变化或损坏，已取消读档。",
        );
        if Self::read(&saves, self.id)? != *self {
            return Err(invalid.into());
        }
        let patch = read_file(&saves.join(self.id.to_string()), "changes.patch")?;
        Task::build(root, target, &self.base, |dest| {
            git::checkout_saved(root, dest, &self.base)?;
            git::apply(dest, &patch, false)?;
            if git::snapshot(dest, &self.base)? != self.tree {
                return Err(invalid.into());
            }
            Ok(())
        })
    }
}
