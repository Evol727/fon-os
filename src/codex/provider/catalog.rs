//! Discover model IDs only on an explicit request from the profile editor.
//! The process belongs to the dialog. Dropping it cancels the current GET.
use super::{Connection, Profile, Wire, model_id};
use crate::{Result, connector::Request, tr};
use serde_json::Value;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const LIMIT: usize = 4 * 1024 * 1024;
const SECONDS: u64 = 15;
const MAX_PAGES: usize = 16;
const MAX_MODELS: usize = 10_000;

pub(crate) struct Lookup {
    endpoint: String,
    wire: Wire,
    key: Option<String>,
    request: Request,
    started: Instant,
    remaining: usize,
    cursors: HashSet<String>,
    ids: Vec<String>,
}

fn invalid() -> &'static str {
    tr(
        "No usable list. Enter a model ID manually.",
        "未获取到有效的模型列表，可手动填写模型 ID。",
    )
}

fn page(bytes: &[u8], key: Option<&str>) -> Result<(Vec<String>, Option<String>)> {
    let (body, status) = bytes.split_at(bytes.len().saturating_sub(3));
    match status {
        [b'2', b'0'..=b'9', b'0'..=b'9'] if body.len() <= LIMIT => (),
        b"401" | b"403" => {
            return Err(tr(
                "Check API key, format and list permissions.",
                "无法认证，请核对密钥、协议和列表权限。",
            )
            .into());
        }
        b"429" => return Err(tr("Rate limited. Try later.", "服务限流，请稍后再试。").into()),
        [b'3', _, _] => {
            return Err(tr(
                "Redirect blocked. Check the base URL.",
                "已阻止跳转，请检查 Base URL。",
            )
            .into());
        }
        _ => {
            return Err(tr(
                "Check URL or enter a model ID manually.",
                "服务未提供列表，请核对地址或手动填入模型 ID。",
            )
            .into());
        }
    }
    // Never surface response bodies, provider diagnostics or display names.
    let json: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    if !json["error"].is_null() {
        return Err(invalid().into());
    }
    let items = json["data"]
        .as_array()
        .or_else(|| json["models"].as_array())
        .or_else(|| json.as_array())
        .ok_or_else(invalid)?;
    if items.len() > MAX_MODELS {
        return Err(invalid().into());
    }
    let safe = |id: &str| {
        model_id(id).is_ok() && !key.is_some_and(|k| id == k || (k.len() >= 6 && id.contains(k)))
    };
    let ids = items
        .iter()
        .filter_map(|item| {
            let id = item["id"]
                .as_str()
                .or_else(|| item["model"].as_str())
                .or_else(|| item.as_str())?;
            safe(id).then(|| id.to_owned())
        })
        .collect();
    let cursor = match &json["has_more"] {
        Value::Bool(true) => {
            let last = json["last_id"]
                .as_str()
                .filter(|id| safe(id))
                .ok_or_else(invalid)?;
            Some(last.to_owned())
        }
        Value::Null | Value::Bool(false) => None,
        _ => return Err(invalid().into()),
    };
    Ok((ids, cursor))
}

fn get(url: &str, wire: Wire, key: Option<&str>) -> Result<Request> {
    let mut config = String::from("header = \"Accept: application/json\"\n");
    config.push_str(&wire.auth_headers(key)?);
    Request::provider(url, config, LIMIT, SECONDS)
}

impl Lookup {
    pub fn start(base: &str, key: &str, old: Option<&Profile>, wire: Wire) -> Result<Self> {
        let Connection {
            base,
            wire,
            key,
            reuse,
        } = Connection::parse(base, key, old, wire)?;
        let key = match reuse {
            Some(saved) => saved.credential()?,
            None => (!key.is_empty()).then(|| key.to_owned()),
        };
        let endpoint = format!("{base}/models");
        let request = get(&endpoint, wire, key.as_deref())?;
        Ok(Self {
            endpoint,
            wire,
            key,
            request,
            started: Instant::now(),
            remaining: LIMIT,
            cursors: HashSet::new(),
            ids: Vec::new(),
        })
    }

    pub fn poll(&mut self) -> Result<Option<Vec<String>>> {
        if self.started.elapsed() >= Duration::from_secs(SECONDS) {
            return Err(tr(
                "Model lookup timed out.",
                "检测模型超时，可手动填写模型 ID。",
            )
            .into());
        }
        let Some(bytes) = self.request.read_pipes().map_err(|_| {
            tr(
                "Lookup failed. Check network or enter an ID.",
                "检测失败，请检查网络和地址，或手动填写模型 ID。",
            )
        })?
        else {
            return Ok(None);
        };
        self.remaining = self
            .remaining
            .checked_sub(bytes.len().saturating_sub(3))
            .ok_or_else(invalid)?;
        let (ids, cursor) = page(&bytes, self.key.as_deref())?;
        if self.ids.len() + ids.len() > MAX_MODELS {
            return Err(invalid().into());
        }
        self.ids.extend(ids);
        if let Some(last) = cursor {
            if self.cursors.len() + 1 >= MAX_PAGES || !self.cursors.insert(last.clone()) {
                return Err(invalid().into());
            }
            // Only use a validated ID as a query value, never a server-provided URL.
            let param = if self.wire == Wire::Messages {
                "after_id"
            } else {
                "after"
            };
            let value: String = last
                .bytes()
                .map(|b| match b {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect();
            let url = format!("{}?{param}={value}", self.endpoint);
            self.request = get(&url, self.wire, self.key.as_deref())?;
            return Ok(None);
        }
        if self.ids.is_empty() {
            return Err(invalid().into());
        }
        let mut seen = HashSet::new();
        self.ids.retain(|id| seen.insert(id.clone()));
        Ok(Some(std::mem::take(&mut self.ids)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_usable_ids_and_never_displays_error_bodies_or_echoes() {
        let (ids, next) = page(br#"{"data":[{"id":"vendor/Model:V2","display_name":"ignore"},{"id":"secret-token"},{"id":"bad\nvalue"},{"id":"echo-secret-token"},{"id":"sk-fake0123456789abcdef"},"Model-2",{}],"has_more":true,"last_id":"Model-2"}200"#, Some("secret-token")).unwrap();
        assert_eq!(ids, ["vendor/Model:V2", "Model-2"]);
        assert_eq!(next.as_deref(), Some("Model-2"));
        assert_eq!(
            page(br#"{"models":[{"model":"team/x"}]}200"#, None)
                .unwrap()
                .0,
            ["team/x"]
        );
        for body in [
            "secret-token401",
            "secret-token403",
            "secret-token307",
            "secret-token429",
            "secret-token404",
            "secret-token200",
            "",
            r#"{"error":"secret-token","data":["x"]}200"#,
            r#"{"data":["x"],"has_more":true,"last_id":"x?key=secret-token"}200"#,
            r#"{"data":["x"],"has_more":true}200"#,
        ] {
            let error = page(body.as_bytes(), None).unwrap_err().to_string();
            assert!(!error.contains("secret-token"));
        }
    }

    #[test]
    fn lookup_rejects_retargeting_and_malformed_inputs_before_starting_curl() {
        let p = Profile::new("a", "https://api.example.org/team/v1", "old-key", None).unwrap();
        for base in [
            "https://api.example.org/team2/v1",
            "http://127.0.0.1:8111/v1",
            "https://other.example.org/team/v1/messages",
            "https://api.example.org/team/v1?key=x",
        ] {
            assert!(Connection::parse(base, "", Some(&p), Wire::Chat).is_err());
        }
        assert!(Connection::parse(&p.base, "abc\r\n123", None, Wire::Chat).is_err());
    }
}
