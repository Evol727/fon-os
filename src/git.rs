use crate::{Result, directory, tr};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

// A caller running Fon inside a hook may have Git pointed at the parent project.
pub fn in_dir(program: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(dir);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_PREFIX",
        "GIT_SHALLOW_FILE",
        "GIT_QUARANTINE_PATH",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

pub fn command(dir: &Path) -> Command {
    let mut cmd = in_dir("git", dir);
    cmd.arg("--no-pager");
    cmd
}

pub fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = cmd.output().map_err(|e| {
        format!(
            "{} {e}",
            tr(
                "Cannot start Git. Is it on PATH?",
                "无法运行 Git，请检查安装。"
            )
        )
    })?;
    if !result.status.success() {
        return Err(format!("Git: {}", String::from_utf8_lossy(&result.stderr).trim()).into());
    }
    Ok(result.stdout)
}

pub fn head(dir: &Path) -> Result<String> {
    if !dir.join(".git").try_exists()? {
        return Err(tr(
            "Run from a Git repository root, or try 'fon demo'.",
            "请在 Git 项目根目录运行。可先用 fon demo 体验。",
        )
        .into());
    }
    let head =
        output(command(dir).args(["rev-parse", "--verify", "--quiet", "HEAD"])).map_err(|_| {
            tr(
                "No valid HEAD. Make a first Git commit before creating a workspace.",
                "没有可用的 Git 提交，请先提交一次。",
            )
        })?;
    Ok(String::from_utf8(head)?.trim().into())
}

pub fn clean_head(dir: &Path) -> Result<String> {
    let id = head(dir)?;
    if !output(command(dir).args(["status", "--porcelain", "--untracked-files=all", "-z"]))?
        .is_empty()
    {
        return Err(tr(
            "Your project has pending changes. Check 'git status' and commit your work first.",
            "原项目有未提交的改动。请用 git status 检查并先提交。",
        )
        .into());
    }
    if !output(command(dir).args(["ls-files", "--", ":(icase).fon"]))?.is_empty() {
        return Err(tr(
            "This project tracks the reserved .fon path.",
            "项目已跟踪保留路径 .fon。",
        )
        .into());
    }
    reject_gitlinks(command(dir).args(["ls-files", "--stage", "-z"]))?;
    Ok(id)
}

fn reject_gitlinks(cmd: &mut Command) -> Result<()> {
    if output(cmd)?
        .split(|&c| c == 0)
        .any(|row| row.starts_with(b"160000 "))
    {
        return Err(tr(
            "Submodules and nested repositories are unsupported.",
            "目前不支持子模块或嵌套仓库。",
        )
        .into());
    }
    Ok(())
}

pub fn checkout(root: &Path, dest: &Path, base: &str) -> Result<()> {
    output(
        command(root)
            .args([
                "clone",
                "--quiet",
                "--no-local",
                "--depth=1",
                "--no-tags",
                "--",
            ])
            .arg(root)
            .arg(dest),
    )?;
    output(command(dest).args(["remote", "remove", "origin"]))?;
    if head(dest)? != base {
        return Err(tr(
            "Source revision changed during clone. Try again.",
            "复制时原项目版本发生变化，请重试。",
        )
        .into());
    }
    Ok(())
}

// Snapshot file contents without changing the real index, HEAD, or refs.
// Git keeps the resulting unreferenced objects until its regular garbage collection.
pub fn snapshot(work: &Path, base: &str) -> Result<String> {
    directory(&work.join(".git"))?;
    let index = work
        .join(".git")
        .join(format!("fon-index-{}", std::process::id()));
    let git = |args: &[&str]| output(command(work).env("GIT_INDEX_FILE", &index).args(args));
    let result = (|| {
        git(&["read-tree", base])?;
        git(&["add", "-A", "--", "."])?;
        if !git(&["ls-files", "-z", "--", ":(icase).fon"])?.is_empty() {
            return Err(tr(
                "Remove changes under the reserved .fon path.",
                "副本包含保留路径 .fon，请先移除这项改动。",
            )
            .into());
        }
        reject_gitlinks(
            command(work)
                .env("GIT_INDEX_FILE", &index)
                .args(["ls-files", "--stage", "-z"]),
        )?;
        Ok(String::from_utf8(git(&["write-tree"])?)?.trim().to_owned())
    })();
    let _ = fs::remove_file(index);
    result
}

