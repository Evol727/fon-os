//! One authenticated loopback route per approved local Codex turn.
//! Only mOne holds the upstream credential. Codex receives a fresh token,
//! and neither URL nor model can be changed by an incoming request.
mod chat;
mod messages;
mod sse;
#[cfg(test)]
mod tests;

use super::provider::{Profile, Wire};
use crate::{Result, connector, tr};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const LIMIT: usize = 8 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(20);

pub(super) struct Route {
    shutdown: Arc<AtomicBool>,
    worker: Option<JoinHandle<std::result::Result<(), String>>>,
}

impl Route {
    pub fn start(profile: &Profile) -> Result<(Self, Profile)> {
        let key = profile.credential()?;
        connector::system_curl()?;
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let mut random = [0u8; 32];
        getrandom::getrandom(&mut random).map_err(|_| "Cannot initialize local Codex route")?;
        let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let base = format!("http://{}/v1", listener.local_addr()?);
        let local = Profile::new_with_wire(&profile.model, &base, &token, None, Wire::Responses)?;
        let mut server = Server {
            token: format!("Bearer {token}"),
            model: profile.model.clone(),
            endpoint: profile.endpoint(),
            wire: profile.wire,
            key,
            reasoning: HashMap::new(),
            turns: 0,
        };
        let shutdown = Arc::new(AtomicBool::new(false));
        let signal = shutdown.clone();
        let worker = thread::Builder::new()
            .spawn(move || server.serve(listener, &signal).map_err(|e| e.to_string()))?;
        Ok((
            Self {
                shutdown,
                worker: Some(worker),
            },
            local,
        ))
    }

    pub fn finish(mut self) -> Result<()> {
        self.shutdown.store(true, Ordering::Release);
        self.worker
            .take()
            .expect("route")
            .join()
            .map_err(|_| tr("Model route stopped.", "模型转换已中断。"))??;
        Ok(())
    }
}
impl Drop for Route {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Server {
    token: String,
    model: String,
    endpoint: String,
    wire: Wire,
    key: Option<String>,
    reasoning: HashMap<String, String>,
    turns: usize,
}

fn invalid() -> &'static str {
    tr(
        "Invalid or incomplete model reply. Check the API format and tool support in F8.",
        "模型回复不完整或格式不匹配，请在 F8 核对接口格式和工具调用支持。",
    )
}

