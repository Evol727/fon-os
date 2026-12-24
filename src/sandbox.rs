//! Commands see a disposable checkout. Only a validated file patch can cross
//! back into the selected workspace, after the entire sandbox has stopped.
use crate::{Result, Task, directory, git, protection, tr};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Host,
    Sandbox(Duration),
}

impl Policy {
    pub fn parse<'a>(mut args: &'a [&'a str]) -> Result<(Self, &'a [&'a str])> {
        let mut enabled = false;
        match std::env::var("FON_SANDBOX") {
            Ok(v) if v == "1" => enabled = true,
            Ok(v) if v == "0" => (),
            Err(std::env::VarError::NotPresent) => (),
            _ => {
                return Err(tr(
                    "Set FON_SANDBOX to 1 or 0.",
                    "FON_SANDBOX 只能设为 1 或 0。",
                )
                .into());
            }
        }
        let mut timeout = None;
        loop {
            match args {
                ["--sandbox", rest @ ..] => {
                    enabled = true;
                    args = rest;
                }
                ["--timeout", value, rest @ ..] if timeout.is_none() => {
                    timeout = Some(*value);
                    enabled = true;
                    args = rest;
                }
                ["--timeout", ..] => return Err(timeout_error().into()),
                _ => break,
            }
        }
        let policy = if enabled {
            Self::offline(timeout)?
        } else {
            Self::Host
        };
        Ok((policy, args))
    }

    fn offline(value: Option<&str>) -> Result<Self> {
        let fallback;
        let value = match value {
            Some(value) => value,
            None => {
                fallback = std::env::var_os("FON_TIMEOUT_SECS").unwrap_or_else(|| "300".into());
                fallback.to_str().ok_or_else(timeout_error)?
            }
        };
        let secs = value
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=86400).contains(n) && value.bytes().all(|c| c.is_ascii_digit()))
            .ok_or_else(timeout_error)?;
        Ok(Self::Sandbox(Duration::from_secs(secs)))
    }

    pub fn enable(&mut self) -> Result<()> {
        if *self == Self::Host {
            *self = Self::offline(None)?;
        }
        Ok(())
    }

    pub fn label(self) -> String {
        match self {
            Self::Host => tr(
                "Sandbox off · Host files and network accessible.",
                "沙箱未开启 · 可访问本机文件和网络。",
            )
            .into(),
            Self::Sandbox(limit) => format!(
                "{} · {}{}",
                tr(
                    "Sandbox · Offline · Protected paths",
                    "安全沙箱 · 禁止联网 · 敏感路径保护",
                ),
                limit.as_secs(),
                tr("s", " 秒")
            ),
        }
    }
}

fn timeout_error() -> &'static str {
    tr(
        "Use --timeout or FON_TIMEOUT_SECS with 1–86400 whole seconds.",
        "--timeout 或 FON_TIMEOUT_SECS 必须是 1 到 86400 之间的整数秒。",
    )
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn new(work: &Path) -> Result<Self> {
        let mut bytes = [0u8; 16];
        getrandom::getrandom(&mut bytes).map_err(|_| "Could not name temporary copy")?;
        let path = work.with_file_name(format!(".sandbox-{:032x}", u128::from_le_bytes(bytes)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

// Never let host Git walk a guest-created link, junction, socket or nested repo.
// Validate the checkout root too, since the guest may have renamed it.
fn validate_tree(root: &Path) -> Result<protection::Rules> {
    let mut rules = protection::Rules::default();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        directory(&dir)?;
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            let name = item.file_name();
            let meta = fs::symlink_metadata(&path)?;
            if protection::sensitive(&name.to_string_lossy()) {
                return Err(tr(
                    "Protected path in sandbox. Changes discarded.",
                    "沙箱包含受保护的敏感路径，已放弃本次改动。",
                )
                .into());
            }
            let rule = name.eq_ignore_ascii_case(".gitignore")
                || name.eq_ignore_ascii_case(".gitattributes");
            let mut allowed = !name.eq_ignore_ascii_case(".git")
                && !name.eq_ignore_ascii_case(".fon")
                && !(rule && meta.is_dir());
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                allowed &= meta.file_attributes() & 0x400 == 0;
                let name = name.to_string_lossy();
                allowed &= !name.ends_with(['.', ' ']) && !name.contains(':');
            }
            if meta.is_dir() {
                stack.push(path.clone());
            } else if allowed && meta.is_file() {
                #[cfg(windows)]
                {
                    allowed = mone_appcontainer::single_link(&path)?;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    allowed = meta.nlink() == 1;
                }
            } else {
                allowed = false;
            }
            if !allowed {
                return Err(format!(
                    "{} {}",
                    tr("Unsafe sandbox entry:", "沙箱中存在不安全的文件"),
                    path.display()
                )
                .into());
            }
            if rule {
                rules.record(&path)?;
            }
        }
    }
    Ok(rules)
}

