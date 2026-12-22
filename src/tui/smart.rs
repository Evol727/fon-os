//! Read-only coaching for offline checks. Only fixed labels, numeric counts
//! and the user's own question can enter a request. No tool execution path.
use super::{
    Access, Attempt, Controls, Policy, Status,
    view::{BLUE, DIM, GOLD, INK, MINT, PANEL, at, changes, clip, tail},
};
use crate::{Result, Task, connector, execution::Outcome, settings, tr};
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Margin, Rect},
    style::Stylize,
    text::Line,
    widgets::{Block, BorderType, Paragraph, Wrap},
};
use std::{path::Path, time::SystemTime};

fn default_question() -> &'static str {
    tr(
        "Suggest the next safe step for this offline check.",
        "请用通俗的话建议下一步如何离线检查。",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Finding {
    Untested,
    Passed,
    Failed,
    TimedOut,
    MissingDependency,
    Blocked,
    Whitespace,
    MissingTool,
}

impl Finding {
    fn check(status: &Status) -> Self {
        match status {
            Status::Done(r) => Self::report(r),
            Status::Error(_) => Self::Blocked,
            _ => Self::Untested,
        }
    }

    pub(super) fn report(r: &super::Report) -> Self {
        if r.success {
            Self::Passed
        } else if matches!(r.outcome, Outcome::TimedOut(_)) {
            Self::TimedOut
        } else if [
            "no matching package named",
            "attempting to make an HTTP request, but --offline",
            "failed to download",
            "Cannot find module",
            "ModuleNotFoundError:",
            "ERR_MODULE_NOT_FOUND",
        ]
        .iter()
        .any(|hint| r.text.contains(hint))
        {
            Self::MissingDependency
        } else {
            Self::Failed
        }
    }

    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Untested => tr("Unchecked", "尚未检查"),
            Self::Passed => tr("Check passed", "检查通过"),
            Self::Failed => tr("Check failed", "检查失败"),
            Self::TimedOut => tr("Timed out", "运行超时"),
            Self::MissingDependency => tr("Possible missing dependency", "可能缺少离线依赖"),
            Self::Blocked => tr("Check unavailable", "未能完成检查"),
            Self::Whitespace => tr("Tests not run", "未运行测试"),
            Self::MissingTool => tr("Test tool unavailable", "未找到测试工具"),
        }
    }

    pub(super) fn tip(&self, guided: bool) -> &'static str {
        match self {
            Self::Untested if guided => tr(
                "Choose Offline checks with F7, then press Enter. No model is needed.",
                "按 F7 选「本地检查」，再按回车，无需调用模型。",
            ),
            Self::Passed if guided => tr(
                "Press V on Results to review changes before applying.",
                "写回前，在成果页按 V 核对改动。",
            ),
            Self::Failed if guided => tr(
                "Press L on Results to read the first error, then C to refine.",
                "在成果页按 L 查看第一处错误，再按 C 继续优化。",
            ),
            Self::TimedOut if guided => tr(
                "The check timed out. Your edits remain in the copy. Try a smaller test.",
                "检查超时，副本改动仍在。建议缩小测试范围。",
            ),
            Self::Blocked if guided => tr(
                "Press L for details. Check the sandbox with F1 on Home.",
                "按 L 查看原因。可回首页按 F1 检查沙箱环境。",
            ),
            Self::Whitespace => tr(
                "Only whitespace was checked. Try the changed feature before accepting it.",
                "只检查了空白字符。请实际试用改动的功能，再决定是否写回。",
            ),
            Self::MissingTool => tr(
                "See L for the missing program. Install it and restart Studio to run tests.",
                "按 L 查看缺少的工具。安装好并重开工作台后再测试。",
            ),
            Self::Untested => tr(
                "Use F8 to check Rust projects before applying edits.",
                "Rust 项目可以先按 F8 检查，确认结果后再写回。",
            ),
            Self::Passed => tr(
                "Review the diff with Tab. Check edge cases before applying.",
                "用 Tab 对照改动和结果，写回前再检查边界情况。",
            ),
            Self::Failed => tr(
                "Read the first failure with Tab. Fix it in the copy, then run F8.",
                "按 Tab 找第一处失败，在副本里修好后按 F8 复测。",
            ),
            Self::TimedOut => tr(
                "Edits were discarded. Try a smaller check before increasing the time limit.",
                "本次改动已放弃。先缩小检查范围，再考虑延长时限。",
            ),
            Self::MissingDependency => tr(
                "Checks stay offline. Verify vendored dependencies and lockfile.",
                "检查保持离线。请核对项目自带的依赖和锁文件。",
            ),
            Self::Blocked => tr(
                "Use Tab to inspect the error. Check sandbox setup with F1 on Home.",
                "按 Tab 查看错误。可回首页按 F1 检查沙箱环境。",
            ),
        }
    }
}

enum Phase {
    Draft,
    Review { input: String, ready: bool },
    Waiting(connector::Request),
    Reply(String),
}

