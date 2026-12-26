//! F10 and the isolated bridge use a fixed HTTPS destination. The custom
//! provider adapter shares only the clean curl process and bounded pipe I/O.
use crate::{Result, tr};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const MODEL: &str = "gpt-5.4-mini";
pub const TIMEOUT_SECS: u64 = 30;
pub const KEY_ENV: &str = "FON_OPENAI_API_KEY";
pub const INPUT_LIMIT: usize = 16 * 1024;
const OUTPUT_LIMIT: usize = 256 * 1024;
pub const ENDPOINT: &str = "https://api.openai.com/v1/responses";

fn curl_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let path = {
        use std::path::{Component, Prefix};
        let root = PathBuf::from(env::var_os("SystemRoot")?);
        if !root.is_absolute()
            || !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        {
            return None;
        }
        root.join("System32").join("curl.exe")
    };
    #[cfg(not(windows))]
    let path = PathBuf::from("/usr/bin/curl");
    path.is_file().then_some(path)
}

pub fn available() -> bool {
    curl_path().is_some() && env::var_os(KEY_ENV).is_some_and(|v| !v.is_empty())
}

pub(crate) fn system_curl() -> Result<Command> {
    let path = curl_path().ok_or(tr(
        "System curl not found. Check your OS installation.",
        "未找到系统自带的 curl，请检查系统安装。",
    ))?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent().expect("absolute curl path"))
        .env_clear();
    #[cfg(windows)]
    cmd.env(
        "SystemRoot",
        path.ancestors().nth(2).expect("System32 parent"),
    );
    cmd.arg("--disable");
    Ok(cmd)
}

fn curl() -> Result<Command> {
    let mut cmd = system_curl()?;
    // --disable must come first. Neither caller-controlled text nor the key
    // appears on the command line. The last three stdout bytes are HTTP status.
    cmd.args([
        "--silent",
        "--proto",
        "=https",
        "--http1.1",
        "--proxy",
        "",
        "--noproxy",
        "*",
        "--no-location",
        "--max-redirs",
        "0",
        "--retry",
        "0",
        "--max-time",
    ])
    .arg(TIMEOUT_SECS.to_string())
    .arg("--max-filesize")
    .arg(OUTPUT_LIMIT.to_string())
    .args([
        "--write-out",
        "%{http_code}",
        "--config",
        "-",
        "--url",
        ENDPOINT,
    ]);
    Ok(cmd)
}

fn key_error() -> &'static str {
    tr(
        "Check FON_OPENAI_API_KEY and restart mOne.",
        "请检查 FON_OPENAI_API_KEY，设置后重新启动 mOne。",
    )
}

fn failed() -> &'static str {
    tr(
        "The request failed. Check the network and system curl.",
        "请求失败，请检查网络和系统自带的 curl。",
    )
}

fn timeout() -> &'static str {
    tr(
        "Request timed out after 30 seconds.",
        "请求已超时，等待超过 30 秒。",
    )
}

fn too_large() -> &'static str {
    tr("Reply exceeds 256 KiB.", "回复超过 256 KiB。")
}

fn config(input: &str, key: &str) -> Result<String> {
    if input.trim().is_empty() || input.len() > INPUT_LIMIT {
        return Err(tr("Enter up to 16 KiB of text.", "请输入问题，最多 16 KiB。").into());
    }
    // Encode the body first. Its only remaining config metacharacters are
    // quotes and backslashes, so JSON string quoting also quotes it for curl.
    // The body starts with '{', preventing data-binary's @file interpretation.
    let body = json!({
        "model": MODEL,
        "input": input,
        "store": false,
        "max_output_tokens": 1024,
    })
    .to_string();
    authenticated(&body, key)
}

fn authenticated(input: &str, key: &str) -> Result<String> {
    if key.is_empty()
        || key.len() > 512
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(key_error().into());
    }
    if input.contains(key) {
        return Err(tr(
            "Remove the API key from the question.",
            "请先从问题中移除 API 密钥。",
        )
        .into());
    }
    let quoted = serde_json::to_string(input).map_err(|_| failed())?;
    Ok(format!(
        "header = \"Content-Type: application/json\"\nheader = \"Expect:\"\nheader = \"Authorization: Bearer {key}\"\ndata-binary = {quoted}\n"
    ))
}

