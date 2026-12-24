//! Resolve an installed CLI explicitly. Discovery never runs a program.
use crate::{Result, Task, execution, save::Save, tr};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

pub const TOOLS: [(&str, &str); 4] = [
    ("Codex", "codex"),
    ("Claude Code", "claude"),
    ("Gemini CLI", "gemini"),
    ("OpenCode", "opencode"),
];

fn executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        let ext = path.extension().unwrap_or_default().to_string_lossy();
        ["exe", "cmd", "bat", "com"]
            .iter()
            .any(|v| ext.eq_ignore_ascii_case(v))
    }
}

/// Studio sends prompts via a pipe to the native CLI, never a batch interpreter.
pub fn local_codex() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // Prefer the CLI shipped with the desktop app to incidental PATH shims.
        desktop_cli().or_else(|| resolve("codex.exe"))
    }
    #[cfg(not(windows))]
    {
        resolve("codex")
    }
}

#[cfg(windows)]
fn desktop_cli() -> Option<PathBuf> {
    let bin = PathBuf::from(env::var_os("LOCALAPPDATA")?).join(r"OpenAI\Codex\bin");
    if !bin.is_absolute() {
        return None;
    }
    std::fs::read_dir(bin)
        .ok()?
        .flatten()
        .map(|dir| dir.path().join("codex.exe"))
        .filter(|p| executable(p))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

pub fn isolated_codex() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let tools = env::current_exe().ok()?.with_file_name("linux");
        let system = PathBuf::from(env::var_os("SystemRoot")?).join("System32/wsl.exe");
        if !system.is_file()
            || ["mOne", "bwrap", "codex", "rg"]
                .iter()
                .any(|name| !tools.join(name).is_file())
        {
            return None;
        }
        Some(tools.join("codex"))
    }
    #[cfg(not(windows))]
    {
        resolve("codex")
    }
}
pub fn resolve(program: &str) -> Option<PathBuf> {
    let cmd = Path::new(program);
    if cmd.is_absolute() {
        return executable(cmd).then(|| cmd.to_owned());
    }
    if program.is_empty() || program.contains(['/', '\\', ':']) {
        return None;
    }
    // Skip relative PATH entries so a project-local file cannot shadow the CLI.
    let paths = env::var_os("PATH").unwrap_or_default();
    for dir in env::split_paths(&paths).filter(|d| d.is_absolute()) {
        let path = dir.join(cmd);
        if executable(&path) {
            return Some(path);
        }
        #[cfg(windows)]
        for ext in ["exe", "cmd", "bat", "com"] {
            let candidate = dir.join(format!("{program}.{ext}"));
            if executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    #[cfg(windows)]
    if program == "codex" {
        // The desktop app's bundled CLI may not be on PATH in a new terminal.
        return desktop_cli();
    }
    None
}

/// The Windows desktop build may ship a CLI without the local server package.
/// Leave standalone installations and custom commands untouched.
#[cfg(windows)]
pub fn desktop_codex(cmd: &mut Command) {
    let path = Path::new(cmd.get_program());
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let bin = PathBuf::from(local).join(r"OpenAI\Codex\bin");
        if path.parent().and_then(Path::parent) == Some(bin.as_path())
            && path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("codex.exe"))
        {
            cmd.arg("--no-daemon");
        }
    }
    // The interactive view has already verified that both streams are terminals.
    if env::var("TERM").as_deref() == Ok("dumb") {
        cmd.env_remove("TERM");
    }
}

pub fn prepare(
    root: &Path,
    name: &str,
    path: &Path,
    args: &[&str],
) -> Result<(Save, Task, Command)> {
    if !path.is_absolute() || !executable(path) {
        return Err(tr("Assistant not found.", "找不到助手程序。").into());
    }
    let task = Task::open(root, name)?;
    let tool = path.file_stem().unwrap_or_default().to_string_lossy();
    let saved = Save::before_agent(root, name, &tool).map_err(|error| {
        format!(
            "{} {error}",
            tr(
                "Auto-save failed. Assistant not started.",
                "自动存档失败，未启动助手。"
            )
        )
    })?;
    let mut cmd = execution::program(
        &task,
        name,
        &[path
            .to_str()
            .ok_or(tr("Expected UTF-8 path", "程序路径必须能用 UTF-8 表示"))?],
    );
    cmd.args(args).env("FON_SAVE", saved.id.to_string());
    Ok((saved, task, cmd))
}

pub fn list() {
    for (title, bin) in TOOLS {
        let path = resolve(bin)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| tr("not found", "未找到").to_owned());
        println!("{title:14} {bin:10} {path}");
    }
}
