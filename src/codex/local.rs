//! One local Codex turn. The official CLI owns model execution and command
//! permissions. A checked checkout keeps unsuccessful edits out of the copy.
use super::{
    adapter::Route,
    provider::{Profile, Wire},
    turn::{self, Reply},
};
use crate::{Result, Task, sandbox::Checkout, tr};
#[cfg(test)]
mod tests;
use std::{
    io::{self, Read, Write},
    path::Path,
    process::{ChildStdout, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    thread,
    time::{Duration, Instant},
};

const PROVIDER_KEY: &str = "MONE_CODEX_API_KEY";

fn command(cli: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(cli);
    #[cfg(windows)]
    crate::agent::desktop_codex(&mut cmd);
    cmd.current_dir(cwd);
    // Never turn a missing desktop login into an API request.
    for key in [
        PROVIDER_KEY,
        "FON_OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_API_KEY",
        "OPENAI_BASE_URL",
        "CODEX_ACCESS_TOKEN",
        "CODEX_REFRESH_TOKEN",
        "CHATGPT_BASE_URL",
        "CODEX_THREAD_ID",
        "CODEX_INTERNAL_ORIGINATOR_OVERRIDE",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

struct Commands {
    login: Option<Command>,
    exec: Command,
    route: Option<Route>,
}

fn prepare(cli: &Path, cwd: &Path, profile: Option<&Profile>) -> Result<Commands> {
    let login = profile.is_none().then(|| {
        let mut login = command(cli, cwd);
        login.args(["login", "status"]);
        login
    });
    if let Some(p) = profile.filter(|p| p.wire != Wire::Responses) {
        let (route, local) = Route::start(p)?;
        let mut exec = execution(cli, cwd, Some(&local), true)?;
        exec.env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1");
        return Ok(Commands {
            login,
            exec,
            route: Some(route),
        });
    }
    Ok(Commands {
        login,
        exec: execution(cli, cwd, profile, false)?,
        route: None,
    })
}

fn execution(cli: &Path, cwd: &Path, profile: Option<&Profile>, routed: bool) -> Result<Command> {
    let mut cmd = command(cli, cwd);
    cmd.args([
        "exec",
        "--json",
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "--sandbox",
        "workspace-write",
        "--no-subagents",
        // The bundled 0.179 CLI and the desktop CLI both support these
        // per-turn settings. Their dedicated command-line flags differ.
        "-c",
        "web_search=\"disabled\"",
        "-c",
        "memories.use_memories=false",
        "-c",
        "memories.generate_memories=false",
        "-c",
        "approval_policy=\"never\"",
        "-c",
        "sandbox_workspace_write.network_access=false",
        "-c",
        "sandbox_workspace_write.exclude_tmpdir_env_var=true",
        "-c",
        "sandbox_workspace_write.exclude_slash_tmp=true",
        "-c",
        "features.plugins=false",
        "-c",
        "features.apps=false",
        "-c",
        "features.memories=false",
        "-c",
        "analytics.enabled=false",
        "-c",
        "feedback.enabled=false",
    ]);
    // Ignoring user config also removes the desktop sandbox selection. Request
    // native Windows isolation explicitly, with the provisioned legacy backend
    // on machines without MXC. Never retry with wider access.
    #[cfg(windows)]
    cmd.args([
        "-c",
        "features.prefer_mxc=true",
        "-c",
        "windows.sandbox=\"elevated\"",
    ]);
    if let Some(p) = profile {
        if p.wire != Wire::Responses {
            return Err("Unadapted Codex provider".into());
        }
        if routed {
            // A failed conversion must never silently resubmit a billable request.
            cmd.args([
                "-c",
                "model_providers.mone_custom.request_max_retries=0",
                "-c",
                "model_providers.mone_custom.stream_max_retries=0",
            ]);
        }
        // Only the Codex process needs this value. Never put it in argv,
        // global settings, the prompt or the environment of command tools.
        let credential = p.credential()?;
        cmd.args([
            "-c",
            "cli_auth_credentials_store=\"ephemeral\"",
            "-c",
            "model_provider=\"mone_custom\"",
            "-c",
            "model_providers.mone_custom.name=\"mOne\"",
            "-c",
            "model_providers.mone_custom.wire_api=\"responses\"",
            "-c",
            "model_providers.mone_custom.requires_openai_auth=false",
            "-c",
            "model_providers.mone_custom.supports_websockets=false",
            "-c",
            "shell_environment_policy.inherit=\"core\"",
            "-c",
            "shell_environment_policy.exclude=[\"MONE_CODEX_API_KEY\"]",
        ]);
        cmd.arg("-c")
            .arg(format!("model={}", serde_json::to_string(&p.model)?))
            .arg("-c")
            .arg(format!(
                "model_providers.mone_custom.base_url={}",
                serde_json::to_string(&p.base)?
            ));
        if let Some(key) = credential {
            cmd.env(PROVIDER_KEY, key).arg("-c").arg(format!(
                "model_providers.mone_custom.env_key=\"{PROVIDER_KEY}\""
            ));
        }
    }
    cmd.arg("-");
    Ok(cmd)
}

fn check(stop: &AtomicBool, deadline: Instant) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err(tr("Stopped.", "已停止。").into());
    }
    if Instant::now() >= deadline {
        return Err(tr(
            "Codex timed out. No edits imported.",
            "Codex 超时，未导入本轮修改。",
        )
        .into());
    }
    Ok(())
}

// Read a small status response from either stream and discard everything else.
// Do not show account identifiers, stderr or raw model events in the UI.
fn chatgpt_status(mut pipe: impl Read) -> io::Result<bool> {
    let mut data = Vec::new();
    pipe.by_ref().take(8192).read_to_end(&mut data)?;
    io::copy(&mut pipe, &mut io::sink())?;
    Ok(String::from_utf8_lossy(&data)
        .lines()
        .any(|s| s.trim() == "Logged in using ChatGPT"))
}

fn launch<T: Send + 'static>(
    mut cmd: Command,
    prompt: Option<String>,
    read: impl FnOnce(ChildStdout) -> io::Result<T> + Send + 'static,
    stop: &AtomicBool,
    deadline: Instant,
) -> Result<(bool, T, bool)> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    check(stop, deadline)?;
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    #[cfg(windows)]
    let group = match mone_appcontainer::ProcessGroup::track(&child) {
        Ok(group) => group,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.into());
        }
    };
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let reader = thread::spawn(move || read(stdout));
    let status = thread::spawn(move || chatgpt_status(stderr));
    let writer = thread::spawn(move || stdin.write_all(prompt.as_deref().unwrap_or("").as_bytes()));
    let result = (|| -> Result<_> {
        loop {
            check(stop, deadline)?;
            if let Some(exit) = child.try_wait()? {
                return Ok(exit);
            }
            thread::sleep(Duration::from_millis(40));
        }
    })();
    #[cfg(unix)]
    {
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    group.finish()?;
    let exit = result?;
    while !reader.is_finished() || !status.is_finished() || !writer.is_finished() {
        check(stop, deadline)?;
        thread::sleep(Duration::from_millis(15));
    }
    let err = tr("Could not read Codex response.", "无法读取 Codex 回复。");
    let written = matches!(writer.join(), Ok(Ok(())));
    Ok((
        exit.success() && written,
        reader.join().map_err(|_| err)??,
        status.join().map_err(|_| err)??,
    ))
}