pub(super) struct Panel {
    studio: bool,
    name: String,
    stamp: SystemTime,
    finding: Finding,
    lines: (usize, usize),
    question: String,
    phase: Phase,
    offset: u16,
    limit: u16,
}

fn audit(allowed: bool) -> Result<()> {
    let file = settings::state_dir()
        .ok_or(tr("No settings folder.", "找不到设置目录。"))?
        .join("last-request.tsv");
    let decision = if allowed { "allowed" } else { "declined" };
    let time = chrono::Utc::now().to_rfc3339();
    settings::write_file(
        &file,
        &format!("{time}\t{}\t{decision}\n", connector::ENDPOINT),
    )
}

impl Panel {
    pub fn new(row: &Attempt) -> Result<Self> {
        let mut panel = Self::for_copy(
            &row.name,
            &row.task,
            &row.patch,
            Finding::check(&row.status),
        )?;
        panel.studio = false;
        Ok(panel)
    }

    pub fn for_copy(name: &str, task: &Task, patch: &[u8], finding: Finding) -> Result<Self> {
        Ok(Self {
            studio: true,
            name: name.to_owned(),
            stamp: task.created()?,
            finding,
            lines: changes(patch),
            question: String::new(),
            phase: Phase::Draft,
            offset: 0,
            limit: 0,
        })
    }

    fn summary(&self) -> String {
        let (added, removed) = self.lines;
        format!(
            "{} · {} +{added} −{removed}",
            self.finding.label(),
            tr("Lines", "改动行数")
        )
    }

    fn input(&self) -> String {
        let question = match self.question.trim() {
            "" => default_question(),
            text => text,
        };
        format!("{}\n{question}", self.summary())
    }

    pub fn paste(&mut self, text: &str) {
        if matches!(self.phase, Phase::Draft) {
            // Keep the outgoing question a single visible line of text.
            let room = 160usize.saturating_sub(self.question.chars().count());
            self.question.extend(text.chars().filter(|c| {
                !c.is_control() && !matches!(c,'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{2069}'|'\u{feff}')
            }).take(room));
        }
    }

    pub fn waiting(&self) -> bool {
        matches!(self.phase, Phase::Waiting(_))
    }

    pub fn poll(&mut self) {
        if let Phase::Waiting(request) = &mut self.phase {
            self.phase = match request.poll() {
                Ok(None) => return,
                Ok(Some(reply)) => Phase::Reply(reply),
                Err(err) => Phase::Reply(err.to_string()),
            };
        }
    }

    fn allowed(&self, root: &Path, access: Access) -> bool {
        access.can_request_network
            && matches!(access.commands, Policy::Sandbox(_))
            && Task::open(root, &self.name)
                .and_then(|task| task.created())
                .ok()
                == Some(self.stamp)
    }

    pub fn key(&mut self, key: KeyCode, root: &Path, access: Access) -> Result<bool> {
        use KeyCode::*;
        match (&self.phase, key) {
            (Phase::Review { ready, .. }, Esc) => {
                if *ready {
                    audit(false)?;
                }
                self.phase = Phase::Draft;
            }
            (_, Esc) => return Ok(true),
            (Phase::Draft, Enter) if access.can_request_network => {
                self.phase = Phase::Review {
                    input: self.input(),
                    ready: false,
                };
            }
            (Phase::Draft, Backspace) => {
                self.question.pop();
            }
            (Phase::Draft, Char(c)) if access.can_request_network => self.paste(&c.to_string()),
            (Phase::Review { input, ready: true }, Char('y' | 'Y')) => {
                if !self.allowed(root, access) {
                    return Err(tr(
                        "Copy or access changed. Open F10 again.",
                        "副本或权限已变化，请重新按 F10。",
                    )
                    .into());
                }
                audit(true)?;
                self.phase = Phase::Waiting(connector::Request::start(input)?);
            }
            (Phase::Reply(_), Up | PageUp) => {
                self.offset = self.offset.saturating_sub(if key == Up { 1 } else { 6 })
            }
            (Phase::Reply(_), Down | PageDown) => {
                self.offset = self
                    .offset
                    .saturating_add(if key == Down { 1 } else { 6 })
                    .min(self.limit)
            }
            _ => (),
        }
        Ok(false)
    }

