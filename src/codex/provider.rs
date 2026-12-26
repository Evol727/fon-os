//! mOne's own Codex provider settings. Never import account files or write
//! to CODEX_HOME. There is no credential on disk in portable Unix builds.
mod catalog;
pub(crate) use catalog::Lookup;

use crate::{Result, protection::credential_literal, settings, tr};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Wire {
    #[default]
    Responses,
    Chat,
    Messages,
}

impl Wire {
    pub const ALL: [Self; 3] = [Self::Responses, Self::Chat, Self::Messages];

    pub fn path(self) -> &'static str {
        match self {
            Self::Responses => "/responses",
            Self::Chat => "/chat/completions",
            Self::Messages => "/messages",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Responses => "Responses",
            Self::Chat => "Chat Completions",
            Self::Messages => "Anthropic Messages",
        }
    }

    pub(super) fn auth_headers(self, key: Option<&str>) -> Result<String> {
        let mut config = String::new();
        if self == Self::Messages {
            config.push_str("header = \"anthropic-version: 2023-06-01\"\n");
        }
        if let Some(key) = key {
            validate_key(key)?;
            let header = match self {
                Self::Messages => format!("x-api-key: {key}"),
                Self::Chat | Self::Responses => format!("Authorization: Bearer {key}"),
            };
            config.push_str(&format!("header = {}\n", serde_json::to_string(&header)?));
        }
        Ok(config)
    }

    // A complete URL takes precedence over the picker. Match the path only,
    // so a host such as https://messages is never interpreted as a suffix.
    pub fn split(url: &str) -> (&str, Option<Self>) {
        let url = url.trim().trim_end_matches('/');
        let wire = url
            .split_once("://")
            .and_then(|(_, rest)| Self::ALL.into_iter().find(|w| rest.ends_with(w.path())));
        let base = wire.and_then(|w| url.strip_suffix(w.path())).unwrap_or(url);
        (base.trim_end_matches('/'), wire)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    pub model: String,
    pub base: String,
    #[serde(default)]
    pub wire: Wire,
    anonymous: bool,
    #[serde(skip)]
    session: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sealed: Vec<u8>,
}

fn loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn address(base: &str) -> Result<(&str, bool)> {
    let invalid = tr(
        "Use HTTPS or a loopback HTTP URL, without credentials or query strings.",
        "请填写 HTTPS 或本机 HTTP 地址，去掉账号、参数和密钥。",
    );
    let (base, suffix) = Wire::split(base);
    if suffix.is_some() {
        return Err(tr("Keep one endpoint suffix only.", "请只保留一个接口后缀。").into());
    }
    let (scheme, rest) = base.split_once("://").ok_or(invalid)?;
    let (hostport, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = if let Some(tail) = hostport.strip_prefix("[::1]") {
        (
            "[::1]",
            tail.strip_prefix(':')
                .or(if tail.is_empty() { None } else { Some("") }),
        )
    } else {
        let (host, port) = hostport
            .split_once(':')
            .map_or((hostport, None), |(h, p)| (h, Some(p)));
        if host.len() > 253
            || host.split('.').any(|s| {
                s.is_empty()
                    || s.len() > 63
                    || s.starts_with('-')
                    || s.ends_with('-')
                    || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(invalid.into());
        }
        (host, port)
    };
    let local = loopback(host);
    if !(scheme == "https" || (scheme == "http" && local))
        || base.len() > 512
        || credential_literal(base)
        || port.is_some_and(|p| {
            !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().unwrap_or(0) == 0
        })
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-.~".contains(&b))
        || path.split('/').any(|s| matches!(s, "." | ".."))
    {
        return Err(invalid.into());
    }
    Ok((base, local))
}

fn model_id(model: &str) -> Result<()> {
    if model.is_empty()
        || model.len() > 160
        || credential_literal(model)
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:/_+-@".contains(&b))
    {
        return Err(tr(
            "Enter a model ID, without spaces or a key.",
            "请输入模型 ID，不要包含空格或密钥。",
        )
        .into());
    }
    Ok(())
}

fn validate_key(key: &str) -> Result<()> {
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(tr(
            "Enter the API key only, without Bearer or spaces.",
            "请单独填写 API Key，不含 Bearer 或空格。",
        )
        .into());
    }
    Ok(())
}

// A catalog lookup has no model yet. Apply the same destination checks and
// credential binding as a saved profile without creating a dummy model.
struct Connection<'a> {
    base: &'a str,
    wire: Wire,
    key: &'a str,
    reuse: Option<&'a Profile>,
}

