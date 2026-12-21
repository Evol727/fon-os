//! A single non-interactive turn. Send the user's text through stdin only.
//! Consume structured events, never echo command output or raw model logs.
use crate::{Result, tr};
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    thread,
    time::Duration,
};

#[derive(Default, Debug)]
pub(crate) struct Reply {
    pub text: String,
    pub thread: Option<String>,
    completed: bool,
    failed: bool,
}

impl Reply {
    fn event(&mut self, row: &Value) -> Option<&'static str> {
        let kind = row.get("type")?.as_str()?;
        let item = &row["item"];
        match kind {
            "thread.started" => {
                self.thread = row["thread_id"]
                    .as_str()
                    .filter(|s| super::uuid(s))
                    .map(str::to_owned);
                Some(tr("Conversation opened", "已打开对话"))
            }
            "turn.started" => Some(tr("Codex is working", "Codex 正在处理需求")),
            "item.started" => match item["type"].as_str()? {
                "command_execution" => Some(tr("Running a command", "正在运行命令")),
                "file_change" => Some(tr("Editing files", "正在修改文件")),
                "mcp_tool_call" => Some(tr("Calling a tool", "正在使用工具")),
                _ => None,
            },
            "item.completed" => match item["type"].as_str()? {
                "agent_message" => {
                    self.text = item["text"].as_str()?.chars().take(12000).collect();
                    Some(tr("Received a reply", "已收到助手回复"))
                }
                "file_change" => Some(tr("File edit reported", "助手已报告文件变更")),
                "command_execution" => Some(tr("Command finished", "命令已结束")),
                _ => None,
            },
            "turn.completed" => {
                self.completed = true;
                Some(tr("Turn complete", "本轮执行结束"))
            }
            "turn.failed" => {
                self.failed = true;
                Some(tr("Turn failed", "本轮执行失败"))
            }
            "error" => Some(tr("Codex reported an error", "Codex 报告错误")),
            _ => None,
        }
    }
}

fn read_events(stream: impl Read, progress: SyncSender<&'static str>) -> io::Result<Reply> {
    let mut reader = BufReader::new(stream);
    let mut reply = Reply::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader
            .by_ref()
            .take(1024 * 1024)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        if !line.ends_with(b"\n") && line.len() == 1024 * 1024 {
            reader.skip_until(b'\n')?;
            continue;
        }
        if let Ok(row) = serde_json::from_slice::<Value>(&line) {
            if let Some(message) = reply.event(&row) {
                let _ = progress.try_send(message);
            }
        }
    }
    Ok(reply)
}

#[cfg(unix)]
fn stop_group(pid: u32) {
    let _ = Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub(crate) fn run(
    mut cmd: Command,
    prompt: String,
    progress: SyncSender<&'static str>,
    stop: &Arc<AtomicBool>,
) -> Result<Reply> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    if stop.load(Ordering::Acquire) {
        return Err(tr("Cancelled", "已停止").into());
    }
    let mut child = cmd
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    #[cfg(windows)]
    let group = match fon_appcontainer::track_process(&child) {
        Ok(group) => group,
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err.into());
        }
    };
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let writer = thread::spawn(move || stdin.write_all(prompt.as_bytes()));
    let reader = thread::spawn(move || read_events(stdout, progress));
    let status = loop {
        if stop.load(Ordering::Acquire) {
            #[cfg(unix)]
            stop_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Err(tr("Cancelled", "已停止").into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.into());
            }
        }
    };
    #[cfg(windows)]
    drop(group);
    let err = tr(
        "Codex did not complete. Check login, network or CLI version in Advanced.",
        "Codex 未完成任务。请检查登录、网络或版本，或在高级工具中打开助手。",
    );
    let reply = reader.join().map_err(|_| err)??;
    if !status.success() || !reply.completed || reply.failed || !matches!(writer.join(), Ok(Ok(())))
    {
        return Err(err.into());
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_completed_turns_and_messages_count() {
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let data = concat!(
            "{\"type\":\"thread.started\",\"thread_id\":\"--last\"}\n",
            "{\"type\":\"item.completed\",\"item\":{\"type\":\"command_execution\",\"aggregated_output\":\"secret\"}}\n",
            "{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"done\"}}\n",
            "{\"type\":\"turn.completed\"}\n"
        );
        let reply = read_events(data.as_bytes(), tx).unwrap();
        assert!(reply.completed && !reply.failed && reply.thread.is_none());
        assert_eq!(reply.text, "done");
        assert!(rx.iter().all(|line| !line.contains("secret")));
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let reply = read_events(&b"{\"type\":\"turn.failed\"}\n"[..], tx).unwrap();
        assert!(reply.failed && !reply.completed);
    }
}