pub(crate) fn run(
    task: &Task,
    cli: &Path,
    profile: Option<&Profile>,
    prompt: String,
    timeout: Duration,
    progress: &SyncSender<&'static str>,
    stop: &AtomicBool,
) -> Result<String> {
    exchange(task, prompt, timeout, progress, stop, |cwd| {
        prepare(cli, cwd, profile)
    })
}

fn exchange(
    task: &Task,
    prompt: String,
    timeout: Duration,
    progress: &SyncSender<&'static str>,
    stop: &AtomicBool,
    commands: impl FnOnce(&Path) -> Result<Commands>,
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    check(stop, deadline)?;
    let stamp = task.created()?;
    let copy = Checkout::temporary(task)?;
    let cwd = copy.path();
    let Commands { login, exec, route } = commands(&cwd)?;
    let custom = login.is_none();
    if let Some(login) = login {
        let _ = progress.try_send(tr("Checking ChatGPT sign-in", "正在检查 ChatGPT 登录"));
        let (ok, out, err) = launch(
            login,
            None,
            chatgpt_status,
            stop,
            deadline.min(Instant::now() + Duration::from_secs(15)),
        )?;
        if !ok || !(out || err) {
            return Err(tr(
            "No ChatGPT login detected. Sign in with ChatGPT in Codex, then press C to retry. No task sent.",
            "未检测到 ChatGPT 登录。请在 Codex 中使用 ChatGPT 登录，再按 C 重试。没有发送需求。",
        ).into());
        }
    }
    let _ = progress.try_send(tr("Starting local Codex", "正在启动本机 Codex"));
    let events = progress.clone();
    let (ok, reply, _): (_, Reply, _) = launch(
        exec,
        Some(prompt),
        move |pipe| turn::read_events(pipe, events),
        stop,
        deadline,
    )?;
    if let Some(route) = route {
        route.finish()?;
    }
    if !ok || !reply.completed || reply.failed {
        if custom {
            return Err(tr(
                "Codex could not complete the turn. Press C then F8 to check the API format, URL, key, model ID and tool support. No changes imported.",
                "Codex 调用失败。按 C 再按 F8 核对接口格式、地址、密钥和模型 ID，确认模型支持工具调用。未导入修改。",
            ).into());
        }
        return Err(tr(
            "Codex did not finish. Check login, usage limits, network and CLI version. Press C to retry.",
            "Codex 未完成任务。请检查登录、额度、网络和客户端版本，按 C 重试。未导入本轮修改。",
        ).into());
    }
    check(stop, deadline)?;
    if task.created()? != stamp {
        return Err(tr(
            "Copy replaced. Reopen the project.",
            "副本已更换，请重新打开项目。",
        )
        .into());
    }
    let _ = progress.try_send(tr("Reviewing changed files", "正在核对修改的文件"));
    copy.import()?;
    Ok(reply
        .text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect())
}