impl Server {
    fn serve(&mut self, listener: TcpListener, stop: &AtomicBool) -> Result<()> {
        while !stop.load(Ordering::Acquire) {
            let mut socket = match listener.accept() {
                Ok((s, _)) => s,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(POLL);
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            socket.set_nonblocking(false)?;
            socket.set_read_timeout(Some(Duration::from_millis(750)))?;
            socket.set_write_timeout(Some(Duration::from_secs(2)))?;
            let Ok(raw) = read_request(&mut socket, &self.token) else {
                let _ = socket.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            };
            if stop.load(Ordering::Acquire) {
                break;
            }
            let data = match self.convert(&raw, stop) {
                Ok(data) => data,
                Err(e) => {
                    // Ensure the CLI gets a terminal failure without leaking any
                    // upstream body, request header, or server diagnostic.
                    let _ = socket.write_all(
                        b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    return Err(e);
                }
            };
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            )?;
            socket.write_all(&data)?;
        }
        Ok(())
    }

    fn convert(&mut self, raw: &[u8], stop: &AtomicBool) -> Result<Vec<u8>> {
        let mut input: Value = serde_json::from_slice(raw).map_err(|_| invalid())?;
        if input["model"] != self.model
            || input["stream"] != true
            || !input["previous_response_id"].is_null()
        {
            return Err(tr(
                "Unexpected Codex request. Nothing forwarded.",
                "Codex 请求与本轮设置不符，未转发。",
            )
            .into());
        }
        // Reasoning for tool calls is scoped to this model, API and turn.
        // It is only replayed to the same provider, outside Codex's history.
        if let Some(items) = input["input"].as_array_mut() {
            for item in items {
                if matches!(
                    item["type"].as_str(),
                    Some("function_call" | "custom_tool_call")
                ) {
                    if let Some(text) = item["call_id"]
                        .as_str()
                        .and_then(|id| self.reasoning.get(id))
                    {
                        item["reasoning_content"] = text.clone().into();
                    }
                }
            }
        }
        let body = match self.wire {
            Wire::Chat => chat::request(&input),
            Wire::Messages => messages::request(&input),
            Wire::Responses => return Err(invalid().into()),
        }
        .map_err(|_| {
            tr(
                "Cannot translate this Codex request. Check the model and tools.",
                "无法转换本次 Codex 请求，请检查模型与工具支持。",
            )
        })?;
        if body["model"] != self.model {
            return Err(invalid().into());
        }
        let data = self.post(&body, stop)?;
        let frames = sse::parse(&data).map_err(|_| invalid())?;
        let mut items = match self.wire {
            Wire::Chat => chat::response(&input, &frames),
            Wire::Messages => messages::response(&input, &frames),
            Wire::Responses => unreachable!(),
        }
        .map_err(|_| invalid())?;
        if items.is_empty() {
            return Err(invalid().into());
        }
        for item in &mut items {
            if let Some(text) = item
                .as_object_mut()
                .and_then(|o| o.remove("reasoning_content"))
            {
                if let (Some(id), Some(text)) = (item["call_id"].as_str(), text.as_str()) {
                    let used: usize = self.reasoning.iter().map(|(k, v)| k.len() + v.len()).sum();
                    if used + id.len() + text.len() > LIMIT {
                        return Err(invalid().into());
                    }
                    self.reasoning.insert(id.to_owned(), text.to_owned());
                }
            }
        }
        self.turns += 1;
        sse::encode(&self.model, self.turns, items, &frames)
    }

    fn post(&self, body: &Value, stop: &AtomicBool) -> Result<Vec<u8>> {
        let config = self.config(body)?;
        if stop.load(Ordering::Acquire) {
            return Err("Stopped".into());
        }
        let mut transfer = connector::Request::provider(&self.endpoint, config, LIMIT, 300)?;
        loop {
            if stop.load(Ordering::Acquire) {
                return Err("Stopped".into());
            }
            if let Some(mut result) = transfer.read_pipes().map_err(|_| {
                tr(
                    "Provider transfer failed. Check the network, URL and system curl.",
                    "连接服务失败，请检查网络、接口地址和系统 curl。",
                )
            })? {
                if !(3..=LIMIT + 3).contains(&result.len()) {
                    return Err(invalid().into());
                }
                let code = result.split_off(result.len() - 3);
                match code.as_slice() {
                    [b'2', b'0'..=b'9', b'0'..=b'9'] => return Ok(result),
                    b"401" | b"403" => {
                        return Err(tr(
                            "Provider rejected credentials. Check the key in F8.",
                            "服务拒绝认证，请在 F8 核对密钥和权限。",
                        )
                        .into());
                    }
                    b"429" => {
                        return Err(tr(
                            "Provider rate or quota limit reached.",
                            "服务限流或可用额度不足。",
                        )
                        .into());
                    }
                    _ => {
                        return Err(tr(
                            "Provider rejected the request. Check URL, format and model ID in F8.",
                            "服务未接受请求，请在 F8 核对地址、接口格式和模型 ID。",
                        )
                        .into());
                    }
                }
            }
            thread::sleep(POLL);
        }
    }

    fn config(&self, body: &Value) -> Result<String> {
        let body = serde_json::to_string(body)?;
        if !body.starts_with('{') || body.len() > LIMIT {
            return Err(invalid().into());
        }
        let mut config = String::from(
            "header = \"Content-Type: application/json\"\nheader = \"Accept: text/event-stream\"\nheader = \"Expect:\"\n",
        );
        config.push_str(&self.wire.auth_headers(self.key.as_deref())?);
        config.push_str(&format!(
            "data-binary = {}\n",
            serde_json::to_string(&body)?
        ));
        Ok(config)
    }
}

// Only accept one authenticated, uncompressed, length-delimited request per connection.
fn read_request(socket: &mut impl Read, token: &str) -> Result<Vec<u8>> {
    let start_time = Instant::now();
    let mut bytes = Vec::new();
    let (offset, len) = loop {
        let mut buf = [0; 8192];
        if bytes.len() >= 32768 || start_time.elapsed() > Duration::from_secs(2) {
            return Err("header".into());
        }
        let n = socket.read(&mut buf)?;
        if n == 0 {
            return Err("eof".into());
        }
        bytes.extend_from_slice(&buf[..n]);
        let mut headers = [httparse::EMPTY_HEADER; 96];
        let mut req = httparse::Request::new(&mut headers);
        if let httparse::Status::Complete(offset) = req.parse(&bytes)? {
            if req.method != Some("POST") || req.path != Some("/v1/responses") {
                return Err("route".into());
            }
            let mut auth = None;
            let mut size = None;
            for h in req.headers.iter() {
                match h.name.to_ascii_lowercase().as_str() {
                    "authorization" if auth.is_none() => auth = Some(h.value),
                    "content-length" if size.is_none() => {
                        size = Some(std::str::from_utf8(h.value)?.parse::<usize>()?)
                    }
                    "authorization" | "content-length" | "transfer-encoding"
                    | "content-encoding" => return Err("headers".into()),
                    _ => (),
                }
            }
            if auth != Some(token.as_bytes()) {
                return Err("auth".into());
            }
            break (offset, size.filter(|&s| s <= LIMIT).ok_or("size")?);
        }
    };
    if bytes.len() > offset + len {
        return Err("length".into());
    }
    let mut used = bytes.len();
    bytes.resize(offset + len, 0);
    while used < bytes.len() {
        if start_time.elapsed() > Duration::from_secs(4) {
            return Err("request timeout".into());
        }
        let n = socket.read(&mut bytes[used..])?;
        if n == 0 {
            return Err("incomplete body".into());
        }
        used += n;
    }
    Ok(bytes.split_off(offset))
}
