use crate::{Result, directory, git, snapshot, tr};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MARKER: &[u8] = b"# fon v1\n*\n";

pub(crate) fn ensure_storage(root: &Path) -> Result<()> {
    let store = root.join(".fon");
    if !store.try_exists()? {
        fs::create_dir(&store)?;
        fs::write(store.join(".gitignore"), MARKER)?;
        fs::create_dir(store.join("tasks"))?;
        fs::create_dir(store.join("archive"))?;
    }
    storage(root)?;
    Ok(())
}

pub(crate) fn validate(name: &str) -> Result<()> {
    let upper = name.to_ascii_uppercase();
    let device = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            upper.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        );
    if name.is_empty()
        || name.len() > 48
        || device
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(tr(
            "Use 1–48 letters (A–Z, a–z), digits, dashes or underscores. Start with a letter or digit and avoid device names.",
            "名称请用 1 到 48 个英文字母、数字、短横线或下划线。以字母或数字开头，避开系统设备名。"
        ).into());
    }
    Ok(())
}

pub(crate) fn storage(root: &Path) -> Result<PathBuf> {
    let store = root.join(".fon");
    if !store.try_exists()? {
        return Err(tr(
            "No workspaces here. Run 'mOne new A' in the project root.",
            "没有找到副本。请在项目根目录运行 mOne new A。",
        )
        .into());
    }
    directory(&store)?;
    if fs::read(store.join(".gitignore")).as_deref().ok() != Some(MARKER) {
        return Err(tr(
            "An unrelated .fon directory already exists.",
            "已有同名 .fon 目录，无法识别。",
        )
        .into());
    }
    let tasks = store.join("tasks");
    directory(&tasks)?;
    Ok(tasks)
}

pub struct Task {
    pub(crate) dir: PathBuf,
    pub base: String,
}

pub(crate) fn unused_name<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let used: std::collections::HashSet<_> = names.map(str::to_ascii_lowercase).collect();
    for i in 0..=used.len() {
        let hint = if i < 26 {
            ((b'A' + i as u8) as char).to_string()
        } else {
            format!("work-{}", i + 1)
        };
        if !used.contains(&hint.to_ascii_lowercase()) {
            return hint;
        }
    }
    unreachable!("more candidates than workspaces")
}

impl Task {
    pub fn list(root: &Path) -> Result<Vec<(String, Self)>> {
        if !root.join(".fon").try_exists()? {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(storage(root)?)? {
            let name = entry?
                .file_name()
                .into_string()
                .map_err(|_| tr("Invalid workspace name.", "副本名称无效。"))?;
            if name.starts_with('.') {
                continue;
            }
            let task = Self::open(root, &name)?;
            entries.push((name, task));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    }

    pub fn open(root: &Path, name: &str) -> Result<Self> {
        validate(name)?;
        let dir = storage(root)?.join(name);
        if !dir.try_exists()? {
            return Err(format!("{} {name}", tr("Unknown workspace:", "找不到副本")).into());
        }
        directory(&dir)?;
        directory(&dir.join("work"))?;
        let base = fs::read_to_string(dir.join("base"))?;
        if !crate::native::valid_id(&base) {
            return Err(tr("Invalid base commit record.", "副本记录损坏。").into());
        }
        Ok(Self { dir, base })
    }

    pub fn work(&self) -> PathBuf {
        self.dir.join("work")
    }

    // Written once, even when a new copy reuses an archived copy's name.
    pub(crate) fn created(&self) -> Result<SystemTime> {
        let marker = self.dir.join("base").symlink_metadata()?;
        if !marker.is_file() {
            return Err(tr("Invalid base commit record.", "副本记录损坏。").into());
        }
        Ok(marker.modified()?)
    }

    pub fn patch(&self, other: Option<&Self>) -> Result<Vec<u8>> {
        if other.is_some_and(|task| task.base != self.base) {
            return Err(tr(
                "Choose workspaces with the same base commit.",
                "请选择起点相同的副本。",
            )
            .into());
        }
        if self.native() {
            let (before, after) = self.trees()?;
            return Ok(if let Some(other) = other {
                after.diff(&other.trees()?.1)?
            } else {
                before.diff(&after)?
            }
            .0);
        }
        git::patch(&self.work(), &self.base, other.map(Self::work).as_deref())
    }

    pub fn create(root: &Path, name: &str, parent: Option<&Self>) -> Result<Self> {
        validate(name)?;
        if parent.is_some_and(Task::native) {
            let parent = parent.unwrap();
            snapshot::verify(root, &parent.base)?;
            return snapshot::Start::committed(parent.base.clone()).fork(root, name, Some(parent));
        }
        if !root.join(".git").try_exists()? || !crate::native::available_git() {
            return snapshot::Start::capture(root)?.fork(root, name, parent);
        }
        snapshot::Start::committed(git::clean_head(root)?).fork(root, name, parent)
    }

    pub(crate) fn build(
        root: &Path,
        name: &str,
        base: &str,
        prepare: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<Self> {
        validate(name)?;
        let tasks = storage(root)?;
        let dir = tasks.join(name);
        if dir.try_exists()? {
            return Err(tr(
                "Workspace already exists. Choose a new name.",
                "副本已存在，请换一个名字。",
            )
            .into());
        }
        let temp = tasks.join(format!(".creating-{}", std::process::id()));
        fs::create_dir(&temp)?;
        let dest = temp.join("work");
        let result = (|| -> Result<()> {
            prepare(&dest)?;
            fs::write(temp.join("base"), base)?;
            fs::rename(&temp, &dir)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&temp);
        }
        result?;
        Ok(Self {
            dir,
            base: base.to_owned(),
        })
    }

    pub fn apply(&self, root: &Path, check_only: bool) -> Result<()> {
        let patch = self.patch(None)?;
        self.apply_patch(root, &patch, check_only)
    }

    pub fn apply_reviewed(&self, root: &Path, reviewed: &[u8]) -> Result<()> {
        if self.patch(None)? != reviewed {
            return Err(tr(
                "Workspace changed. Refresh and review again.",
                "副本已变化，请刷新后重新检查。",
            )
            .into());
        }
        self.apply_patch(root, reviewed, false)
    }

    fn apply_patch(&self, root: &Path, patch: &[u8], check_only: bool) -> Result<()> {
        if patch.is_empty() {
            return Err(tr("No changes to apply.", "没有需要写回的改动。").into());
        }
        snapshot::verify(root, &self.base)?;
        if self.native() {
            let (before, after) = self.trees()?;
            if before.diff(&after)?.0 != patch {
                return Err(tr("Review changes again.", "改动已变化，请重新检查。").into());
            }
            return before.apply(root, &after, true, check_only);
        }
        snapshot::check_edits(&self.work(), patch)?;
        git::apply(root, patch, true)?;
        if !check_only {
            git::apply(root, patch, false)?;
        }
        Ok(())
    }

    pub fn archive(self, root: &Path, name: &str) -> Result<PathBuf> {
        let archive = root.join(".fon/archive");
        directory(&archive)?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dest = archive.join(format!("{name}-{stamp}"));
        fs::rename(self.dir, &dest)?;
        Ok(dest)
    }
}