impl<'a> Connection<'a> {
    fn parse(base: &'a str, key: &'a str, old: Option<&'a Profile>, wire: Wire) -> Result<Self> {
        let (base, detected) = Wire::split(base);
        let wire = detected.unwrap_or(wire);
        let (base, local) = address(base)?;
        let key = key.trim();
        let reuse = old.filter(|p| key.is_empty() && p.base == base && p.ready());
        if key.is_empty() {
            if reuse.is_none() && (!local || old.is_some_and(|p| !p.anonymous)) {
                return Err(tr(
                    "Re-enter the key for this endpoint.",
                    "请为该地址输入 API Key。更换地址需重新输入。",
                )
                .into());
            }
        } else {
            validate_key(key)?;
        }
        Ok(Self {
            base,
            wire,
            key,
            reuse,
        })
    }
}

impl Profile {
    #[cfg(test)]
    pub fn new(model: &str, base: &str, key: &str, old: Option<&Self>) -> Result<Self> {
        Self::new_with_wire(
            model,
            base,
            key,
            old,
            old.map_or(Wire::default(), |p| p.wire),
        )
    }

    pub fn new_with_wire(
        model: &str,
        base: &str,
        key: &str,
        old: Option<&Self>,
        wire: Wire,
    ) -> Result<Self> {
        let model = model.trim();
        model_id(model)?;
        let Connection {
            base,
            wire,
            key,
            reuse,
        } = Connection::parse(base, key, old, wire)?;
        if let Some(old) = reuse {
            return Ok(Self {
                model: model.into(),
                wire,
                ..old.clone()
            });
        }
        Ok(Self {
            model: model.into(),
            base: base.into(),
            wire,
            anonymous: key.is_empty(),
            session: (!key.is_empty()).then(|| key.to_owned()),
            sealed: Vec::new(),
        })
    }

    #[cfg(windows)]
    pub fn remember(&mut self, enable: bool) -> Result<()> {
        if enable {
            if let Some(key) = &self.session {
                self.sealed =
                    mone_appcontainer::credentials::seal(key.as_bytes(), self.base.as_bytes())
                        .map_err(|_| {
                            tr(
                                "Windows protection failed. F4 uses a session key.",
                                "Windows 无法保护密钥。可按 F4 仅本次使用。",
                            )
                        })?;
                self.session = None;
            }
        } else if !self.sealed.is_empty() {
            self.session = self.credential()?;
            self.sealed.clear();
        }
        Ok(())
    }

    pub fn session_only(&self) -> bool {
        !self.anonymous && self.sealed.is_empty()
    }

    pub fn endpoint(&self) -> String {
        format!("{}{}", self.base, self.wire.path())
    }

    pub fn ready(&self) -> bool {
        self.anonymous || self.has_key()
    }

    pub fn has_key(&self) -> bool {
        self.session.is_some() || (cfg!(windows) && !self.sealed.is_empty())
    }

    fn check(&self) -> Result<()> {
        model_id(&self.model)?;
        let (base, local) = address(&self.base)?;
        if base != self.base
            || self.sealed.len() > 16384
            || (self.anonymous && (!local || self.has_key() || !self.sealed.is_empty()))
        {
            return Err(tr("Invalid model profile.", "模型配置无效。").into());
        }
        Ok(())
    }

