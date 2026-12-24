use crate::{Result, directory, protection, tr};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

// A caller running mOne inside a hook may have Git pointed at the parent project.
pub fn in_dir(program: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(program);
    // The one-shot connector credential belongs only to mOne. Never pass it
    // through to Git, a project command, an assistant or its descendants.
    cmd.current_dir(dir).env_remove(crate::connector::KEY_ENV);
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

fn run_git(cmd: &mut Command) -> Result<std::process::Output> {
    cmd.output().map_err(|e| {
        format!(
            "{} {e}",
            tr(
                "Cannot start Git. Is it on PATH?",
                "无法运行 Git，请检查安装。"
            )
        )
        .into()
    })
}

pub fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = run_git(cmd)?;
    if !result.status.success() {
        return Err(git_error(&result.stderr));
    }
    Ok(result.stdout)
}

pub fn head(dir: &Path) -> Result<String> {
    revision(dir)?.ok_or_else(|| {
        tr(
            "No valid HEAD. Make a first Git commit before creating a workspace.",
            "没有可用的 Git 提交，请先提交一次。",
        )
        .into()
    })
}

// An unborn branch is a supported Studio starting point. A failed Git
// command (including an ownership error) must never select that fallback.
pub fn revision(dir: &Path) -> Result<Option<String>> {
    if !dir.join(".git").try_exists()? {
        return Err(tr(
            "Run from a Git repository root, or try 'mOne demo'.",
            "请在 Git 项目根目录运行。可先用 mOne demo 体验。",
        )
        .into());
    }
    let result = run_git(command(dir).args(["rev-parse", "--verify", "--quiet", "HEAD"]))?;
    if result.status.code() == Some(1) && result.stderr.is_empty() {
        output(command(dir).args(["symbolic-ref", "-q", "HEAD"]))?;
        return Ok(None);
    }
    if !result.status.success() {
        return Err(git_error(&result.stderr));
    }
    Ok(Some(String::from_utf8(result.stdout)?.trim().into()))
}

pub fn pending(dir: &Path) -> Result<bool> {
    Ok(!output(command(dir).args([
        "--no-optional-locks",
        "status",
        "--porcelain",
        "--untracked-files=normal",
        "-z",
    ]))?
    .is_empty())
}

pub fn clean_head(dir: &Path) -> Result<String> {
    let id = head(dir)?;
    if pending(dir)? {
        return Err(tr(
            "Your project has pending changes. Check 'git status' and commit your work first.",
            "原项目有未提交的改动。请用 git status 检查并先提交。",
        )
        .into());
    }
    check_index(dir)?;
    Ok(id)
}

pub fn check_index(dir: &Path) -> Result<()> {
    if !output(command(dir).args(["ls-files", "--", ":(icase).fon"]))?.is_empty() {
        return Err(tr(
            "This project tracks the reserved .fon path.",
            "项目已跟踪保留路径 .fon。",
        )
        .into());
    }
    reject_gitlinks(command(dir).args(["ls-files", "--stage", "-z"]))?;
    Ok(())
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
    snapshot_in(work, base, None)
}

pub fn sandbox_snapshot(work: &Path, base: &str) -> Result<String> {
    snapshot_in(work, base, Some(work))
}

// Filter names before reading new file contents into Git's object store.
// Exclude protected files from BOTH trees so their absence in the disposable
// checkout can never be interpreted as a request to delete them.
fn sandbox_index(indexed: impl Fn() -> Command) -> Result<()> {
    let names = output(indexed().args([
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ]))?;
    let mut hidden = Vec::new();
    let mut visible = Vec::new();
    for path in names.split(|&b| b == 0).filter(|s| !s.is_empty()) {
        let list = if protection::sensitive_path(path) {
            &mut hidden
        } else {
            &mut visible
        };
        list.extend_from_slice(path);
        list.push(0);
    }
    if !hidden.is_empty() {
        input(
            indexed().args(["update-index", "--force-remove", "-z", "--stdin"]),
            &hidden,
        )?;
    }
    if !visible.is_empty() {
        // A configured conversion program runs with host permissions. Refuse
        // these paths before staging, even if the rule predates this run.
        stage_paths(indexed, &visible)?;
    }
    Ok(())
}

pub fn stage_paths(indexed: impl Fn() -> Command, names: &[u8]) -> Result<()> {
    let attrs = input(
        indexed().args(["check-attr", "-z", "--stdin", "filter"]),
        names,
    )?;
    if attrs
        .split(|&b| b == 0)
        .skip(2)
        .step_by(3)
        .any(|value| !matches!(value, b"unspecified" | b"unset"))
    {
        return Err(tr(
            "Sandbox does not support Git filter attributes.",
            "沙箱暂不支持使用 Git 过滤器的文件。",
        )
        .into());
    }
    input(
        indexed().args([
            "update-index",
            "--add",
            "--remove",
            "--replace",
            "-z",
            "--stdin",
        ]),
        names,
    )?;
    Ok(())
}

