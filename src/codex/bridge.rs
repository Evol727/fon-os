//! A Responses-only bridge. The listener and CLI run *inside* the same
//! network-isolated job. The host takes untrusted JSON over inherited pipes,
//! rebuilds the request, and passes only a bounded SSE body back.
use crate::{Result, Task, connector, protection, sandbox, tr};
use serde_json::{Value, json};
#[cfg(test)]
pub(super) mod tests;
use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
const FRAME: usize = 2 * 1024 * 1024;
pub const CALLS: usize = 12;
const PAUSE: Duration = Duration::from_millis(25);
fn denied() -> &'static str {
    tr(
        "Model request blocked. No files imported.",
        "模型请求不符合限制，未导入改动。",
    )
}
fn failed() -> &'static str {
    tr(
        "Isolated Codex stopped. Check the CLI and sandbox. No files imported.",
        "隔离中的 Codex 未完成。请检查客户端和沙箱，未导入改动。",
    )
}
fn frame(mut output: impl Write, data: &[u8]) -> io::Result<()> {
    if data.len() > FRAME {
        return Err(io::Error::other("oversized frame"));
    }
    output.write_all(&(data.len() as u32).to_be_bytes())?;
    output.write_all(data)?;
    output.flush()
}
fn packet(mut input: impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let length = u32::from_be_bytes(len) as usize;
    if length > FRAME {
        return Err(io::Error::other("oversized frame"));
    }
    let mut data = vec![0; length];
    input.read_exact(&mut data)?;
    Ok(data)
}

fn request(data: &[u8]) -> Result<Value> {
    if data.len() > FRAME || protection::credential_literal(std::str::from_utf8(data)?) {
        return Err(denied().into());
    }
    let raw: Value = serde_json::from_slice(data)?;
    if raw["model"] != connector::MODEL || raw["stream"] != true {
        return Err(denied().into());
    }
    let input = raw["input"].as_array().ok_or_else(denied)?;
    if input.is_empty() {
        return Err(denied().into());
    }
    for item in input {
        match item["type"].as_str() {
            Some("message") => {
                let parts = item["content"].as_array().ok_or_else(denied)?;
                if parts.iter().any(|p| {
                    !matches!(p["type"].as_str(), Some("input_text" | "output_text"))
                        || !p["text"].is_string()
                }) {
                    return Err(denied().into());
                }
            }
            Some("function_call" | "custom_tool_call" | "reasoning") => (),
            Some("function_call_output" | "custom_tool_call_output")
                if item["output"].is_string() => {}
            _ => return Err(denied().into()),
        }
    }
    // No remote MCP, file references, web search, hosted shells, background
    // tasks, arbitrary models, extra URLs, headers, or previous_response_id.
    let tools: Vec<_> = raw["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| matches!(t["type"].as_str(), Some("function" | "custom")))
        .collect();
    let mut body = json!({"model":connector::MODEL,"stream":true,"store":false,
        "max_output_tokens":8192,"input":input,"tools":tools,"include":["reasoning.encrypted_content"]});
    if let Some(s) = raw["instructions"].as_str() {
        body["instructions"] = s.into();
    }
    if protection::credential_literal(&body.to_string()) {
        return Err(denied().into());
    }
    Ok(body)
}

pub fn run(
    task: &Task,
    cli: &Path,
    prompt: String,
    policy: sandbox::Policy,
    progress: &SyncSender<&'static str>,
    stop: &AtomicBool,
) -> Result<String> {
    let sandbox::Policy::Sandbox(timeout) = policy else {
        return Err(denied().into());
    };
    let start = Instant::now();
    let check = || -> Result<()> {
        if stop.load(Ordering::Acquire) {
            return Err(tr("Cancelled", "已停止").into());
        }
        if start.elapsed() >= timeout {
            return Err(tr("Sandbox timed out.", "沙箱超时，未导入改动。").into());
        }
        Ok(())
    };
    let _ = progress.try_send(tr("Starting isolated Codex", "正在隔离环境中启动 Codex"));
    exchange(
        task,
        &std::env::current_exe()?,
        cli,
        prompt,
        &check,
        |body| {
            check()?;
            let _ = progress.try_send(tr("Requesting model response", "正在请求模型回复"));
            let mut call = connector::Request::model(body)?;
            loop {
                check()?;
                if let Some(result) = call.stream()? {
                    let _ = progress.try_send(tr("Working in the sandbox", "正在沙箱中处理文件"));
                    return Ok(result);
                }
                thread::sleep(PAUSE);
            }
        },
    )
}

fn exchange(
    task: &Task,
    exe: &Path,
    cli: &Path,
    prompt: String,
    check: &impl Fn() -> Result<()>,
    mut send: impl FnMut(&Value) -> Result<Vec<u8>>,
) -> Result<String> {
    check()?;
    let (mut job, mut output, mut err, input) = sandbox::Run::agent(task, exe, cli)?;
    let mut input = input.ok_or_else(failed)?;
    // Never block cancellation on a full pipe. Closing the job closes its
    // inherited handles too, including those of any still-running children.
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(1);
    let (to_guest, from_host) = mpsc::sync_channel::<Vec<u8>>(1);
    thread::spawn(move || {
        while let Ok(data) = packet(&mut output) {
            if tx.send(data).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        for data in from_host {
            if frame(&mut input, &data).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        #[cfg(test)]
        {
            let _ = io::copy(&mut err.by_ref().take(4096), &mut io::stderr());
        }
        let _ = io::copy(&mut err, &mut io::sink());
    });
    to_guest.send(prompt.into_bytes()).map_err(|_| failed())?;
    let mut requests = 0;
    let text = loop {
        check()?;
        let packet = match rx.recv_timeout(PAUSE) {
            Ok(v) => v,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err(failed().into()),
        };
        match packet.split_first() {
            Some((b'Q', json)) if requests < CALLS => {
                requests += 1;
                let body = request(json)?;
                check()?;
                let reply = send(&body)?;
                check()?;
                to_guest.try_send(reply).map_err(|_| failed())?;
            }
            Some((b'F', answer)) if requests > 0 && answer.len() <= 48000 => {
                break std::str::from_utf8(answer)?
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .collect::<String>();
            }
            _ => return Err(denied().into()),
        }
    };
    loop {
        check()?;
        if let Some(exit) = job.try_wait()? {
            if !exit.success() {
                return Err(failed().into());
            }
            break;
        }
        thread::sleep(PAUSE);
    }
    drop(to_guest);
    check()?;
    job.import()?;
    Ok(text)
}

// Guest code below. It receives no host credential, URL, user configuration
// or TLS settings. A new loopback capability and home are created every turn.
pub fn guest() -> Result<()> {
    // The private entry point is only meaningful in our Linux mount layout.
    if !cfg!(target_os = "linux")
        || std::env::var("FON_SANDBOX").as_deref() != Ok("1")
        || std::env::current_exe()? != Path::new("/mOne")
        || std::env::current_dir()? != Path::new("/work")
        || std::env::var("HOME").as_deref() != Ok("/home/mOne")
    {
        return Err(denied().into());
    }
    let (tx, rx) = mpsc::sync_channel(1);
    // A cancelled Windows host closes WSL stdin. Stop even if the CLI is
    // waiting for a tool and no HTTP connection is currently open.
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(data) = packet(&mut input) {
            if tx.send(data).is_err() {
                return;
            }
        }
        std::process::exit(1);
    });
    let prompt = String::from_utf8(rx.recv()?)?;
    let home =
        std::path::PathBuf::from(std::env::var_os("HOME").ok_or_else(failed)?).join(".codex");
    fs::create_dir(&home)?;
    crate::directory(&home)?;
    let listen = TcpListener::bind(("127.0.0.1", 0))?;
    listen.set_nonblocking(true)?;
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|_| failed())?;
    let path = format!("/{:032x}/v1", u128::from_le_bytes(nonce));
    let url = format!("http://{}{path}", listen.local_addr()?);
    fs::write(
        home.join("config.toml"),
        format!(
            r#"
model = "{}"
model_provider = "mOne"
cli_auth_credentials_store = "file"
check_for_update_on_startup = false
web_search = "disabled"
approval_policy = "never"
sandbox_mode = "workspace-write"
[sandbox_workspace_write]
network_access = false
[model_providers.mOne]
name = "mOne"
base_url = "{url}"
wire_api = "responses"
requires_openai_auth = false
request_max_retries = 0
stream_max_retries = 0
supports_websockets = false
[analytics]
enabled = false
[feedback]
enabled = false
[features]
plugins = false
apps = false
memories = false
"#,
            connector::MODEL
        ),
    )?;
    let mut cmd = Command::new("/codex");
    cmd.env("CODEX_HOME", &home);
    cmd.env("CODEX_SQLITE_HOME", &home)
        .env("CODEX_SANDBOX_NETWORK_DISABLED", "1")
        .env("USER", "mOne")
        .env("USERNAME", "mOne")
        .args(["exec", "--json", "--skip-git-repo-check", "--ephemeral"]);
    let worker = thread::spawn(move || {
        let (progress, _) = mpsc::sync_channel(1);
        super::turn::run(cmd, prompt, progress)
            .map(|r| r.text)
            .map_err(|e| e.to_string())
    });
    while !worker.is_finished() {
        match listen.accept() {
            Ok((stream, _)) => forward(stream, &format!("{path}/responses"), &rx)?,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(PAUSE),
            Err(e) => return Err(e.into()),
        }
    }
    let message = worker.join().map_err(|_| failed())??;
    frame(io::stdout().lock(), format!("F{message}").as_bytes())?;
    Ok(())
}