fn response(bytes: &[u8]) -> Result<&[u8]> {
    let (body, code) = bytes.split_at(bytes.len().saturating_sub(3));
    if body.len() > OUTPUT_LIMIT {
        return Err(too_large().into());
    }
    match code {
        [b'2', b'0'..=b'9', b'0'..=b'9'] => (),
        b"401" | b"403" => return Err(key_error().into()),
        b"429" => {
            return Err(tr(
                "Check API usage limits or quota.",
                "请检查 API 频率限制和额度。",
            )
            .into());
        }
        _ => {
            return Err(tr(
                "The API did not accept this request.",
                "API 未成功处理本次请求。",
            )
            .into());
        }
    }
    Ok(body)
}
fn answer(bytes: &[u8]) -> Result<String> {
    let body = response(bytes)?;
    let invalid = tr("No complete text reply received.", "未收到完整的文字回复。");
    let data: Value = serde_json::from_slice(body).map_err(|_| invalid)?;
    if data["status"] != "completed" || !data["error"].is_null() {
        return Err(invalid.into());
    }
    let mut text = String::new();
    for item in data["output"].as_array().ok_or(invalid)? {
        if item["type"] != "message" || item["role"] != "assistant" {
            continue;
        }
        for part in item["content"].as_array().ok_or(invalid)? {
            if part["type"] == "output_text" {
                let s = part["text"].as_str().ok_or(invalid)?;
                text.extend(
                    s.chars()
                        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t')),
                );
            }
        }
    }
    if text.trim().is_empty() {
        return Err(invalid.into());
    }
    Ok(text)
}

pub struct Request {
    child: Child,
    started: Instant,
    worker: Option<JoinHandle<io::Result<Vec<u8>>>>,
}

impl Request {
    // The URL must be validated by the caller. Use only the supplied endpoint
    // and stdin headers, never curl defaults, proxies or a redirect target.
    pub(crate) fn provider(
        endpoint: &str,
        config: String,
        limit: usize,
        timeout: u64,
    ) -> Result<Self> {
        let mut cmd = system_curl()?;
        let proto = if endpoint.starts_with("http://") {
            "=http"
        } else {
            "=https"
        };
        cmd.args([
            "--silent",
            "--globoff",
            "--proto",
            proto,
            "--http1.1",
            "--proxy",
            "",
            "--noproxy",
            "*",
            "--no-location",
            "--max-redirs",
            "0",
            "--retry",
            "0",
            "--connect-timeout",
            "15",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
        ])
        .arg(limit.to_string())
        .args([
            "--write-out",
            "%{http_code}",
            "--config",
            "-",
            "--url",
            endpoint,
        ]);
        Self::bounded(cmd, config, limit)
    }

    pub fn start(input: &str) -> Result<Self> {
        if crate::protection::sensitive_text(input) {
            return Err(tr(
                "Possible credential. Nothing sent.",
                "疑似包含凭据，已阻止发送。",
            )
            .into());
        }
        let key = env::var(KEY_ENV).map_err(|_| key_error())?;
        Self::spawn(curl()?, config(input, &key)?)
    }

    fn spawn(cmd: Command, config: String) -> Result<Self> {
        Self::bounded(cmd, config, OUTPUT_LIMIT)
    }

