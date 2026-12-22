//! Startup checks must never launch an assistant or a project command.
use super::view::{BLUE, DIM, GOLD, MINT, at, safe, tail};
use crate::{agent, tr};
use ratatui::{Frame, layout::Rect, style::Stylize, text::Line};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Health {
    pub git: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub sandbox: bool,
}

#[cfg(windows)]
fn sandbox_prerequisites() -> bool {
    // A successful probe drops its temporary AppContainer profile immediately.
    fon_appcontainer::Container::new().is_ok()
}

#[cfg(not(windows))]
fn sandbox_prerequisites() -> bool {
    cfg!(target_os = "linux")
        && agent::resolve("bwrap").is_some()
        && std::path::Path::new("/proc/self/ns/user").exists()
        && [
            "/proc/sys/user/max_user_namespaces",
            "/proc/sys/kernel/unprivileged_userns_clone",
        ]
        .iter()
        .all(|file| !std::fs::read_to_string(file).is_ok_and(|s| s.trim() == "0"))
}

impl Health {
    pub fn detect() -> Self {
        Self {
            git: agent::resolve(if cfg!(windows) { "git.exe" } else { "git" }),
            codex: agent::isolated_codex(),
            sandbox: sandbox_prerequisites(),
        }
    }

    pub fn summary(&self) -> Line<'static> {
        let status = |label: &str, ok| {
            if ok {
                format!("  {label} ✓").fg(MINT)
            } else {
                format!("  {label} {}", tr("missing", "缺失")).fg(GOLD)
            }
        };
        Line::from(vec![
            tr("F1 Setup", "F1 环境检查").fg(BLUE).bold(),
            if self.git.is_some() {
                status("Git", true)
            } else {
                tr("  Git optional", "  Git 可选").fg(DIM)
            },
            status("Codex", self.codex.is_some()),
            if self.sandbox {
                tr("  Sandbox ✓", "  沙箱 ✓").fg(MINT)
            } else {
                tr("  Sandbox ?", "  沙箱待检查").fg(GOLD)
            },
        ])
    }

    pub fn draw(&self, f: &mut Frame, area: Rect) {
        let width = area.width as usize;
        let program = |name: &str, path: &Option<PathBuf>| match path {
            Some(p) => Line::from(format!(
                "{name}   {}",
                tail(&safe(&p.to_string_lossy()), width - name.len() - 3)
            ))
            .fg(MINT),
            None => Line::from(format!("{name}   {}", tr("Not found", "未找到"))).fg(GOLD),
        };
        at(f, area, 3, program("Git", &self.git));
        at(
            f,
            area,
            4,
            Line::from(if self.git.is_some() {
                tr(
                    "Git ready. Studio also opens plain folders.",
                    "Git 已就绪。工作台也能打开普通文件夹。",
                )
            } else {
                tr(
                    "Git optional. No Git on PATH. Folder snapshots ready.",
                    "PATH 中未找到 Git，已启用文件快照。Git 可选。",
                )
            })
            .fg(DIM),
        );
        at(f, area, 6, program("Codex", &self.codex));
        at(
            f,
            area,
            7,
            Line::from(if self.codex.is_some() {
                tr(
                    "Isolated mode uses FON_OPENAI_API_KEY, billed separately.",
                    "隔离模式需要 FON_OPENAI_API_KEY，API 单独计费。",
                )
            } else {
                tr(
                    "Windows needs WSL Ubuntu and the Linux kit. Linux needs Codex and bwrap.",
                    "Windows 需 WSL Ubuntu 和随附 Linux 工具，Linux 需 Codex 和 bwrap。",
                )
            })
            .fg(DIM),
        );
        let label = if cfg!(windows) {
            "Windows AppContainer"
        } else {
            "Linux bubblewrap"
        };
        at(
            f,
            area,
            9,
            if self.sandbox {
                Line::from(format!(
                    "{label}   {}",
                    tr("Prerequisites found", "基础条件已满足")
                ))
                .fg(MINT)
            } else {
                Line::from(format!("{label}   {}", tr("Check setup", "请检查环境"))).fg(GOLD)
            },
        );
        let hint = if self.sandbox {
            tr(
                "Each run checks isolation again. Failure stops it.",
                "每次执行仍会验证隔离，沙箱启动失败就停止。",
            )
        } else if cfg!(windows) {
            tr(
                "Check AppContainer profile rights for this account.",
                "请检查当前账户是否允许创建 AppContainer 配置。",
            )
        } else {
            tr(
                "Install bubblewrap and check user namespace policy.",
                "请安装 bubblewrap，检查用户命名空间是否可用。",
            )
        };
        at(f, area, 10, Line::from(hint).fg(DIM));
        at(
            f,
            area,
            11,
            Line::from(tr(
                "Save and load work offline without Git.",
                "存档和读档可以离线使用，无需 Git 和 AI 账号。",
            ))
            .fg(DIM),
        );
    }
}