    pub fn draw(&mut self, f: &mut Frame, controls: &mut Controls, access: Access) {
        use KeyCode::*;
        let area = f.area();
        let w = area.width.min(86);
        let h = area.height.min(25);
        let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
        let title = format!(
            " {} · {} ",
            tr("F10 Smart Sandbox", "F10 智能沙箱"),
            clip(&self.name, 25)
        );
        f.render_widget(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .title(title)
                .fg(MINT)
                .bg(PANEL),
            rect,
        );
        let inner = rect.inner(Margin::new(2, 1));
        let [heading, content, note, keys] =
            Layout::vertical([Length(2), Min(1), Length(2), Length(1)]).areas(inner);
        let summary = self.summary();
        let title;
        let hint;
        let mut scroll = false;
        let mut buttons = vec![(Esc, tr("Esc Back", "Esc 返回"))];
        let mut lines = vec![];
        match &mut self.phase {
            Phase::Draft => {
                title = tr(
                    "Local diagnosis · Nothing sent",
                    "本地诊断 · 尚未发送任何数据",
                );
                lines.push(Line::from(summary).fg(BLUE).bold());
                lines.push(Line::from(self.finding.tip(self.studio)));
                if access.can_request_network {
                    lines.push(Line::default());
                    lines.push(
                        Line::from(tr(
                            "Optional question · 160 characters",
                            "可选提问 · 最多 160 字",
                        ))
                        .fg(MINT),
                    );
                    let value = if self.question.is_empty() {
                        default_question().into()
                    } else {
                        tail(&self.question, content.width as usize - 2)
                    };
                    lines.push(Line::from(format!("› {value}")).fg(BLUE));
                    hint = tr(
                        "Only the summary and question. Leave out secrets.",
                        "仅附检查结论和行数。提问请勿填写密钥等敏感信息。",
                    );
                    buttons.push((Enter, tr("Enter Preview", "回车 预览")));
                } else {
                    hint = tr(
                        "Offline lock on. Local diagnosis only.",
                        "已锁定离线，仅提供本地诊断。",
                    );
                }
            }
            Phase::Review { input, .. } => {
                title = tr(
                    "Review the entire input · API fees may apply",
                    "核对发送全文 · API 可能收费",
                );
                lines.push(
                    Line::from(format!("OpenAI · api.openai.com · {}", connector::MODEL)).fg(BLUE),
                );
                lines.push(Line::from(format!(
                    "{} {} s",
                    tr("One request · Timeout", "仅一次请求 · 超时"),
                    connector::TIMEOUT_SECS
                )));
                lines.push(Line::default());
                lines.extend(input.lines().map(|s| Line::from(s.to_owned()).fg(MINT)));
                hint = tr(
                    "Text reply only. Once sent, it cannot be recalled.",
                    "只接收文字建议。已发送的内容无法撤回。",
                );
            }
            Phase::Waiting(_) => {
                title = tr("Waiting for OpenAI", "正在等待 OpenAI 返回建议");
                lines.push(Line::from(tr(
                    "Checks remain offline.",
                    "项目检查仍然离线。",
                )));
                hint = tr(
                    "Cancel stops waiting. It cannot recall sent data.",
                    "取消可停止等待，已发出的内容无法撤回。",
                );
                buttons[0] = (Esc, tr("Esc Cancel", "Esc 取消"));
            }
            Phase::Reply(reply) => {
                title = tr("Request result · Read only", "请求结果 · 只读");
                lines.extend(reply.lines().map(Line::from));
                scroll = true;
                hint = tr(
                    "↑ ↓ Scroll · No commands run or files changed.",
                    "↑ ↓ 滚动 · 不执行回复中的命令，不修改文件。",
                );
            }
        }
        at(f, heading, 0, Line::from(title).fg(MINT).bold());
        let language = super::view::language_hint();
        let width = language.width() as u16;
        at(f, heading, 1, language);
        controls.add(
            Rect::new(heading.right() - width, heading.y + 1, width, 1),
            super::Target::Key(F(2)),
        );
        let mut text = Paragraph::new(lines).fg(INK).wrap(Wrap { trim: false });
        self.limit = text
            .line_count(content.width)
            .saturating_sub(content.height as usize)
            .min(u16::MAX as usize) as u16;
        if scroll {
            self.offset = self.offset.min(self.limit);
            text = text.scroll((self.offset, 0));
        }
        f.render_widget(text, content);
        let mut message = hint;
        if let Phase::Review { input, ready } = &mut self.phase {
            *ready = false;
            if crate::protection::sensitive_text(input) {
                message = tr(
                    "Possible credential. Esc to edit before sending.",
                    "疑似包含凭据，已阻止发送。按 Esc 返回修改。",
                );
            } else if self.limit > 0 {
                message = tr(
                    "Enlarge the window to review all text.",
                    "请放大窗口，显示完整内容后才能发送。",
                );
            } else if !access.can_request_network || !connector::available() {
                message = tr(
                    "Preview only. Set FON_OPENAI_API_KEY and install system curl.",
                    "仅预览。需要 FON_OPENAI_API_KEY 和系统 curl。",
                );
            } else {
                *ready = true;
                let [back, send] = Layout::horizontal([Percentage(55), Percentage(45)]).areas(keys);
                controls.buttons(f, back, &buttons);
                controls.buttons(f, send, &[(Char('y'), tr("Y Send once", "Y 仅发送一次"))]);
            }
        }
        f.render_widget(
            Paragraph::new(message)
                .fg(if scroll { DIM } else { GOLD })
                .wrap(Wrap { trim: false }),
            note,
        );
        if !matches!(self.phase, Phase::Review { ready: true, .. }) {
            controls.buttons(f, keys, &buttons);
        }
    }
}