fn snapshot_in(work: &Path, base: &str, source: Option<&Path>) -> Result<String> {
    directory(&work.join(".git"))?;
    let index = work
        .join(".git")
        .join(format!("mOne-index-{}", std::process::id()));
    let indexed = || {
        let mut cmd = command(work);
        cmd.env("GIT_INDEX_FILE", &index);
        if let Some(source) = source {
            // Keep the real repository and process cwd outside the guest tree.
            cmd.env("GIT_DIR", work.join(".git"))
                .env("GIT_WORK_TREE", source)
                .args([
                    "-c",
                    "core.fsmonitor=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                ]);
        }
        cmd
    };
    let git = |args: &[&str]| output(indexed().args(args));
    let result = (|| {
        git(&["read-tree", base])?;
        if source.is_some() {
            sandbox_index(indexed)?;
        } else {
            git(&["add", "-A", "--", "."])?;
        }
        if !git(&["ls-files", "-z", "--", ":(icase).fon"])?.is_empty() {
            return Err(tr(
                "Remove changes under the reserved .fon path.",
                "副本包含保留路径 .fon，请先移除这项改动。",
            )
            .into());
        }
        reject_gitlinks(indexed().args(["ls-files", "--stage", "-z"]))?;
        Ok(String::from_utf8(git(&["write-tree"])?)?.trim().to_owned())
    })();
    let _ = fs::remove_file(index);
    result
}

// Materialize only the reviewed Git-visible files, never the repository,
// staging area, or untracked ignored files. The index is outside the guest.
pub fn export(work: &Path, tree: &str, dest: &Path, index: &Path) -> Result<()> {
    let git = |args: &[&str]| {
        output(
            command(work)
                .env("GIT_INDEX_FILE", index)
                .env("GIT_DIR", work.join(".git"))
                .env("GIT_WORK_TREE", dest)
                .args(args),
        )
    };
    git(&["read-tree", tree])?;
    if git(&["ls-files", "--stage", "-z"])?
        .split(|&b| b == 0)
        .any(|row| row.starts_with(b"120000 "))
    {
        return Err(tr(
            "Sandbox does not support symbolic links.",
            "沙箱不支持符号链接。",
        )
        .into());
    }
    git(&["checkout-index", "--all"])?;
    Ok(())
}

pub fn import(work: &Path, base: &str, before: &str, source: &Path) -> Result<()> {
    let after = snapshot_in(work, before, Some(source))?;
    if after == before {
        return Ok(());
    }
    let patch = patch_from_tree(work, before, after, None)?;
    if sandbox_snapshot(work, base)? != before {
        return Err(tr(
            "Workspace changed during the sandbox run. Edits discarded.",
            "沙箱运行期间副本已变化，已放弃沙箱改动。",
        )
        .into());
    }
    apply(work, &patch, true)?;
    apply(work, &patch, false)
}

fn diff(dir: &Path) -> Command {
    let mut cmd = command(dir);
    cmd.args([
        "-c",
        "core.quotePath=false",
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
                None => Err(tr("Invalid Git numstat record", "无法解析 Git 文件改动统计").into()),
            }
        };
        stats.files += 1;
        stats.added += count()?;
        stats.removed += count()?;
    }
    Ok(stats)
}

pub fn apply(dir: &Path, patch: &[u8], check_only: bool) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }
    let mut cmd = command(dir);
    cmd.args(["apply", "--whitespace=nowarn"]);
    if check_only {
        cmd.arg("--check");
    }
    input(&mut cmd, patch)?;
    Ok(())
}

fn git_error(stderr: &[u8]) -> Box<dyn std::error::Error> {
    let detail = String::from_utf8_lossy(stderr);
    let label = if detail.contains("dubious ownership") || detail.contains("safe.directory") {
        tr(
            "Git refused access. Check the folder owner.",
            "Git 拒绝访问。请核对项目文件夹的所有者。",
        )
    } else {
        tr("Git:", "Git 操作失败，原始提示如下。")
    };
    format!("{label}{}{}", tr(" ", "\n"), detail.trim()).into()
}

pub fn input(cmd: &mut Command, bytes: &[u8]) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or(tr("Git stdin unavailable", "无法写入 Git 的标准输入"))?;
    std::thread::scope(|s| -> Result<Vec<u8>> {
        let write = s.spawn(move || stdin.write_all(bytes));
        let result = child.wait_with_output()?;
        if !result.status.success() {
            return Err(git_error(&result.stderr));
        }
        write
            .join()
            .map_err(|_| tr("Could not write Git input", "写入 Git 数据失败"))??;
        Ok(result.stdout)
    })
}