fn diff(dir: &Path) -> Command {
    let mut cmd = command(dir);
    cmd.args([
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
    ]);
    cmd
}

pub fn patch(work: &Path, base: &str, other: Option<&Path>) -> Result<Vec<u8>> {
    let current = snapshot(work, base)?;
    patch_from_tree(work, base, current, other)
}

pub fn patch_from_tree(
    work: &Path,
    base: &str,
    current: String,
    other: Option<&Path>,
) -> Result<Vec<u8>> {
    let mut cmd = diff(work);
    let mut left = base.to_owned();
    let mut right = current;
    if let Some(other) = other {
        // Let Git read both trees without copying one attempt's objects to the other.
        left = right;
        right = snapshot(other, base)?;
        let objects = other.join(".git/objects");
        cmd.env(
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            std::env::join_paths([objects])?,
        );
    }
    output(cmd.args([
        "--binary",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        &left,
        &right,
        "--",
    ]))
}

// Read the saved base into a brand new repository, even when the original has
// moved on or has uncommitted edits. No remotes, branch changes or shared index.
pub fn checkout_saved(root: &Path, dest: &Path, base: &str) -> Result<()> {
    let format = if base.len() == 64 { "sha256" } else { "sha1" };
    output(
        command(root)
            .args([
                "init",
                "--quiet",
                &format!("--object-format={format}"),
                "--",
            ])
            .arg(dest),
    )?;
    output(
        command(dest)
            .args([
                "fetch",
                "--quiet",
                "--no-tags",
                "--depth=1",
                "--no-recurse-submodules",
                "--",
            ])
            .arg(root)
            .arg(base),
    )
    .map_err(|e| {
        format!(
            "{} {e}",
            tr(
                "Could not read the saved base commit.",
                "无法读取存档的起始提交。"
            )
        )
    })?;
    output(command(dest).args(["checkout", "--quiet", "--detach", base]))?;
    Ok(())
}

#[derive(Default)]
pub struct Stats {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
}

pub fn stats(work: &Path, base: &str) -> Result<Stats> {
    let tree = snapshot(work, base)?;
    let raw = output(diff(work).args(["--numstat", "-z", base, &tree, "--"]))?;
    let mut stats = Stats::default();
    for record in raw.split(|&b| b == 0).filter(|r| !r.is_empty()) {
        let mut fields = record.splitn(3, |&b| b == b'\t');
        let mut count = || -> Result<usize> {
            match fields.next() {
                Some(b"-") => Ok(0), // binary files contribute to file count only
                Some(raw) => Ok(std::str::from_utf8(raw)?.parse()?),
                None => Err("Invalid Git numstat record".into()),
            }
        };
        stats.files += 1;
        stats.added += count()?;
        stats.removed += count()?;
    }
    Ok(stats)
}

pub fn apply(dir: &Path, patch: &[u8], check_only: bool) -> Result<()> {
    use std::io::Write;
    if patch.is_empty() {
        return Ok(());
    }
    let mut cmd = command(dir);
    cmd.args(["apply", "--whitespace=nowarn"]);
    if check_only {
        cmd.arg("--check");
    }
    let mut child = cmd.stdin(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut stdin = child.stdin.take().ok_or("Git stdin unavailable")?;
    std::thread::scope(|s| -> Result<()> {
        let write = s.spawn(move || stdin.write_all(patch));
        let result = child.wait_with_output()?;
        if !result.status.success() {
            return Err(format!(
                "git apply: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            )
            .into());
        }
        write.join().map_err(|_| "Patch writer failed")??;
        Ok(())
    })
}
