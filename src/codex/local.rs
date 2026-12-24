//! One local ChatGPT turn. The official CLI owns authentication and command
//! permissions. A checked checkout keeps unsuccessful edits out of the copy.
use super::turn::{self, Reply};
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

fn command(cli: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(cli);
    #[cfg(windows)]
    crate::agent::desktop_codex(&mut cmd);
    cmd.current_dir(cwd);
    // Never turn a missing desktop login into an API request.
    for key in [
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

fn execution(cli: &Path, cwd: &Path) -> Command {
    let mut cmd = command(cli, cwd);
    cmd.args([
        "exec",
        "--json",
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "--sandbox",
        "workspace-write",
        "--web-search",
        "disabled",
        "--no-subagents",
        "--no-read-memories",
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
    cmd.arg("-");
    cmd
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
    prompt: String,
    timeout: Duration,
    progress: &SyncSender<&'static str>,
    stop: &AtomicBool,
) -> Result<String> {
    exchange(task, prompt, timeout, progress, stop, |cwd| {
        let mut login = command(cli, cwd);
        login.args(["login", "status"]);
        (login, execution(cli, cwd))
    })
}

fn exchange(
    task: &Task,
    prompt: String,
    timeout: Duration,
    progress: &SyncSender<&'static str>,
    stop: &AtomicBool,
    commands: impl FnOnce(&Path) -> (Command, Command),
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    check(stop, deadline)?;
    let stamp = task.created()?;
    let copy = Checkout::temporary(task)?;
    let cwd = copy.path();
    let _ = progress.try_send(tr("Checking ChatGPT sign-in", "正在检查 ChatGPT 登录"));
    let (login, exec) = commands(&cwd);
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
    let _ = progress.try_send(tr("Starting local Codex", "正在启动本机 Codex"));
    let events = progress.clone();
    let (ok, reply, _): (_, Reply, _) = launch(
        exec,
        Some(prompt),
        move |pipe| turn::read_events(pipe, events),
        stop,
        deadline,
    )?;
    if !ok || !reply.completed || reply.failed {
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
