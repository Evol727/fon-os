//! A save holds the binary diff against a specific commit plus the expected Git tree.
//! Titles never become paths. A load is only published after verifying the restored tree.
use crate::{Result, Task, directory, git, tr, workspace};
use chrono::{DateTime, Local};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    Manual,
    Quick,
    BeforeAgent(String),
    Demo,
    Legacy,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Save {
    pub id: u64,
    pub name: String,
    pub source: String,
    pub base: String,
    pub reason: Reason,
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
        Self::record(root, source, title, Reason::Manual)
    }

    pub fn quick(root: &Path, source: &str) -> Result<Self> {
        Self::record(root, source, tr("Quick save", "快速存档"), Reason::Quick)
    }

    pub fn before_demo(root: &Path, source: &str) -> Result<Self> {
        Self::record(
            root,
            source,
            tr("Before demo edit", "演示脚本修改前"),
            Reason::Demo,
        )
    }

    pub fn before_agent(root: &Path, source: &str, tool: &str) -> Result<Self> {
        let tool = tool.chars().take(48).collect::<String>();
        validate_title(&tool)?;
        let title = format!("{} {tool}", tr("Before", "启动前"))
            .chars()
            .take(48)
            .collect::<String>();
        Self::record(root, source, &title, Reason::BeforeAgent(tool))
    }

    fn record(root: &Path, source: &str, title: &str, reason: Reason) -> Result<Self> {
        let name = title.trim();
        validate_title(name)?;
        let task = Task::open(root, source)?;
        let work = task.work();
        let (tree, patch) = if task.native() {
            let (before, after) = task.trees()?;
            (after.save(root)?, before.diff(&after)?.0)
        } else {
            let tree = git::snapshot(&work, &task.base)?;
            let patch = git::patch_from_tree(&work, &task.base, tree.clone(), None)?;
            (tree, patch)
        };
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
            reason,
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
            // Keep v1 readable by older releases. Publish the reason with the patch,
            // never infer authority or intent from a user-supplied title.
            let reason = match &save.reason {
                Reason::Manual => "manual".into(),
                Reason::Quick => "quick".into(),
                Reason::BeforeAgent(tool) => format!("agent\t{tool}"),
                Reason::Demo => "demo".into(),
                Reason::Legacy => unreachable!(),
            };
            write_file(&temp, "reason", reason.as_bytes())?;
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
        if !crate::native::valid_id(base)
            || !crate::native::valid_id(tree)
            || base.len() != tree.len()
        {
            return Err(invalid.into());
        }
        workspace::validate(source)?;
        validate_title(name)?;
        let reason = if dir.join("reason").try_exists()? {
            let text = String::from_utf8(read_file(&dir, "reason")?)?;
            match text.as_str() {
                "manual" => Reason::Manual,
                "quick" => Reason::Quick,
                "demo" => Reason::Demo,
                other => {
                    let tool = other.strip_prefix("agent\t").ok_or(invalid)?;
                    validate_title(tool)?;
                    Reason::BeforeAgent(tool.into())
                }
            }
        } else {
            Reason::Legacy
        };
        Ok(Self {
            id,
            source: source.to_string(),
            name: name.to_string(),
            reason,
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
            "Save not found. Run 'mOne saves'.",
            "未找到存档，请查看 mOne saves。",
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

    pub fn before_for(&self, source: Option<&str>) -> bool {
        self.before_edit() && source == Some(&self.source)
    }

    pub fn before_edit(&self) -> bool {
        matches!(self.reason, Reason::BeforeAgent(_) | Reason::Demo)
    }

    pub fn when(&self) -> String {
        i64::try_from(self.id)
            .ok()
            .and_then(DateTime::from_timestamp_millis)
            .filter(|time| time.timestamp() <= 253_402_300_799)
            .map(|time| {
                time.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| tr("Unknown time", "时间未知").into())
    }

    pub fn description(&self) -> String {
        match &self.reason {
            Reason::BeforeAgent(tool) => format!("{} · {tool}", tr("Before AI", "AI 动手前")),
            Reason::Quick => tr("Quick save", "快速存档").into(),
            Reason::Demo => tr("Before AI · simulated edit", "AI 动手前 · 本地模拟").into(),
            Reason::Manual => format!("{} · {}", tr("Manual", "手动"), self.name),
            Reason::Legacy => format!("{} · {}", tr("Legacy", "旧版"), self.name),
        }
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
            if self.base.starts_with('n') {
                let base = crate::native::Tree::load(root, &self.base)?;
                let tree = crate::native::Tree::load(root, &self.tree)?;
                if base.diff(&tree)?.0 != patch {
                    return Err(invalid.into());
                }
                return tree.export(dest);
            }
            let source = crate::snapshot::source(root, &self.base)?;
            git::checkout_saved(&source, dest, &self.base)?;
            git::apply(dest, &patch, false)?;
            if git::snapshot(dest, &self.base)? != self.tree {
                return Err(invalid.into());
            }
            Ok(())
        })
    }
}