pub type Stream = Box<dyn Read + Send>;
pub type Input = Box<dyn Write + Send>;
type Pipes = (Run, Stream, Stream, Option<Input>);

enum Before {
    Git(String),
    Folder(crate::native::Tree),
}
enum Child {
    #[cfg(windows)]
    App(mone_appcontainer::Child),
    Linux(std::process::Child),
}
impl Child {
    fn poll(&mut self) -> io::Result<Option<ExitStatus>> {
        match self {
            #[cfg(windows)]
            Self::App(child) => child.try_wait(),
            Self::Linux(child) => child.try_wait(),
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        match self {
            #[cfg(windows)]
            Self::App(child) => child.terminate(),
            Self::Linux(child) => {
                if child.try_wait()?.is_none() {
                    child.kill()?;
                }
                child.wait()?;
                Ok(())
            }
        }
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        #[allow(irrefutable_let_patterns)]
        if let Self::Linux(child) = self {
            #[cfg(windows)]
            for _ in 0..40 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
pub struct Run {
    child: Child,
    checkout: Checkout,
    outbox: Option<Box<crate::relay::Outbox>>,
}

/// A disposable copy with checked import. This alone provides no OS isolation.
pub(crate) struct Checkout {
    scratch: Scratch,
    work: PathBuf,
    base: String,
    before: Before,
    rules: protection::Rules,
}

impl Checkout {
    pub(crate) fn temporary(task: &Task) -> Result<Self> {
        // Keep the CLI outside the repository and its parent project configuration.
        let temp = std::env::temp_dir();
        if !temp.is_absolute() {
            return Err("Absolute temporary directory required".into());
        }
        let scratch = Scratch::new(&temp.join("work"))?;
        fs::create_dir(scratch.0.join("work"))?;
        Self::prepare(task, scratch)
    }

    fn prepare(task: &Task, scratch: Scratch) -> Result<Self> {
        let work = task.work();
        directory(&work)?;
        let guest = scratch.0.join("work");
        let before = if task.native() {
            let (_, current) = task.trees()?;
            current.export(&guest)?;
            Before::Folder(current)
        } else {
            let before = git::sandbox_snapshot(&work, &task.base)?;
            git::export(&work, &before, &guest, &scratch.0.join("index"))?;
            Before::Git(before)
        };
        let rules = validate_tree(&guest)?;
        Ok(Self {
            scratch,
            work,
            base: task.base.clone(),
            before,
            rules,
        })
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.scratch.0.join("work")
    }

    pub(crate) fn import(&self) -> Result<()> {
        self.import_with_outbox(None)
    }
}

impl Run {
    pub fn start(task: &Task, requested: &Command, relay: bool) -> Result<(Self, Stream, Stream)> {
        let (run, out, err, _) = Self::launch(task, requested, relay, None)?;
        Ok((run, out, err))
    }

    pub fn agent(task: &Task, exe: &Path, cli: &Path) -> Result<Pipes> {
        if !exe.is_absolute() || !cli.is_absolute() {
            return Err("Absolute paths required".into());
        }
        Self::launch(task, &Command::new(exe), false, Some((exe, cli)))
    }

    fn launch(
        task: &Task,
        requested: &Command,
        relay: bool,
        tools: Option<(&Path, &Path)>,
    ) -> Result<Pipes> {
        let work = task.work();
        directory(&work)?;
        let scratch = Scratch::new(&work)?;
        let guest = scratch.0.join("work");
        #[cfg(windows)]
        let container = if tools.is_none() {
            Some(mone_appcontainer::Container::new().map_err(|e| {
                format!(
                    "{} · {e}",
                    tr(
                        "Could not create Windows sandbox",
                        "无法创建 Windows 沙箱，请检查当前账户权限"
                    )
                )
            })?)
        } else {
            None
        };
        #[cfg(windows)]
        if let Some(c) = &container {
            c.create_dir(&guest)?;
        } else {
            fs::create_dir(&guest)?;
        }
        #[cfg(not(windows))]
        fs::create_dir(&guest)?;
        let checkout = Checkout::prepare(task, scratch)?;
        let mut outbox = None;
        let mut prepare = |cmd: &mut Command| -> Result<()> {
            guest_env(cmd, requested);
            if relay {
                outbox = Some(Box::new(crate::relay::Outbox::new(task, &guest, cmd)?));
            }
            Ok(())
        };

        let (child, out, err, input): (Child, Stream, Stream, Option<Input>) =
            if let Some((exe, cli)) = tools {
                let cmd = bridge_command(&guest, exe, cli)?;
                spawn_linux(cmd)?
            } else {
                #[cfg(windows)]
                {
                    let container = container.ok_or("Missing AppContainer")?;
                    let tmp = checkout.scratch.0.join("tmp");
                    container.create_temp(&tmp)?;
                    let mut cmd = windows_command(requested, &guest, &tmp)?;
                    prepare(&mut cmd)?;
                    let (child, out, err) = container.spawn(&cmd).map_err(|e| {
                        format!(
                            "{} · {} · {e}",
                            tr("AppContainer", "Windows 沙箱无法启动程序"),
                            cmd.get_program().to_string_lossy()
                        )
                    })?;
                    (Child::App(child), Box::new(out), Box::new(err), None)
                }
                #[cfg(not(windows))]
                {
                    let mut cmd = linux_command(requested, &guest, None)?;
                    prepare(&mut cmd)?;
                    spawn_linux(cmd)?
                }
            };
        let run = Self {
            child,
            checkout,
            outbox,
        };
        Ok((run, out, err, input))
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.poll()
    }
    pub fn terminate(&mut self) -> io::Result<()> {
        self.child.stop()
    }

    pub fn import(&self) -> Result<()> {
        self.checkout.import_with_outbox(self.outbox.as_deref())
    }
}

impl Checkout {
    fn import_with_outbox(&self, outbox: Option<&crate::relay::Outbox>) -> Result<()> {
        let guest = self.path();
        if validate_tree(&guest)? != self.rules {
            return Err(tr(
                "Sandbox changed .gitignore or .gitattributes. Changes discarded.",
                "沙箱修改了 .gitignore 或 .gitattributes，已放弃本次改动。",
            )
            .into());
        }
        // Validate untrusted data only after the job has stopped. Remove the
        // temporary message before generating a patch, even for new files.
        let post = outbox.map(|o| o.take()).transpose()?.flatten();
        directory(&self.work)?;
        match &self.before {
            Before::Git(tree) => git::import(&self.work, &self.base, tree, &guest)?,
            Before::Folder(tree) => {
                let after = crate::native::Tree::scan(&guest, false, Some(tree))?;
                tree.apply(&self.work, &after, false, false)?;
            }
        }
        if let (Some(outbox), Some(post)) = (outbox, post) {
            outbox.commit(post)?;
        }
        Ok(())
    }
}

type LinuxPipes = (Child, Stream, Stream, Option<Input>);
fn spawn_linux(mut cmd: Command) -> Result<LinuxPipes> {
    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "{} · {e}",
            tr(
                "Cannot start isolated Linux sandbox",
                "无法启动 Linux 隔离环境"
            )
        )
    })?;
    let out = child.stdout.take().ok_or("No stdout")?;
    let err = child.stderr.take().ok_or("No stderr")?;
    let input = child.stdin.take().map(|v| Box::new(v) as Input);
    Ok((Child::Linux(child), Box::new(out), Box::new(err), input))
}

fn guest_env(cmd: &mut Command, requested: &Command) {
    for (key, value) in requested.get_envs() {
        if let Some(value) = value {
            if matches!(key.to_str(), Some("FON_TASK" | "FON_BASE" | "FON_SAVE")) {
                cmd.env(key, value);
            }
        }
    }
    cmd.env("FON_SANDBOX", "1").env("NO_COLOR", "1");
}

#[cfg(windows)]
fn windows_command(requested: &Command, guest: &Path, tmp: &Path) -> Result<Command> {
    let name = requested
        .get_program()
        .to_str()
        .ok_or(tr("Expected UTF-8 program", "程序路径必须能用 UTF-8 表示"))?;
    let exe = crate::agent::resolve(name)
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        })
        .ok_or(tr(
            "Sandbox requires an accessible .exe on PATH or an absolute path.",
            "沙箱需要 PATH 中的 .exe 或其绝对路径。",
        ))?;
    let windows = PathBuf::from(
        std::env::var_os("SystemRoot")
            .ok_or(tr("Missing SystemRoot", "缺少系统环境变量 SystemRoot"))?,
    );
    let system = windows.join("System32");
    let path = std::env::join_paths([
        exe.parent()
            .ok_or(tr("Missing parent", "找不到程序所在目录"))?,
        &system,
        &windows,
    ])?;
    let mut cmd = Command::new(exe);
    cmd.args(requested.get_args())
        .current_dir(guest)
        .env_clear()
        .env("SystemRoot", &windows)
        .env("WINDIR", &windows)
        .env("PATH", path)
        .env("TEMP", tmp)
        .env("TMP", tmp)
        .env("USERPROFILE", tmp)
        .env("HOME", tmp)
        .env("APPDATA", tmp)
        .env("LOCALAPPDATA", tmp);
    Ok(cmd)
}

