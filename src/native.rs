//! Immutable, content-addressed folder saves. The diff is a review document,
//! never parsed as a list of filesystem operations.
use crate::{Result, Task, directory, git, protection, tr, workspace};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 128 * 1024 * 1024;
const COUNT: usize = 20_000;
const RULES: u64 = 1024 * 1024;
fn invalid() -> &'static str {
    tr(
        "Unsafe or damaged folder snapshot.",
        "文件快照损坏或包含不安全的路径。",
    )
}
fn conflict() -> &'static str {
    tr(
        "Files changed. Review the copy again.",
        "文件已变化，请重新查看副本。",
    )
}
fn limit() -> &'static str {
    tr(
        "Folder exceeds 20,000 files or 128 MiB.",
        "文件夹超过 2 万个文件或 128 MiB，请排除生成目录。",
    )
}

pub fn available_git() -> bool {
    crate::agent::resolve(if cfg!(windows) { "git.exe" } else { "git" }).is_some()
}
pub fn valid_id(id: &str) -> bool {
    let raw = id.strip_prefix('n').unwrap_or(id);
    (raw.len() == 64 || (id.len() == 40 && raw.len() == 40))
        && raw.bytes().all(|b| b.is_ascii_hexdigit())
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn unique(dir: &Path, prefix: &str) -> Result<PathBuf> {
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|_| "No random source")?;
    Ok(dir.join(format!(".{prefix}-{:032x}", u128::from_le_bytes(nonce))))
}
fn generated(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "node_modules" | "target" | ".venv" | "__pycache__" | ".cache"
    )
}
fn validate(name: &str) -> Result<()> {
    for part in name.split('/') {
        let base = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            || part.chars().any(char::is_control)
            || part.eq_ignore_ascii_case(".fon")
            || part.eq_ignore_ascii_case(".git")
            || protection::sensitive(part)
            || generated(part)
            || matches!(
                base.as_str(),
                "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || matches!(
                base.as_bytes(),
                [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
            )
            || (cfg!(windows) && part.contains('~') && part.contains(|c: char| c.is_ascii_digit()))
        {
            return Err(invalid().into());
        }
    }
    Ok(())
}
fn regular(path: &Path) -> Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
    if !m.is_file() {
        return Err(invalid().into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 || !mone_appcontainer::single_link(path)? {
            return Err(invalid().into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err(invalid().into());
        }
    }
    Ok(m)
}
fn read(path: &Path, budget: u64) -> Result<Vec<u8>> {
    if regular(path)?.len() > budget {
        return Err(limit().into());
    }
    let mut data = vec![];
    fs::File::open(path)?
        .take(budget + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > budget {
        return Err(limit().into());
    }
    Ok(data)
}
fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn parents(root: &Path, name: &str, create: bool) -> Result<bool> {
    directory(root)?;
    validate(name)?;
    let mut p = root.to_path_buf();
    for part in name.split('/').take(name.matches('/').count()) {
        p.push(part);
        if !exists(&p)? {
            if !create {
                return Ok(false);
            }
            fs::create_dir(&p)?;
        }
        directory(&p)?;
        if exists(&p.join(".git"))? {
            return Err(invalid().into());
        }
    }
    Ok(true)
}
#[derive(PartialEq, Eq)]
struct Blob {
    data: Vec<u8>,
    exec: bool,
}
impl Blob {
    fn open(path: &Path, budget: u64) -> Result<Self> {
        let data = read(path, budget)?;
        #[cfg(unix)]
        let exec = {
            use std::os::unix::fs::PermissionsExt;
            regular(path)?.permissions().mode() & 0o111 != 0
        };
        #[cfg(not(unix))]
        let exec = false;
        Ok(Self { data, exec })
    }
    fn create(&self, path: &Path) -> Result<()> {
        let mut file = fs::File::create_new(path)?;
        let result = (|| -> Result<()> {
            file.write_all(&self.data)?;
            #[cfg(unix)]
            if self.exec {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o755))?;
            }
            file.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            drop(file);
            let _ = fs::remove_file(path);
        }
        result
    }
}
type Manifest = BTreeMap<String, (String, bool)>;
#[derive(Default, PartialEq, Eq)]
pub struct Tree(BTreeMap<String, Blob>);
impl Tree {
    // Only the source may contain .fon, private files, or repository metadata.
    // Existing paths remain tracked even if a new ignore rule would hide them.
    pub fn scan(root: &Path, source: bool, base: Option<&Tree>) -> Result<Self> {
        let mut tree = Tree::default();
        let mut budget = LIMIT;
        tree.walk(root, root, source, &mut vec![], &mut budget)?;
        if let Some(old) = base {
            for name in old.0.keys() {
                if !tree.0.contains_key(name)
                    && parents(root, name, false)?
                    && exists(&root.join(name))?
                {
                    tree.insert(root, name, &mut budget)?;
                }
            }
        }
        Ok(tree)
    }
    fn insert(&mut self, root: &Path, name: &str, budget: &mut u64) -> Result<()> {
        validate(name)?;
        if self.0.len() >= COUNT {
            return Err(limit().into());
        }
        let blob = Blob::open(&root.join(name), *budget)?;
        *budget -= blob.data.len() as u64;
        self.0.insert(name.into(), blob);
        Ok(())
    }
    fn walk(
        &mut self,
        root: &Path,
        dir: &Path,
        source: bool,
        rules: &mut Vec<Gitignore>,
        budget: &mut u64,
    ) -> Result<()> {
        directory(dir)?;
        if dir != root && exists(&dir.join(".git"))? {
            return Err(invalid().into());
        }
        if dir.strip_prefix(root)?.components().count() > 100 {
            return Err(limit().into());
        }
        let ignore = dir.join(".gitignore");
        let here = exists(&ignore)?;
        if here {
            let mut b = GitignoreBuilder::new(dir);
            for line in std::str::from_utf8(&read(&ignore, RULES)?)?.lines() {
                b.add_line(None, line)?;
            }
            rules.push(b.build()?);
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file = entry.file_name().into_string().map_err(|_| invalid())?;
            if source
                && (protection::sensitive(&file)
                    || file.eq_ignore_ascii_case(".fon")
                    || file.eq_ignore_ascii_case(".git"))
            {
                continue;
            }
            if generated(&file) {
                continue;
            }
            let is_dir = entry.file_type()?.is_dir();
            if !file.eq_ignore_ascii_case(".gitignore")
                && rules
                    .iter()
                    .rev()
                    .map(|g| g.matched(&path, is_dir))
                    .find(|m| !m.is_none())
                    .is_some_and(|m| m.is_ignore())
            {
                continue;
            }
            let rel = path
                .strip_prefix(root)?
                .to_str()
                .ok_or_else(invalid)?
                .replace(std::path::MAIN_SEPARATOR, "/");
            validate(&rel)?;
            if is_dir {
                self.walk(root, &path, source, rules, budget)?;
            } else {
                self.insert(root, &rel, budget)?;
            }
        }
        if here {
            rules.pop();
        }
        Ok(())
    }
    fn manifest(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(
            &self
                .0
                .iter()
                .map(|(k, v)| (k.clone(), (digest(&v.data), v.exec)))
                .collect::<Manifest>(),
        )?)
    }
    pub fn id(&self) -> Result<String> {
        Ok(format!("n{}", digest(&self.manifest()?)))
    }
    fn store(root: &Path) -> Result<PathBuf> {
        workspace::storage(root)?;
        let dir = root.join(".fon/native");
        if !exists(&dir)? {
            fs::create_dir(&dir)?;
        }
        directory(&dir)?;
        Ok(dir)
    }
    pub fn save(&self, root: &Path) -> Result<String> {
        let dir = Self::store(root)?;
        let publish = |name: &str, data: &[u8]| -> Result<()> {
            let path = dir.join(name);
            if exists(&path)? {
                if read(&path, LIMIT)? != data {
                    return Err(invalid().into());
                }
            } else {
                let temp = unique(&dir, "saving")?;
                let mut file = fs::File::create_new(&temp)?;
                let result = file.write_all(data).and_then(|()| file.sync_all());
                drop(file);
                if let Err(e) = result.and_then(|()| fs::rename(&temp, &path)) {
                    let _ = fs::remove_file(&temp);
                    if !exists(&path)? || read(&path, LIMIT)? != data {
                        return Err(e.into());
                    }
                }
            }
            Ok(())
        };
        let manifest = self.manifest()?;
        if manifest.len() > 16 * 1024 * 1024 {
            return Err(limit().into());
        }
        let id = format!("n{}", digest(&manifest));
        for blob in self.0.values() {
            publish(&digest(&blob.data), &blob.data)?;
        }
        publish(&id, &manifest)?;
        Ok(id)
    }
    pub fn load(root: &Path, id: &str) -> Result<Self> {
        if !id.starts_with('n') || !valid_id(id) {
            return Err(invalid().into());
        }
        let dir = Self::store(root)?;
        let manifest = read(&dir.join(id), 16 * 1024 * 1024)?;
        if digest(&manifest) != id[1..] {
            return Err(invalid().into());
        }
        let files: Manifest = serde_json::from_slice(&manifest)?;
        if files.len() > COUNT {
            return Err(limit().into());
        }
        let mut tree = Self::default();
        let mut budget = LIMIT;
        for (path, (hash, exec)) in files {
            validate(&path)?;
            if hash.len() != 64 || !valid_id(&hash) {
                return Err(invalid().into());
            }
            let data = read(&dir.join(&hash), budget)?;
            if digest(&data) != hash {
                return Err(invalid().into());
            }
            budget -= data.len() as u64;
            tree.0.insert(path, Blob { data, exec });
        }
        Ok(tree)
    }
    pub fn export(&self, dest: &Path) -> Result<()> {
        if !exists(dest)? {
            fs::create_dir(dest)?;
        }
        directory(dest)?;
        for (name, blob) in &self.0 {
            parents(dest, name, true)?;
            blob.create(&dest.join(name))?;
        }
        Ok(())
    }
    fn changed<'a>(&'a self, to: &'a Self) -> BTreeSet<&'a str> {
        self.0
            .keys()
            .chain(to.0.keys())
            .filter(|n| self.0.get(*n) != to.0.get(*n))
            .map(String::as_str)
            .collect()
    }
    pub fn diff(&self, to: &Self) -> Result<(Vec<u8>, git::Stats)> {
        let mut out = Vec::new();
        let mut stats = git::Stats::default();
        for name in self.changed(to) {
            let a = self.0.get(name);
            let b = to.0.get(name);
            let key = |v: Option<&Blob>| v.map_or_else(|| "0".repeat(64), |f| digest(&f.data));
            let mode = |v: Option<&Blob>| {
                if v.is_some_and(|v| v.exec) {
                    "100755"
                } else {
                    "100644"
                }
            };
            writeln!(out, "diff --git a/{name} b/{name}")?;
            if a.is_none() {
                writeln!(out, "new file mode {}", mode(b))?;
            } else if b.is_none() {
                writeln!(out, "deleted file mode {}", mode(a))?;
            } else if mode(a) != mode(b) {
                writeln!(out, "old mode {}\nnew mode {}", mode(a), mode(b))?;
            }
            writeln!(out, "index {}..{}", key(a), key(b))?;
            stats.files += 1;
            fn text(file: Option<&Blob>) -> Option<&str> {
                let Some(blob) = file else { return Some("") };
                if blob.data.len() > 2 * 1024 * 1024
                    || blob.data.contains(&0)
                    || blob.data.split(|b| *b == b'\n').take(20001).count() > 20000
                {
                    return None;
                }
                std::str::from_utf8(&blob.data).ok()
            }
            if let (Some(left), Some(right)) = (text(a), text(b)) {
                let diff = similar::TextDiff::configure()
                    .algorithm(similar::Algorithm::Patience)
                    .diff_lines(left, right);
                for line in diff.iter_all_changes() {
                    match line.tag() {
                        similar::ChangeTag::Insert => stats.added += 1,
                        similar::ChangeTag::Delete => stats.removed += 1,
                        _ => (),
                    }
                }
                diff.unified_diff()
                    .header(&format!("a/{name}"), &format!("b/{name}"))
                    .to_writer(&mut out)?;
            } else {
                writeln!(
                    out,
                    "Binary or large file: {} -> {} bytes",
                    a.map_or(0, |v| v.data.len()),
                    b.map_or(0, |v| v.data.len())
                )?;
            }
            if out.len() > 32 * 1024 * 1024 {
                return Err(limit().into());
            }
        }
        Ok((out, stats))
    }
    pub fn apply(&self, root: &Path, to: &Self, source: bool, check_only: bool) -> Result<()> {
        if Self::scan(root, source, Some(self))? != *self {
            return Err(conflict().into());
        }
        let names = self.changed(to);
        for name in &names {
            if parents(root, name, false)?
                && exists(&root.join(name))? != self.0.contains_key(*name)
            {
                return Err(conflict().into());
            }
        }
        if check_only || names.is_empty() {
            return Ok(());
        }
        // Move originals aside before creating replacements. If a writer
        // intervenes, keep its bytes and the originals instead of clobbering
        // either one. The backup lives outside the guest's work tree.
        let parent = if source {
            root.join(".fon")
        } else {
            root.parent().ok_or_else(invalid)?.to_path_buf()
        };
        directory(&parent)?;
        let backup = unique(&parent, "writeback")?;
        fs::create_dir(&backup)?;
        let mut undo = Vec::new();
        let result = (|| -> Result<()> {
            for (index, name) in names.into_iter().enumerate() {
                parents(root, name, true)?;
                let path = root.join(name);
                let saved = backup.join(index.to_string());
                let old = self.0.get(name);
                if let Some(previous) = old {
                    if Blob::open(&path, LIMIT)? != *previous {
                        return Err(conflict().into());
                    }
                    fs::rename(&path, &saved)?;
                }
                undo.push((name, saved.clone(), false));
                if let Some(previous) = old {
                    if Blob::open(&saved, LIMIT)? != *previous {
                        return Err(conflict().into());
                    }
                }
                if let Some(next) = to.0.get(name) {
                    next.create(&path)?;
                    undo.last_mut().unwrap().2 = true;
                    if old.is_some_and(|file| file.exec == next.exec) {
                        fs::set_permissions(&path, regular(&saved)?.permissions())?;
                    }
                }
            }
            Ok(())
        })();
        if result.is_err() {
            let mut retained = false;
            for (name, saved, written) in undo.into_iter().rev() {
                let rollback = || -> Result<()> {
                    if !parents(root, name, false)? {
                        return Err(conflict().into());
                    }
                    let path = root.join(name);
                    if written {
                        if Some(&Blob::open(&path, LIMIT)?) != to.0.get(name) {
                            return Err(conflict().into());
                        }
                        fs::remove_file(&path)?;
                    }
                    if self.0.contains_key(name) {
                        if exists(&path)? {
                            return Err(conflict().into());
                        }
                        fs::rename(&saved, &path)?;
                    }
                    Ok(())
                };
                retained |= rollback().is_err();
            }
            if retained {
                return Err(format!(
                    "{} {}",
                    tr(
                        "Conflicting edits. Original files kept in",
                        "有并发改动，原件保留在"
                    ),
                    backup.display()
                )
                .into());
            }
        }
        let _ = fs::remove_dir_all(backup);
        result
    }
}
impl Task {
    pub fn native(&self) -> bool {
        self.base.starts_with('n')
    }
    pub fn trees(&self) -> Result<(Tree, Tree)> {
        let root = self.dir.ancestors().nth(3).ok_or_else(invalid)?;
        let from = Tree::load(root, &self.base)?;
        let to = Tree::scan(&self.work(), false, Some(&from))?;
        Ok((from, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo::create_temp_project, save::Save};
    #[test]
    fn native_review_includes_binary_identity_and_validates_objects() {
        let root = create_temp_project("review").unwrap();
        fs::write(root.join("binary"), [0, 1]).unwrap();
        let task = Task::create(&root, "A", None).unwrap();
        fs::write(task.work().join("binary"), [0, 2]).unwrap();
        let reviewed = task.patch(None).unwrap();
        let save = Save::quick(&root, "A").unwrap();
        fs::write(task.work().join("binary"), [0, 3]).unwrap();
        assert!(task.apply_reviewed(&root, &reviewed).is_err());
        assert_eq!(fs::read(root.join("binary")).unwrap(), [0, 1]);
        fs::write(root.join(".fon/native").join(digest(&[0, 2])), [0, 5]).unwrap();
        assert!(save.load(&root, "B").is_err());
        assert!(Task::open(&root, "B").is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn native_ignore_edits_cannot_erase_or_replace_hidden_files() {
        let root = create_temp_project("ignored").unwrap();
        fs::write(root.join("tracked"), "keep").unwrap();
        fs::write(root.join("private.txt"), "local").unwrap();
        fs::write(root.join(".gitignore"), "private.txt\n").unwrap();
        let task = Task::create(&root, "A", None).unwrap();
        fs::write(task.work().join(".gitignore"), "tracked\n").unwrap();
        fs::write(task.work().join("private.txt"), "override").unwrap();
        assert!(task.apply(&root, false).is_err());
        assert_eq!(fs::read(root.join("private.txt")).unwrap(), b"local");
        fs::remove_file(task.work().join("private.txt")).unwrap();
        task.apply(&root, false).unwrap();
        assert_eq!(fs::read(root.join("tracked")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn unsafe_component_or_invalid_native_id_never_reaches_the_store() {
        for name in [
            "../parent",
            "/root",
            "sub/.GIT/config",
            "file:stream",
            "dir\\file",
            ".fon/native",
            "./abc",
            "key.pem",
            "NUL.txt",
            "dir/.aws/config",
        ] {
            assert!(validate(name).is_err(), "{name}")
        }
        assert!(!valid_id(&format!("n{}", "0".repeat(40))));
        assert!(!valid_id(&format!("n{}", "/".repeat(64))));
    }
}
