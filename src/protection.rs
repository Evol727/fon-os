//! Sandbox paths are protected independently of the project's ignore rules.
//! The same policy applies to every component on export and on return.
use crate::{Result, tr};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub fn sensitive(name: &str) -> bool {
    let lower = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    let name = lower.as_str();
    matches!(
        name,
        ".ssh"
            | ".codex"
            | ".claude"
            | ".gemini"
            | ".gnupg"
            | ".aws"
            | ".azure"
            | ".kube"
            | ".docker"
            | ".netrc"
            | "_netrc"
            | ".npmrc"
            | ".pypirc"
            | ".git-credentials"
            | ".envrc"
            | ".vault-token"
            | ".terraform"
            | "kubeconfig"
            | "id_rsa"
            | "id_dsa"
            | "id_ecdsa"
            | "id_ed25519"
            | "id_ed25519_sk"
            | "id_ecdsa_sk"
            | "application_default_credentials.json"
            | "auth.json"
            | "model-profiles.json"
            | "hosts.yml"
    ) || [
        ".env",
        ".secrets",
        "credentials",
        "secrets",
        "service-account",
        "service_account",
    ]
    .iter()
    .any(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-', '_']))
    }) || [
        ".env",
        ".key",
        ".pem",
        ".p12",
        ".pfx",
        ".ppk",
        ".jks",
        ".keystore",
        ".kdbx",
    ]
    .iter()
    .any(|ext| name.ends_with(ext))
}

// Match values, not discussions of credentials. This is a local typo guard,
// not a general secret scanner or a guarantee about what a CLI may read.
pub(crate) fn credential_literal(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }
    let mut bearer = false;
    for word in lower
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .filter(|w| !w.is_empty())
    {
        if word.len() >= 16
            && (bearer
                || ["sk-", "ghp_", "github_pat_", "xoxb-", "akia", "eyjh"]
                    .iter()
                    .any(|prefix| word.starts_with(prefix)))
        {
            return true;
        }
        bearer = word == "bearer";
    }
    false
}

pub(crate) fn sensitive_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let compact = lower.replace([' ', '\'', '"', '-', '_'], "");
    [
        "password",
        "passwd",
        "apikey",
        "accesstoken",
        "secret",
        "privatekey",
        "authorization:",
        "bearer",
        "token=",
        "token:",
        "密码",
        "密钥",
    ]
    .iter()
    .any(|p| compact.contains(p))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
            .any(|word| {
                ["sk-", "ghp_", "github_pat_", "xoxb-", "akia", "eyjh"]
                    .iter()
                    .any(|p| word.starts_with(p))
            })
}

pub fn sensitive_path(git_path: &[u8]) -> bool {
    git_path
        .split(|&b| b == b'/')
        .any(|name| sensitive(&String::from_utf8_lossy(name)))
}

// Record exact file names and bytes, before any host Git command sees
// the returned checkout. Detect creation, deletion, rename and edits.
#[derive(Default, PartialEq, Eq)]
pub struct Rules {
    files: BTreeMap<PathBuf, Vec<u8>>,
    bytes: u64,
}

impl Rules {
    pub fn record(&mut self, path: &Path) -> Result<()> {
        const LIMIT: u64 = 8 * 1024 * 1024;
        let mut data = Vec::new();
        fs::File::open(path)?
            .take(LIMIT - self.bytes + 1)
            .read_to_end(&mut data)?;
        self.bytes += data.len() as u64;
        if self.bytes > LIMIT {
            return Err(tr(
                "Git rule files exceed 8 MiB.",
                "Git 规则文件合计超过 8 MiB。",
            )
            .into());
        }
        self.files.insert(path.to_owned(), data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_values_without_blocking_a_question_about_credentials() {
        assert!(!credential_literal(
            "帮我给 API key 设置页写测试，密码框显示星号。"
        ));
        assert!(!credential_literal("Explain the sk- prefix."));
        for sample in [
            "key=sk-exampleABCDEFGHIJKLMN",
            "Authorization: Bearer abcdefghijklmnop",
            "我的 ghp_abcdefghijklmnop",
            "-----BEGIN RSA PRIVATE KEY-----",
        ] {
            assert!(credential_literal(sample));
        }
    }

    #[test]
    fn protects_components_case_insensitively() {
        for path in [
            ".env",
            "src/.ENV.local",
            "test/.env.production",
            "a/b/.ssh/config",
            "ID_ED25519",
            "sub/.aWs/config",
            "a/credentials.json",
            "prod.PEM",
            "demo.key",
            "file.pfx",
            "app/.npmrc",
            ".netrc",
            "etc/secrets/token",
            ".envrc",
            "staging.env",
        ] {
            assert!(sensitive_path(path.as_bytes()), "{path}");
        }
        for path in [
            "README.md",
            "src/env.rs",
            "keypad.txt",
            "dotenv",
            ".environment",
            "config.json",
        ] {
            assert!(!sensitive_path(path.as_bytes()), "{path}");
        }
    }
}