fn forward(mut socket: TcpStream, path: &str, rx: &mpsc::Receiver<Vec<u8>>) -> Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut data = vec![];
    let (start, len) = loop {
        let mut buf = [0u8; 8192];
        let n = socket.read(&mut buf)?;
        if n == 0 || data.len() >= 32768 {
            return Err(denied().into());
        }
        data.extend_from_slice(&buf[..n]);
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        if let httparse::Status::Complete(start) = req.parse(&data)? {
            if req.method != Some("POST") || req.path != Some(path) {
                return Err(denied().into());
            }
            let mut len = None;
            for header in req.headers.iter() {
                if header.name.eq_ignore_ascii_case("transfer-encoding")
                    || header.name.eq_ignore_ascii_case("content-encoding")
                {
                    return Err(denied().into());
                }
                if header.name.eq_ignore_ascii_case("content-length") {
                    if len.is_some() {
                        return Err(denied().into());
                    }
                    len = Some(std::str::from_utf8(header.value)?.parse::<usize>()?);
                }
            }
            break (start, len.filter(|n| *n < FRAME).ok_or_else(denied)?);
        }
    };
    if data.len() > start + len {
        return Err(denied().into());
    }
    let used = data.len();
    data.resize(start + len, 0);
    socket.read_exact(&mut data[used..])?;
    data[start - 1] = b'Q';
    frame(io::stdout().lock(), &data[start - 1..])?;
    let response = rx.recv()?;
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.len()
    )?;
    socket.write_all(&response)?;
    Ok(())
}