    pub(super) fn credential(&self) -> Result<Option<String>> {
        self.check()?;
        if self.anonymous {
            return Ok(None);
        }
        if let Some(key) = &self.session {
            return Ok(Some(key.clone()));
        }
        if !self.ready() {
            return Err(tr("Enter a key in F8.", "请按 F8 填写密钥。").into());
        }
        #[cfg(windows)]
        {
            let data = mone_appcontainer::credentials::open(&self.sealed, self.base.as_bytes())
                .map_err(|_| {
                    tr(
                        "Cannot unlock this key. Edit it in F8.",
                        "密钥无法解锁，请按 F8 重新填写。",
                    )
                })?;
            let key = String::from_utf8(data).map_err(|_| "Invalid API key")?;
            validate_key(&key)?;
            Ok(Some(key))
        }
        #[cfg(not(windows))]
        Err("No session key".into())
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    pub profiles: Vec<Profile>,
    pub selected: Option<usize>,
}

impl Book {
    pub fn active(&self) -> Option<&Profile> {
        self.profiles.get(self.selected?)
    }

    pub fn read(dir: &Path) -> Result<Self> {
        let file = dir.join("model-profiles.json");
        let meta = match file.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
            return Err("Invalid model settings file".into());
        }
        let book: Self = serde_json::from_slice(&fs::read(file)?)?;
        if book.profiles.len() > 64 || (book.selected.is_some() && book.active().is_none()) {
            return Err("Invalid model selection".into());
        }
        for p in &book.profiles {
            p.check()?;
        }
        Ok(book)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        if self.profiles.len() > 64 || json.len() > 4 * 1024 * 1024 {
            return Err(tr("Model list full.", "模型列表已满，请先删除不用的配置。").into());
        }
        settings::write_file(&dir.join("model-profiles.json"), &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_endpoint_selects_protocol_without_changing_the_credential_scope() {
        let base = "https://example.org/compatible/v1";
        let old = Profile::new("coder", base, "dummy-session-key", None).unwrap();
        for wire in Wire::ALL {
            let url = format!("{}{}/", base, wire.path());
            let p = Profile::new_with_wire("second", &url, "", Some(&old), Wire::Chat).unwrap();
            assert_eq!(p.base, base);
            assert_eq!(p.wire, wire);
            assert_eq!(p.endpoint(), url.trim_end_matches('/'));
            assert_eq!(
                p.credential().unwrap().as_deref(),
                Some("dummy-session-key")
            );
            let different = url.replace("/compatible/", "/other/");
            assert!(Profile::new_with_wire("second", &different, "", Some(&old), wire).is_err());
            assert!(
                Profile::new_with_wire("second", &format!("{url}?key=x"), "test", None, wire)
                    .is_err()
            );
        }
        assert_eq!(Wire::split("https://messages"), ("https://messages", None));
    }

    #[test]
    fn old_book_defaults_to_responses_and_new_profiles_remember_the_protocol() {
        let root = crate::demo::create_temp_project("model-protocol-state").unwrap();
        let path = root.join("model-profiles.json");
        fs::write(&path,r#"{"profiles":[{"model":"first","base":"http://localhost/v1","anonymous":true}],"selected":0}"#).unwrap();
        let mut book = Book::read(&root).unwrap();
        assert_eq!(book.active().unwrap().wire, Wire::Responses);
        book.profiles.push(
            Profile::new_with_wire(
                "second",
                "https://example.org/v1",
                "dummy-key",
                None,
                Wire::Chat,
            )
            .unwrap(),
        );
        book.profiles.push(
            Profile::new_with_wire(
                "third",
                "http://127.0.0.1:5000/v1/",
                "",
                None,
                Wire::Messages,
            )
            .unwrap(),
        );
        book.selected = Some(1);
        book.save(&root).unwrap();
        let json = fs::read_to_string(&path).unwrap();
        assert!(!json.contains("dummy-key"));
        let saved = Book::read(&root).unwrap();
        assert_eq!(saved.active().unwrap().wire, Wire::Chat);
        assert!(!saved.active().unwrap().ready());
        assert_eq!(
            saved.profiles.iter().map(|p| p.wire).collect::<Vec<_>>(),
            Wire::ALL
        );
        fs::write(path, json.replace("\"chat\"", "\"unknown\"")).unwrap();
        assert!(Book::read(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validates_destinations_and_prevents_retargeting_an_existing_key() {
        let id = "vendor/coder:latest";
        for url in [
            "http://example.org/v1",
            "http://localhost.example.org/v1",
            "https://user:pass@api.example.org",
            "http://127.0.0.1:89999/v1",
            "https://host/path?key=123",
            "https://host/#foo",
            "https://host/../other",
            "https://host/v1/messages/chat/completions",
            "https://host/v1/chat/completions/responses",
            "https://host/\"",
            "http://[::1]bad",
            "https://api.org/v1\nx=1",
        ] {
            assert!(Profile::new(id, url, "test-only", None).is_err(), "{url}");
        }
        for host in ["localhost:8080", "[::1]:4000", "127.0.0.1"] {
            assert!(
                Profile::new(id, &format!("http://{host}/v1"), "", None)
                    .unwrap()
                    .credential()
                    .unwrap()
                    .is_none()
            );
        }
        let api = "https://api.example.org/v1";
        assert!(Profile::new(id, api, "", None).is_err());
        assert!(Profile::new(id, api, "123\r\nabc", None).is_err());
        assert!(Profile::new("x\" y", api, "test", None).is_err());
        let old = Profile::new(id, &format!("{api}/responses/"), "test-token", None).unwrap();
        assert_eq!(old.base, api);
        let new = Profile::new("new-model", api, "", Some(&old)).unwrap();
        assert_eq!(new.credential().unwrap().as_deref(), Some("test-token"));
        for url in [
            "https://new.example.org/v1",
            "http://localhost/v1",
            "https://api.example.org/other",
        ] {
            assert!(Profile::new(id, url, "", Some(&old)).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows user profile with DPAPI"]
    fn windows_dpapi_protects_key_and_binds_it_to_endpoint() {
        let mut profile =
            Profile::new("x", "https://example.org/v1", "dummy-key-for-test", None).unwrap();
        profile.remember(true).unwrap();
        let json = serde_json::to_string(&profile).unwrap();
        assert!(!json.contains("dummy-key-for-test") && profile.session.is_none());
        let mut saved: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(
            saved.credential().unwrap().as_deref(),
            Some("dummy-key-for-test")
        );
        let switched =
            Profile::new_with_wire("second", &saved.base, "", Some(&saved), Wire::Messages)
                .unwrap();
        assert_eq!(switched.endpoint(), "https://example.org/v1/messages");
        assert_eq!(switched.credential().unwrap(), saved.credential().unwrap());
        assert!(switched.session.is_none());
        saved.base = "https://other.example.org".into();
        assert!(saved.credential().is_err());
        profile.remember(false).unwrap();
        assert!(profile.session_only() && profile.ready());
        assert!(
            !serde_json::to_string(&profile)
                .unwrap()
                .contains("dummy-key-for-test")
        );
    }

    #[test]
    fn key_is_never_serialized_in_plaintext() {
        let root = crate::demo::create_temp_project("models-state").unwrap();
        let token = "dummy-key-from-test-only";
        let profile = Profile::new("coder", "https://example.org/v1", token, None).unwrap();
        let book = Book {
            profiles: vec![profile],
            selected: Some(0),
        };
        book.save(&root).unwrap();
        let file = root.join("model-profiles.json");
        let data = fs::read_to_string(&file).unwrap();
        assert!(!data.contains(token));
        assert!(!data.contains(&serde_json::to_string(token.as_bytes()).unwrap()));
        let saved = Book::read(&root).unwrap();
        let p = saved.active().unwrap();
        assert_eq!(p.model, "coder");
        assert!(!p.ready() && p.credential().is_err() && !data.contains("\"sealed\""));
        fs::write(file, data.replace("https://example.org", "http://bad")).unwrap();
        assert!(Book::read(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