#[cfg(not(windows))]
fn bridge_command(guest: &Path, exe: &Path, cli: &Path) -> Result<Command> {
    let mut cmd = linux_command(&Command::new(exe), guest, Some((exe, cli)))?;
    guest_env(&mut cmd, &Command::new(exe));
    Ok(cmd)
}
#[cfg(windows)]
fn wsl_path(path: &Path) -> Result<String> {
    let canonical = path.canonicalize()?;
    let raw = canonical.to_str().ok_or("Non-UTF8 path")?;
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    if raw.as_bytes().get(1..3) != Some(b":\\") || !raw.as_bytes()[0].is_ascii_alphabetic() {
        return Err(tr(
            "Choose a project on a local drive.",
            "请选择本机盘符下的项目。",
        )
        .into());
    }
    Ok(format!(
        "/mnt/{}/{}",
        raw[..1].to_ascii_lowercase(),
        raw[3..].replace('\\', "/")
    ))
}

// No shell or distro login scripts. All mounts and executables are absolute.
// Do not use the Windows desktop CLI here. Its home path resolution requires
// volume APIs unavailable to AppContainers, even with a private writable home.
#[cfg(windows)]
fn bridge_command(guest: &Path, exe: &Path, cli: &Path) -> Result<Command> {
    use std::process::Stdio;
    let win = PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot")?);
    let system = win.join("System32");
    let bin = exe.with_file_name("linux");
    if cli != bin.join("codex") {
        return Err("Missing packaged Codex".into());
    }
    let bwrap = wsl_path(&bin.join("bwrap"))?;
    let mut cmd = Command::new(system.join("wsl.exe"));
    cmd.current_dir(&system)
        .env_clear()
        .env("SystemRoot", &win)
        .env("WINDIR", &win)
        .args([
            "--distribution",
            "Ubuntu",
            "--cd",
            "/",
            "--exec",
            "/usr/bin/env",
            "-i",
            "HOME=/home/mOne",
            "TMPDIR=/tmp",
            "PATH=/mOne-tools:/usr/local/bin:/usr/bin:/bin",
            "LANG=C.UTF-8",
            "FON_SANDBOX=1",
            "NO_COLOR=1",
        ])
        .arg(&bwrap)
        .args(ISOLATE);
    for dir in ["/usr", "/bin", "/sbin", "/lib", "/lib64"] {
        cmd.args(["--ro-bind-try", dir, dir]);
    }
    cmd.args(MOUNTS)
        .arg(wsl_path(guest)?)
        .args(["/work", "--chdir", "/work", "--ro-bind"])
        .arg(&bwrap)
        .arg("/mOne-tools/bwrap")
        .arg("--ro-bind")
        .arg(wsl_path(&bin.join("rg"))?)
        .arg("/mOne-tools/rg")
        .arg("--ro-bind")
        .arg(wsl_path(&bin.join("mOne"))?)
        .arg("/mOne")
        .arg("--ro-bind")
        .arg(wsl_path(cli)?)
        .args(["/codex", "--", "/mOne", "__codex-bridge"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}
const ISOLATE: &[&str] = &[
    "--unshare-all",
    "--unshare-user",
    "--new-session",
    "--die-with-parent",
    "--cap-drop",
    "ALL",
    "--hostname",
    "mOne",
];
const MOUNTS: &[&str] = &[
    "--proc",
    "/proc",
    "--dev",
    "/dev",
    "--tmpfs",
    "/tmp",
    "--tmpfs",
    "/home",
    "--dir",
    "/home/mOne",
    "--bind",
];

#[cfg(not(windows))]
fn linux_command(
    requested: &Command,
    guest: &Path,
    tools: Option<(&Path, &Path)>,
) -> Result<Command> {
    use std::process::Stdio;
    if !cfg!(target_os = "linux") {
        return Err(tr("Sandbox unavailable on this OS.", "当前系统不支持沙箱。").into());
    }
    let bwrap = crate::agent::resolve("bwrap").ok_or(tr(
        "Sandbox requires bubblewrap (bwrap) on PATH.",
        "沙箱需要安装 bubblewrap，并将 bwrap 加入 PATH。",
    ))?;
    let mut cmd = Command::new(bwrap);
    cmd.current_dir("/")
        .env_clear()
        .env(
            "PATH",
            if tools.is_some() {
                "/mOne-tools:/usr/local/bin:/usr/bin:/bin"
            } else {
                "/usr/local/bin:/usr/bin:/bin"
            },
        )
        .env("HOME", "/home/mOne")
        .env("TMPDIR", "/tmp")
        .env("LANG", "C.UTF-8")
        .args(ISOLATE);
    // Codex workspace-write starts its own sandbox *inside* our offline
    // namespace. Ordinary commands have no reason to create nested namespaces.
    if tools.is_none() {
        cmd.arg("--disable-userns");
    }
    for dir in ["/usr", "/bin", "/sbin", "/lib", "/lib64"] {
        if let Ok(real) = Path::new(dir).canonicalize() {
            if guest.canonicalize()?.starts_with(real) {
                return Err(tr(
                    "Move the project outside system directories.",
                    "请将项目移出系统目录。",
                )
                .into());
            }
            cmd.args(["--ro-bind", dir, dir]);
        }
    }
    cmd.args(MOUNTS)
        .arg(guest)
        .args(["/work", "--chdir", "/work"]);
    if let Some((exe, cli)) = tools {
        cmd.arg("--ro-bind")
            .arg(crate::agent::resolve("bwrap").ok_or("bwrap missing")?)
            .arg("/mOne-tools/bwrap");
        cmd.arg("--ro-bind")
            .arg(exe)
            .args(["/mOne", "--ro-bind"])
            .arg(cli)
            .args(["/codex", "--", "/mOne", "__codex-bridge"])
            .stdin(Stdio::piped());
    } else {
        cmd.arg("--")
            .arg(requested.get_program())
            .args(requested.get_args())
            .stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_links_and_reserved_directories_before_import() {
        let root = Scratch(crate::demo::create_temp_project("tree").unwrap());
        let file = root.0.join("file");
        fs::write(&file, "hello").unwrap();
        validate_tree(&root.0).unwrap();
        let link = root.0.join("link");
        fs::hard_link(&file, &link).unwrap();
        assert!(validate_tree(&root.0).is_err());
        fs::remove_file(&link).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(validate_tree(&root.0).is_err());
            fs::remove_file(&link).unwrap();
        }
        fs::create_dir(root.0.join(".FoN")).unwrap();
        assert!(validate_tree(&root.0).is_err());
    }
}