    fn bounded(mut cmd: Command, config: String, limit: usize) -> Result<Self> {
        let started = Instant::now();
        let child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| failed())?;
        let mut request = Self {
            child,
            started,
            worker: None,
        };
        let mut tx = request.child.stdin.take().ok_or_else(failed)?;
        let rx = request.child.stdout.take().ok_or_else(failed)?;
        // curl parses the entire stdin config before it makes the transfer.
        // Even a full Windows pipe must never block the UI or its Cancel action.
        let worker = thread::Builder::new()
            .spawn(move || {
                tx.write_all(config.as_bytes())?;
                drop(tx);
                drop(config);
                let mut response = Vec::new();
                // Three status bytes plus one overflow byte. Don't rely on a
                // Content-Length header or a particular curl version for the cap.
                rx.take((limit + 4) as u64).read_to_end(&mut response)?;
                Ok(response)
            })
            .map_err(|_| failed())?;
        request.worker = Some(worker);
        Ok(request)
    }

    pub fn model(body: &Value) -> Result<Self> {
        let key = env::var(KEY_ENV).map_err(|_| key_error())?;
        Self::spawn(curl()?, authenticated(&serde_json::to_string(body)?, &key)?)
    }
    pub fn poll(&mut self) -> Result<Option<String>> {
        self.receive()?.as_deref().map(answer).transpose()
    }
    pub fn stream(&mut self) -> Result<Option<Vec<u8>>> {
        self.receive()?
            .map(|body| response(&body).map(|b| b.to_vec()))
            .transpose()
    }
    fn receive(&mut self) -> Result<Option<Vec<u8>>> {
        if self.started.elapsed() >= Duration::from_secs(TIMEOUT_SECS) {
            self.stop();
            return Err(timeout().into());
        }
        self.read_pipes()
    }

    pub(crate) fn read_pipes(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(status) = self.child.try_wait().map_err(|_| failed())? else {
            return Ok(None);
        };
        match status.code() {
            Some(0) => (),
            Some(28) => return Err(timeout().into()),
            Some(63) => return Err(too_large().into()),
            _ => return Err(failed().into()),
        }
        if !self.worker.as_ref().ok_or_else(failed)?.is_finished() {
            return Ok(None);
        }
        let data = self
            .worker
            .take()
            .ok_or_else(failed)?
            .join()
            .map_err(|_| failed())?
            .map_err(|_| failed())?;
        Ok(Some(data))
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-test_KEY-123";

    #[test]
    fn only_the_approved_input_is_sent_as_data() {
        let input = "@file\n中文 \"\r\nurl = \"file:///example\"\n\\\t\u{1a}\0";
        let cfg = config(input, KEY).unwrap();
        let lines: Vec<_> = cfg.lines().collect();
        assert_eq!(lines.len(), 4);
        assert_eq!(
            lines[2],
            format!("header = \"Authorization: Bearer {KEY}\"")
        );
        let encoded = lines[3].strip_prefix("data-binary = ").unwrap();
        let body: String = serde_json::from_str(encoded).unwrap();
        assert!(body.starts_with('{'));
        assert!(!body.contains(KEY));
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"model": MODEL, "input": input, "store": false, "max_output_tokens": 1024}),
        );
    }

    #[test]
    fn rejects_key_injection_and_oversize_input() {
        for key in [
            "",
            "abc\r\nurl",
            "foo\"",
            "bad key",
            "中文",
            "a\\b",
            &"a".repeat(513),
        ] {
            assert_eq!(config("hello", key).unwrap_err().to_string(), key_error());
        }
        assert!(config(&format!("my key {KEY}"), KEY).is_err());
        assert!(config(" \t\n", KEY).is_err());
        assert!(config(&"a".repeat(INPUT_LIMIT), KEY).is_ok());
        assert!(config(&"中".repeat(INPUT_LIMIT / 3 + 1), KEY).is_err());
    }

    #[test]
    fn fixed_system_command_uses_only_one_https_destination() {
        let Some(path) = curl_path() else { return };
        let cmd = curl().unwrap();
        assert!(path.is_absolute());
        assert_eq!(cmd.get_program(), path);
        assert_eq!(cmd.get_current_dir(), path.parent());
        assert!(cmd.get_envs().all(|(name, _)| name == "SystemRoot"));
        let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
        assert_eq!(args[0], "--disable");
        assert_eq!(args.iter().filter(|s| s.contains("://")).count(), 1);
        for pair in [
            ["--url", ENDPOINT],
            ["--proto", "=https"],
            ["--config", "-"],
            ["--proxy", ""],
            ["--max-redirs", "0"],
            ["--retry", "0"],
            ["--max-time", "30"],
            ["--max-filesize", "262144"],
            ["--write-out", "%{http_code}"],
        ] {
            assert!(args.windows(2).any(|w| w == pair), "{pair:?}");
        }
    }

    #[test]
    fn reads_only_assistant_output_text_and_strips_control_codes() {
        let body = json!({"status": "completed", "output": [
            {"type":"reasoning", "content":[{"type":"output_text", "text":"ignore"}]},
            {"type":"message", "role":"user", "content":[{"type":"output_text", "text":"ignore"}]},
            {"type":"message", "role":"assistant", "content":[
                {"type":"output_text", "text":"你好\n"},
                {"type":"other", "text":"ignore"},
                {"type":"output_text", "text":"\tOK\x1b\u{009b}"},
            ]},
        ]});
        let response = |code| format!("{body}{code}");
        assert_eq!(answer(response("200").as_bytes()).unwrap(), "你好\n\tOK");
        for code in ["000", "101", "2xx", "301", "401", "403", "429", "500"] {
            let err = answer(response(code).as_bytes()).unwrap_err().to_string();
            assert!(!err.contains("你好"));
        }
    }

    #[test]
    fn rejects_truncated_or_unusable_replies() {
        for reply in [
            "",
            "120",
            "invalid200",
            r#"{"status":"incomplete","output":[]}200"#,
            r#"{"status":"completed","output":[]}200"#,
            r#"{"status":"completed","error":{"message":"private"}}200"#,
        ] {
            let err = answer(reply.as_bytes()).unwrap_err().to_string();
            assert!(!err.contains("private"));
        }
        let mut oversized = vec![b' '; OUTPUT_LIMIT + 1];
        oversized.extend_from_slice(b"200");
        assert_eq!(answer(&oversized).unwrap_err().to_string(), too_large());
    }

    #[test]
    fn cancellation_and_timeout_stop_a_blocked_writer() {
        // A child copy of this test stands in for a process ignoring stdin.
        const CHILD: &str = "FON_TEST_CONNECTOR_WAIT";
        if env::var_os(CHILD).is_some() {
            thread::sleep(Duration::from_secs(5));
            return;
        }
        let blocked = || {
            let mut cmd = Command::new(env::current_exe().unwrap());
            cmd.env_clear().env(CHILD, "1").args([
                "--exact",
                "connector::tests::cancellation_and_timeout_stop_a_blocked_writer",
            ]);
            #[cfg(windows)]
            cmd.env("SystemRoot", env::var_os("SystemRoot").unwrap());
            Request::spawn(cmd, "x".repeat(128 * 1024)).unwrap()
        };
        let mut req = blocked();
        assert!(req.poll().unwrap().is_none());
        req.started -= Duration::from_secs(TIMEOUT_SECS);
        assert_eq!(req.poll().unwrap_err().to_string(), timeout());
        assert!(req.child.try_wait().unwrap().is_some());

        let mut req = blocked();
        let worker = req.worker.take().unwrap();
        drop(req);
        assert!(worker.join().is_ok());
    }
}
