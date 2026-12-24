//! Fork over Codex's local stdio protocol. The interactive fork command on
//! some desktop builds refuses permission overrides. Keep those overrides on
//! the interactive resume and never start a model turn during this handoff.
use super::{normalized, uuid};
use crate::{Result, git, tr};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::Stdio,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn exchange(input: impl Read, mut output: impl Write, source: &str, work: &Path) -> Option<String> {
    // The response can include metadata and preview text. Never log it or
    // forward server errors. Request no turns and bound all reads combined.
    let mut messages = BufReader::new(input.take(2 * 1024 * 1024)).split(b'\n');
    let mut reply = |id: u32| -> Option<Value> {
        for line in &mut messages {
            let row: Value = serde_json::from_slice(&line.ok()?).ok()?;
            if row.get("method").is_none() && row["id"] == id {
                return row.get("result").cloned();
            }
        }
        None
    };
    let init = json!({"method":"initialize","id":1,"params":{
        "clientInfo":{"name":"mOne","version":env!("CARGO_PKG_VERSION")}
    }});
    writeln!(output, "{init}").ok()?;
    output.flush().ok()?;
    reply(1)?;
    writeln!(output, "{}", json!({"method":"initialized","params":{}})).ok()?;
    let request = json!({"method":"thread/fork","id":2,"params":{
        "threadId":source,"cwd":work,"excludeTurns":true,
        "ephemeral":false,"sandbox":"read-only","approvalPolicy":"on-request"
    }});
    writeln!(output, "{request}").ok()?;
    output.flush().ok()?;
    let result = reply(2)?;
    let thread = &result["thread"];
    let id = thread["id"].as_str()?;
    (uuid(id)
        && id != source
        && thread["forkedFromId"] == source
        && thread["ephemeral"] == false
        && normalized(Path::new(thread["cwd"].as_str()?)) == work)
        .then(|| id.to_owned())
}

pub(super) fn create(program: &str, work: &Path, source: &str) -> Result<String> {
    let error = tr(
        "Could not fork the selected chat. Check Codex and retry with F7.",
        "未能接入所选对话，请检查 Codex 版本后按 F7 重试。",
    );
    let mut child = git::in_dir(program, work)
        .args(["app-server", "--listen", "stdio://"])
        .env_remove("FON_CONTEXT")
        .env_remove("FON_OUTBOX")
        .env_remove("FON_CLI")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| error)?;
    let mut input = child.stdout.take().expect("piped stdout");
    let output = child.stdin.take().expect("piped stdin");
    let source = source.to_owned();
    let work = work.to_owned();
    let (send, receive) = mpsc::sync_channel(1);
    let worker = thread::Builder::new().spawn(move || {
        let _ = send.send(exchange(&mut input, output, &source, &work));
        let _ = std::io::copy(&mut input, &mut std::io::sink());
    });
    let result = worker
        .ok()
        .and_then(|_| receive.recv_timeout(Duration::from_secs(20)).ok())
        .flatten();
    // Closing stdin lets the server persist the fork and release the thread
    // writer lock. Never race the interactive client against a live writer.
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return result.ok_or_else(|| error.into()),
            Ok(Some(_)) => return Err(error.into()),
            Ok(None) if result.is_some() => thread::sleep(Duration::from_millis(25)),
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(error.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "33333333-0000-4000-8000-000000000003";
    const FORK: &str = "77777777-0000-4000-8000-000000000007";

    fn response(thread: Value) -> String {
        let ready = json!({"id":1,"result":{}});
        let event = json!({"method":"thread/started","params":{}});
        let fork = json!({"id":2,"result":{"thread":thread}});
        format!("{ready}\n{event}\n{fork}\n")
    }

    #[test]
    fn local_fork_never_submits_a_prompt() {
        let work = Path::new("test copy");
        let reply = response(json!({"id":FORK,"cwd":work,"forkedFromId":SOURCE,"ephemeral":false}));
        let mut sent = Vec::new();
        assert_eq!(
            exchange(reply.as_bytes(), &mut sent, SOURCE, work).as_deref(),
            Some(FORK)
        );
        let messages: Vec<Value> = serde_json::Deserializer::from_slice(&sent)
            .into_iter()
            .collect::<serde_json::Result<_>>()
            .unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|m| m["method"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["initialize", "initialized", "thread/fork"]
        );
        let params = &messages[2]["params"];
        assert_eq!(params["cwd"], "test copy");
        assert_eq!(params["threadId"], SOURCE);
        assert_eq!(params["excludeTurns"], true);
        assert_eq!(params["sandbox"], "read-only");
    }

    #[test]
    fn rejects_unverified_forks_and_errors() {
        let work = Path::new("test copy");
        for (field, value) in [
            ("cwd", json!("original")),
            ("id", json!(SOURCE)),
            ("id", json!("--last")),
            ("forkedFromId", json!(FORK)),
            ("ephemeral", json!(true)),
        ] {
            let mut thread = json!({"id":FORK,"cwd":work,"forkedFromId":SOURCE,"ephemeral":false});
            thread[field] = value;
            assert_eq!(
                exchange(response(thread).as_bytes(), Vec::new(), SOURCE, work),
                None
            );
        }
        let mut output = Vec::new();
        assert_eq!(
            exchange(
                br#"{"id":1,"error":{"message":"internal"}}"#.as_slice(),
                &mut output,
                SOURCE,
                work
            ),
            None
        );
        assert_eq!(output.as_slice().lines().count(), 1);
    }
}
