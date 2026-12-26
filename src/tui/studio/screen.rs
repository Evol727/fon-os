use super::smart::Finding;
use super::{Agent, Desk, Page, Target, input, tr};
use crate::codex::provider::Wire;
use crate::tui::view::{
    ACTIVE, BG, BLUE, DIM, GOLD, INK, MINT, PANEL, SURFACE, at, changes, clip, diff_lines, fill,
    safe, studio_header, tail,
};
use crossterm::event::KeyCode::{self, *};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::Stylize,
    text::Line,
    widgets::{Paragraph, Wrap},
};

fn row(area: Rect, y: u16) -> Rect {
    Rect::new(area.x, area.y + y, area.width, 1)
}

fn columns(area: Rect) -> (Option<Rect>, Rect, Option<Rect>) {
    let wide = area.height >= 14;
    let left = if wide && area.width >= 96 {
        (area.width / 5).clamp(23, 38)
    } else {
        0
    };
    let right = if wide && area.width >= 144 {
        (area.width / 4).min(54)
    } else {
        0
    };
    let main = Rect::new(left, area.y, area.width - left - right, area.height);
    (
        (left > 0).then(|| Rect::new(0, area.y, left, area.height)),
        main,
        (right > 0).then(|| Rect::new(area.right() - right, area.y, right, area.height)),
    )
}

fn paragraph(s: &str) -> Paragraph<'static> {
    Paragraph::new(s.lines().map(|s| Line::from(safe(s))).collect::<Vec<_>>())
        .wrap(Wrap { trim: false })
        .fg(INK)
}

fn heading(label: &'static str, width: u16) -> Line<'static> {
    let len = Line::from(label).width() + 2;
    Line::from(vec![
        label.fg(BLUE).bold(),
        "  ".into(),
        "─".repeat((width as usize).saturating_sub(len)).fg(SURFACE),
    ])
}

impl Desk {
    fn stats(&self) -> String {
        if self.blocked {
            return tr("Review unavailable", "无法核对改动").into();
        }
        let (plus, minus) = changes(&self.patch);
        let n = self
            .patch
            .split(|b| *b == b'\n')
            .filter(|l| l.starts_with(b"diff --git "))
            .count();
        format!("{n} {}    +{plus}  −{minus}", tr("files", "个文件"))
    }

    fn title(&self) -> &'static str {
        match self.page {
            Page::Write => tr("New task", "告诉助手你想做什么"),
            Page::Agents => tr("Choose an agent", "选择助手"),
            Page::Chats => tr("Conversation context", "选择对话上下文"),
            Page::Consent => tr(
                "Allow Codex online for this turn?",
                "允许 Codex 本次联网吗？",
            ),
            Page::Running => tr("Working", "任务进行中"),
            Page::Results if !self.error.is_empty() => tr("Task interrupted", "任务未完成"),
            Page::Results
                if self.outcome.as_ref().is_some_and(|o| {
                    matches!(o.finding, Finding::Whitespace | Finding::MissingTool)
                }) =>
            {
                tr("Results · Tests not run", "查看成果 · 尚未运行测试")
            }
            Page::Results
                if self
                    .outcome
                    .as_ref()
                    .is_some_and(|o| o.finding != Finding::Passed) =>
            {
                tr("Review needed", "检查未通过，请核对")
            }
            Page::Results => tr("Your results", "查看成果"),
            Page::Diff => tr("All changes in this copy", "副本的全部改动"),
            Page::Log => tr("Check output", "检查详情"),
            Page::Apply => tr("Apply all changes?", "确认写回全部改动？"),
            Page::Discard => tr("Return to the pre-task files?", "回到本轮开始前？"),
            Page::Applied => tr("Changes applied", "成果已写回"),
        }
    }

    pub(super) fn draw(&mut self, f: &mut Frame) {
        self.controls.clear();
        self.confirmed_visible = false;
        let size = f.area();
        let (w, h) = (size.width, size.height);
        fill(f, size, BG);
        if w < 60 || h < 16 {
            at(
                f,
                size,
                0,
                Line::from(tr(
                    "Resize to 60×16 · Esc stops or goes back",
                    "请放大到 60×16 · Esc 停止或返回",
                ))
                .fg(GOLD),
            );
            return;
        }
        if self.language.open() {
            self.language.draw(f, &mut self.controls);
            return;
        }
        if self.models.open() {
            self.models.draw(f, &mut self.controls);
            return;
        }
        if let Some(panel) = &mut self.coach {
            panel.draw(f, &mut self.controls, self.access);
            if !self.notice.is_empty() {
                at(f, size, h - 1, Line::from(safe(&self.notice)).fg(GOLD));
            }
            return;
        }
        let label = if self.agent == Agent::Demo {
            tr("Demo project", "临时演示项目").to_string()
        } else {
            self.project_label.clone()
        };
        studio_header(
            f,
            &mut self.controls,
            if label == env!("CARGO_PKG_NAME") {
                tr("Studio", "工作台")
            } else {
                &label
            },
            self.access.can_request_network,
        );
        let (left, center, right) = columns(Rect::new(0, 3, w, h - 6));
        if let Some(area) = left {
            self.rail(f, area, &label);
        }
        if let Some(area) = right {
            self.details(f, area);
        }
        let pad = if center.height >= 16 { 1 } else { 0 };
        let mut main = center.inner(Margin::new((center.width / 28).clamp(2, 5), pad));
        // Keep long passages readable on wide displays. Code and logs use all columns.
        if !matches!(self.page, Page::Diff | Page::Log) && main.width > 100 {
            main.x += (main.width - 100) / 2;
            main.width = 100;
        }
        if self.page == Page::Write && main.height > 16 {
            let gap = ((main.height - 16) / 3).min(6);
            main.y += gap;
            main.height -= gap;
        }
        at(f, main, 0, Line::from(self.title()).fg(INK).bold());
        if self.page != Page::Consent {
            let copy = format!(" {} {} ", tr("Copy", "副本"), safe(&self.name));
            let room = (main.width as usize).saturating_sub(Line::from(self.title()).width() + 2);
            at(
                f,
                main,
                0,
                Line::from(clip(&copy, room).fg(MINT).bg(ACTIVE)).right_aligned(),
            );
        }
        let inner = Rect::new(main.x, main.y + 2, main.width, main.height - 2);
        match self.page {
            Page::Write => self.compose(f, inner),
            Page::Agents | Page::Chats => self.list(f, inner),
            Page::Running => self.running(f, inner),
            _ => self.review(f, inner),
        }
        let hint = Rect::new(2, h - 3, w - 4, 1);
        if !self.notice.is_empty() {
            at(
                f,
                hint,
                0,
                Line::from(clip(&safe(&self.notice), hint.width as usize)).fg(GOLD),
            );
        } else if self.limit > 0 {
            at(
                f,
                hint,
                0,
                Line::from(format!(
                    "↑ ↓  {}  {}/{}",
                    tr("Scroll", "滚动"),
                    self.scroll + 1,
                    self.limit + 1
                ))
                .fg(DIM),
            );
        } else if self.page == Page::Write {
            let label = if self.agent == Agent::Demo {
                tr(
                    "Local simulation · No model or account",
                    "本地预设任务 · 不调用模型",
                )
            } else if !self.access.can_request_network {
                tr("Offline only until exit", "已锁定离线，退出前有效")
            } else if matches!(self.agent, Agent::ChatGpt(_)) {
                tr(
                    "ChatGPT login · Codex permissions · Review before applying",
                    "使用本机登录 · 权限由 Codex 管理 · 确认后写回",
                )
            } else if matches!(self.agent, Agent::Isolated(_)) && !crate::connector::available() {
                tr(
                    "Needs FON_OPENAI_API_KEY and curl · F7 offline checks",
                    "需 FON_OPENAI_API_KEY 和 curl · F7 可选离线检查",
                )
            } else if self.agent.online() {
                tr(
                    "Auto-save before work · Review before applying",
                    "开始前自动存档，确认后才写回原项目",
                )
            } else {
                tr(
                    "Checks only · No AI requests",
                    "只运行检查，不向 AI 发送请求",
                )
            };
            at(f, hint, 0, Line::from(label).fg(DIM));
        }
        self.buttons(f, Rect::new(0, h - 2, w, 2));
    }

    fn rail(&mut self, f: &mut Frame, area: Rect, name: &str) {
        fill(f, area, PANEL);
        let r = area.inner(Margin::new(2, 1));
        at(
            f,
            r,
            0,
            Line::from(tr("PROJECT", "当前项目")).fg(BLUE).bold(),
        );
        at(f, r, 2, Line::from(clip(name, r.width as usize)).bold());
        at(
            f,
            r,
            3,
            Line::from(tail(&safe(&self.root.to_string_lossy()), r.width as usize)).fg(DIM),
        );
        let step = match self.page {
            Page::Write | Page::Agents | Page::Chats | Page::Consent => 0,
            Page::Running => 1,
            _ => 2,
        };
        for (i, v) in [
            tr("Task", "描述需求"),
            tr("Execution", "执行任务"),
            tr("Results", "查看成果"),
        ]
        .iter()
        .enumerate()
        {
            let y = 5 + i as u16 * 2;
            if y >= r.height - 2 {
                break;
            }
            let line = row(r, y);
            if step == i {
                fill(f, line, ACTIVE);
            }
            at(
                f,
                line,
                0,
                Line::from(vec![
                    format!(" {:02}  ", i + 1).fg(if step == i { MINT } else { DIM }),
                    v.fg(if step == i { INK } else { DIM }),
                ]),
            );
        }
        if matches!(self.page, Page::Write | Page::Results | Page::Applied) {
            let last = row(r, r.height - 1);
            at(
                f,
                last,
                0,
                Line::from(tr("F1 Advanced", "F1 高级工具")).fg(BLUE),
            );
            self.controls.add(last, Target::Key(F(1)));
        }
    }

    fn details(&self, f: &mut Frame, area: Rect) {
        fill(f, area, PANEL);
        let r = area.inner(Margin::new(2, 1));
        at(
            f,
            r,
            0,
            Line::from(tr("STATUS", "项目状态")).fg(BLUE).bold(),
        );
        at(f, r, 2, Line::from(self.agent.title()).fg(INK).bold());
        if let Some(profile) = self.agent.profile() {
            at(
                f,
                r,
                3,
                Line::from(format!("Codex · {}", profile.wire.label())).fg(DIM),
            );
        }
        at(
            f,
            r,
            4,
            Line::from(if self.page == Page::Applied {
                tr("Applied to project", "已写回原项目")
            } else if self.local {
                tr(
                    "Local snapshot · Original untouched",
                    "本地快照 · 保留原文件",
                )
            } else {
                tr("Working in a copy", "在副本中工作")
            })
            .fg(MINT),
        );
        if let Some(save) = &self.save {
            at(
                f,
                r,
                5,
                Line::from(format!("{}  {}", tr("Saved", "已存档"), save.when())).fg(DIM),
            );
        }
        if self.page != Page::Running {
            at(f, r, 7, Line::from(self.stats()).fg(INK).bold());
            for (i, file) in self
                .files()
                .take(r.height.saturating_sub(10) as usize)
                .enumerate()
            {
                at(
                    f,
                    r,
                    9 + i as u16,
                    Line::from(tail(&file, r.width as usize)).fg(DIM),
                );
            }
        }
        at(
            f,
            r,
            r.height - 1,
            Line::from(tr("Project checks offline", "项目检查离线运行")).fg(DIM),
        );
    }

    fn files(&self) -> impl Iterator<Item = String> + '_ {
        self.patch
            .split(|b| *b == b'\n')
            .filter_map(|l| l.strip_prefix(b"diff --git "))
            .map(|l| crate::tui::view::diff_file(&String::from_utf8_lossy(l)))
    }

    fn compose(&mut self, f: &mut Frame, r: Rect) {
        let codex = self.agent.online();
        let agent = Line::from(vec![
            format!(" {} ", clip(self.agent.title(), r.width as usize - 5))
                .fg(INK)
                .bg(ACTIVE)
                .bold(),
            if self.agent == Agent::Demo {
                "".into()
            } else {
                "▾ ".fg(MINT).bg(ACTIVE)
            },
        ]);
        let width = agent.width() as u16;
        let first = Rect::new(r.x, r.y, width, 1);
        at(f, first, 0, agent);
        if self.agent != Agent::Demo {
            self.controls.add(first, Target::Key(F(7)));
        }
        let mut inset = 2;
        if codex {
            let text = format!(" {} ▾ ", safe(&self.context()));
            let width = Line::from(text.as_str()).width() as u16;
            let chat = if first.right() + 2 + width <= r.right() {
                Rect::new(first.right() + 2, r.y, width, 1)
            } else {
                inset = 3;
                Rect::new(r.x, r.y + 1, width, 1)
            };
            at(f, chat, 0, Line::from(text).fg(BLUE).bg(PANEL));
            self.controls.add(chat, Target::Key(F(6)));
        }
        let placeholder = match self.agent {
            Agent::Demo if !self.patch.is_empty() => tr(
                "Add a test for an empty order without losing the earlier fix.",
                "保留上轮修改，再补一个零元订单不包邮的测试。",
            ),
            Agent::Demo => tr(
                "Offer free shipping for orders of 50 or more. Include exactly 50.",
                "请把包邮门槛从 60 元改为满 50 元，刚好 50 元也包邮。",
            ),
            Agent::Inspect if self.access.can_request_network && self.choices.len() == 1 => tr(
                "Install Codex and sign in with ChatGPT, then reopen the project. Enter runs local checks.",
                "安装 Codex 并用 ChatGPT 登录后重开项目。现在可按回车做本地检查。",
            ),
            Agent::Inspect => tr(
                "Check the current copy offline. No AI changes will be made.",
                "离线检查当前副本，不调用 AI，也不会修改项目。",
            ),
            Agent::ChatGpt(_) | Agent::Custom(..) | Agent::Isolated(_) => tr(
                "Describe a change, e.g. add a dark mode and check that it works…",
                "输入需求，例如「给首页加一个深色模式，并检查效果」…",
            ),
        };
        let available = r.height - inset - 1;
        let lines = if codex {
            Paragraph::new(format!("{}▏", self.prompt))
                .wrap(Wrap { trim: false })
                .line_count(r.width - 6)
        } else {
            paragraph(placeholder).line_count(r.width - 4)
        };
        let height = ((lines + 3) as u16).max(7).min(available);
        let field = Rect::new(r.x, r.y + inset, r.width, height);
        let mut inside = input::field(f, field, codex);
        if height >= 7 {
            inside.y += 1;
            inside.height -= 1;
        }
        if codex {
            input::editor(f, inside, &self.prompt, self.cursor, placeholder);
        } else {
            f.render_widget(paragraph(placeholder).fg(INK), inside);
        }
        let note = (field.bottom() - r.y + 1).min(r.height - 1);
        if !self.patch.is_empty() {
            at(
                f,
                r,
                note,
                Line::from(format!(
                    "{}  {}",
                    tr("Already in copy", "副本已有改动"),
                    self.stats()
                ))
                .fg(GOLD),
            );
        } else if self.local {
            at(
                f,
                r,
                note,
                Line::from(tr(
                    "Local snapshot · Existing edits included · No commit",
                    "已用当前文件创建本地快照 · 不改动原项目的提交",
                ))
                .fg(MINT),
            );
        }
    }

    fn list(&mut self, f: &mut Frame, r: Rect) {
        let mut rows: Vec<String> = if self.page == Page::Agents {
            self.choices
                .iter()
                .map(|choice| {
                    let detail = match choice {
                        Agent::ChatGpt(_) => tr("Use Codex permissions", "由 Codex 管理权限"),
                        Agent::Custom(_, p) => {
                            return format!("{}  ·  Codex · {}", choice.title(), p.wire.label());
                        }
                        Agent::Isolated(_) if !crate::connector::available() => {
                            tr("Needs API key and curl", "需密钥和 curl")
                        }
                        Agent::Isolated(_) => tr("API billing", "API 单独计费"),
                        Agent::Inspect | Agent::Demo => tr("Offline", "离线"),
                    };
                    format!("{}  ·  {detail}", choice.title())
                })
                .collect()
        } else {
            if self.last_reply.is_empty() {
                vec![]
            } else {
                vec![
                    tr(
                        "Include last reply (up to 2,000 characters)",
                        "附带上次回复（最多 2000 字）",
                    )
                    .into(),
                ]
            }
        };
        rows.push(
            if self.page == Page::Agents {
                tr(
                    "Advanced · includes outside access",
                    "高级工具 · 含沙箱外助手",
                )
            } else {
                tr("New conversation", "新对话")
            }
            .into(),
        );
        let start = (self.index + 1).saturating_sub(r.height as usize);
        for (i, v) in rows.iter().enumerate().skip(start).take(r.height as usize) {
            let line = row(r, (i - start) as u16);
            let active = i == self.index;
            if active {
                fill(f, line, ACTIVE)
            }
            at(
                f,
                line,
                0,
                Line::from(format!(
                    "{} {}",
                    if active { "▌" } else { " " },
                    clip(v, r.width as usize - 3)
                ))
                .fg(if active { MINT } else { INK }),
            );
            self.controls.add(line, Target::Row(i));
        }
    }

    fn running(&self, f: &mut Frame, r: Rect) {
        let Some(job) = &self.job else { return };
        let seconds = job.since.elapsed().as_secs();
        let label = if job.stopping() {
            tr("Stopping…", "正在停止…")
        } else {
            self.agent.title()
        };
        at(
            f,
            r,
            0,
            Line::from(format!("{label}   {:02}:{:02}", seconds / 60, seconds % 60))
                .fg(BLUE)
                .bold(),
        );
        at(
            f,
            r,
            1,
            Line::from(clip(&safe(&self.prompt), r.width as usize)).fg(DIM),
        );
        let start = self.events.len().saturating_sub((r.height - 3) as usize);
        for (i, line) in self.events.iter().enumerate().skip(start) {
            let last = i + 1 == self.events.len();
            at(
                f,
                r,
                3 + (i - start) as u16,
                Line::from(format!("{}  {line}", if last { "●" } else { "·" })).fg(if last {
                    MINT
                } else {
                    DIM
                }),
            );
        }
    }

    fn review(&mut self, f: &mut Frame, r: Rect) {
        let lines = match self.page {
            Page::Diff => diff_lines(&self.patch, r.width as usize),
            Page::Log => self
                .outcome
                .as_ref()
                .map(|o| o.log.lines().map(|s| Line::from(safe(s))).collect())
                .filter(|v: &Vec<_>| !v.is_empty())
                .unwrap_or_else(|| vec![Line::from(tr("No check output.", "没有检查输出。"))]),
            Page::Consent => {
                let (path, scope, account) = match &self.agent {
                    Agent::Custom(path, _) => (
                        path,
                        tr(
                            "Local Codex controls files and tools outside the mOne sandbox.",
                            "本机 Codex 在 mOne 沙箱外管理文件访问和工具调用。",
                        ),
                        tr(
                            "This endpoint may receive code and tool output. Provider charges may apply.",
                            "代码和工具输出可能发给下方服务，由供应商计费。",
                        ),
                    ),
                    Agent::ChatGpt(path) => (
                        path,
                        tr(
                            "ChatGPT · Outside mOne sandbox. Codex manages access to local files.",
                            "ChatGPT 登录 · 在 mOne 沙箱外运行，Codex 管理本机文件访问。",
                        ),
                        tr(
                            "Code and command output may go to OpenAI. Uses your ChatGPT allowance.",
                            "代码和命令输出可能发给 OpenAI，使用 ChatGPT 账号额度。",
                        ),
                    ),
                    Agent::Isolated(path) => (
                        path,
                        tr(
                            "mOne sandbox · Code and output may go to OpenAI. API costs apply.",
                            "mOne 隔离运行 · 代码和命令输出可能发给 OpenAI，API 单独计费。",
                        ),
                        if crate::connector::available() {
                            tr(
                                "Uses FON_OPENAI_API_KEY. Commands offline.",
                                "使用 FON_OPENAI_API_KEY，命令离线执行。",
                            )
                        } else {
                            tr(
                                "Set FON_OPENAI_API_KEY and install curl first.",
                                "需先设置 FON_OPENAI_API_KEY 并安装 curl。",
                            )
                        },
                    ),
                    _ => return,
                };
                let spaced = r.height >= 13;
                let mut v = vec![
                    Line::from(vec![
                        tr("Project  ", "项目   ").fg(DIM),
                        safe(&self.root.to_string_lossy()).fg(INK).bold(),
                    ]),
                    Line::from(vec![
                        "Codex  ".fg(DIM),
                        safe(&path.to_string_lossy()).fg(INK),
                    ]),
                    Line::from(format!(
                        "{} {}  ·  {}  ·  {}",
                        tr("Copy", "副本"),
                        safe(&self.name),
                        safe(&self.context()),
                        tr("Save before work", "先存档再执行")
                    ))
                    .fg(MINT),
                ];
                if spaced {
                    v.push(Line::default());
                }
                v.push(heading(tr("Access and cost", "访问权限与用量"), r.width));
                v.push(Line::from(scope).fg(GOLD));
                v.push(Line::from(account).fg(INK));
                if let Some(p) = self.agent.profile() {
                    v.push(Line::from(vec![
                        tr("Model   ", "模型   ").fg(DIM),
                        p.model.clone().fg(MINT).bold(),
                    ]));
                    let route = if p.wire == Wire::Responses {
                        tr("Codex connects directly", "Codex 直连")
                    } else {
                        tr("mOne converts requests locally", "mOne 在本机转换协议")
                    };
                    v.push(Line::from(vec![
                        tr("Format  ", "协议   ").fg(DIM),
                        p.wire.label().fg(INK).bold(),
                        format!("  ·  {route}").fg(DIM),
                    ]));
                    v.push(Line::from(vec!["API    ".fg(DIM), p.endpoint().fg(BLUE)]));
                }
                if matches!(self.agent, Agent::Isolated(_)) {
                    v.push(
                        Line::from(format!(
                            "{}  ·  {} {} {}",
                            crate::connector::MODEL,
                            tr("up to", "最多"),
                            crate::codex::bridge::CALLS,
                            tr("API calls", "次模型请求")
                        ))
                        .fg(DIM),
                    );
                }
                if spaced {
                    v.push(Line::default());
                }
                v.push(heading(tr("Request to send", "本轮发送内容"), r.width));
                v.extend(self.request_text().lines().enumerate().map(|(i, s)| {
                    let line = Line::from(safe(s));
                    if i == 0 { line.fg(DIM) } else { line.fg(INK) }
                }));
                v
            }
            Page::Apply => {
                let mut v = vec![
                    Line::from(safe(&self.root.to_string_lossy())).fg(BLUE),
                    Line::from(self.stats()).bold(),
                    Line::from(tr(
                        "Includes earlier edits in this copy. Writes files without committing.",
                        "包含副本此前的修改，只写回文件，不自动提交。",
                    ))
                    .fg(GOLD),
                ];
                if !self
                    .outcome
                    .as_ref()
                    .is_some_and(|o| o.finding == Finding::Passed)
                {
                    v.push(
                        Line::from(tr(
                            "No passing project test on record.",
                            "尚无项目测试通过的记录，请先核对成果。",
                        ))
                        .fg(GOLD),
                    )
                }
                if let Some(o) = &self.outcome {
                    v.push(Line::from(&*o.check).fg(DIM))
                }
                if !self.patch.is_empty() {
                    v.push(Line::default());
                    v.push(heading(tr("Files to apply", "将写回的文件"), r.width));
                    v.extend(self.files().map(Line::from));
                }
                v
            }
            Page::Discard => vec![
                Line::from(tr(
                    "Restore the automatic save in a fresh copy.",
                    "从本次自动存档恢复到新副本。",
                )),
                Line::from(tr(
                    "The current copy stays available in Advanced. Chats are not rewound.",
                    "保留现有副本，可在高级工具中查看。对话不会回滚。",
                ))
                .fg(GOLD),
            ],
            Page::Applied => vec![
                Line::from(self.stats()).fg(MINT),
                Line::from(safe(&self.root.to_string_lossy())),
                Line::from(tr(
                    "Files updated. The previous copy and saves are kept.",
                    "原文件已更新，之前的副本和存档仍保留。",
                )),
            ],
            _ => {
                let mut v = vec![Line::from(self.stats()).fg(BLUE).bold()];
                if !self.error.is_empty() {
                    v.push(Line::from(safe(&self.error)).fg(GOLD))
                }
                if let Some(o) = &self.outcome {
                    if self.agent.online() && !self.changed_this_turn {
                        v.push(Line::from(if self.patch.is_empty() {
                            tr("No file changes this turn. Nothing to apply.", "本轮没有文件改动，无需写回。")
                        } else {
                            tr("No new edits this turn. All changes below are from earlier turns.", "本轮没有新增改动。以下差异来自之前的任务。")
                        }).fg(GOLD));
                    }
                    let status = o.finding.label();
                    v.push(Line::from(format!("{status}  ·  {}", safe(&o.check))).fg(
                        if o.finding == Finding::Passed {
                            MINT
                        } else {
                            GOLD
                        },
                    ));
                    if o.finding != Finding::Passed {
                        v.push(Line::from(o.finding.tip(true)).fg(DIM));
                    }
                    v.push(Line::from(""));
                    v.extend(o.summary.lines().map(|s| Line::from(safe(s))));
                } else if self.error.is_empty() {
                    v.push(
                        Line::from(tr(
                            "Previously saved changes · no new checks",
                            "上次保留的改动 · 尚未重新检查",
                        ))
                        .fg(DIM),
                    );
                }
                if !self.patch.is_empty() {
                    v.push(Line::default());
                    v.push(heading(tr("Changed files", "改动文件"), r.width));
                    v.extend(self.files().take(20).map(|s| Line::from(s).fg(INK)));
                }
                v
            }
        };
        let p = Paragraph::new(lines).wrap(Wrap { trim: false });
        self.limit = p
            .line_count(r.width)
            .saturating_sub(r.height as usize)
            .min(u16::MAX as usize) as u16;
        self.scroll = self.scroll.min(self.limit);
        self.confirmed_visible = self.scroll == self.limit;
        self.controls.detail = Some(r);
        f.render_widget(p.scroll((self.scroll, 0)), r);
    }

    fn buttons(&mut self, f: &mut Frame, bar: Rect) {
        fill(f, bar, PANEL);
        let mut primary = Vec::<(KeyCode, &str)>::new();
        let mut secondary = Vec::<(KeyCode, &str)>::new();
        match self.page {
            Page::Write => {
                primary.push((
                    Enter,
                    if self.agent == Agent::Inspect {
                        tr("Enter Check", "回车 检查")
                    } else {
                        tr("Enter Start", "回车 开始工作")
                    },
                ));
                if self.agent != Agent::Demo {
                    primary.push((F(7), tr("F7 Agent", "F7 助手")))
                }
                if self.access.can_request_network && self.agent != Agent::Demo {
                    primary.push((F(8), tr("F8 Model/API", "F8 模型/API")));
                }
                if self.agent.online() {
                    primary.push((F(6), tr("F6 Chat", "F6 对话")))
                }
                if self.agent != Agent::Demo {
                    secondary.push((F(10), tr("F10 Diagnose", "F10 智能沙箱")));
                }
                secondary.push((F(1), tr("F1 Advanced", "F1 高级工具")));
                secondary.push((Esc, tr("Esc Home", "Esc 首页")));
            }
            Page::Agents | Page::Chats => {
                primary.extend([
                    (Enter, tr("Enter Select", "回车 选择")),
                    (Esc, tr("Esc Back", "Esc 返回")),
                ]);
                if self.page == Page::Agents && self.access.can_request_network {
                    primary.push((F(8), tr("F8 Model/API", "F8 模型/API")));
                }
            }
            Page::Running => {
                primary.push((Esc, tr("Esc Stop", "Esc 停止任务")));
                if self.access.can_request_network && self.agent.online() {
                    primary.push((F(3), tr("F3 Stop & lock offline", "F3 停止并锁定离线")));
                }
            }
            Page::Results => {
                if !self.patch.is_empty() && !self.blocked {
                    primary.push((Enter, tr("Enter Review", "回车 核对写回")))
                }
                if self.can_refine() {
                    primary.push((
                        Char('c'),
                        if self.error.is_empty() {
                            tr("C Refine", "C 继续优化")
                        } else {
                            tr("C Edit & retry", "C 修改重试")
                        },
                    ))
                }
                if self.save.is_some() {
                    primary.push((Char('d'), tr("D Discard", "D 放弃本轮")))
                }
                secondary.extend([
                    (Char('v'), tr("V Diff", "V 看改动")),
                    (Char('l'), tr("L Checks", "L 看检查")),
                ]);
                if self.agent != Agent::Demo {
                    secondary.push((F(10), tr("F10 Diagnose", "F10 智能沙箱")));
                }
                secondary.extend([
                    (F(1), tr("F1 Advanced", "F1 高级")),
                    (Esc, tr("Esc Home", "Esc 首页")),
                ]);
            }
            Page::Consent | Page::Apply | Page::Discard => {
                if self.confirmed_visible {
                    primary.push((
                        Char('y'),
                        match self.page {
                            Page::Consent => tr("Y Allow once", "Y 仅允许本次"),
                            Page::Apply => tr("Y Apply", "Y 确认写回"),
                            _ => tr("Y Restore", "Y 恢复文件"),
                        },
                    ));
                } else {
                    primary.push((PageDown, tr("PgDn Read more", "PgDn 继续查看")))
                }
                if self.page == Page::Consent {
                    primary.push((F(8), tr("F8 Model/API", "F8 模型/API")));
                }
                primary.push((Esc, tr("Esc Cancel", "Esc 取消")));
            }
            Page::Applied => {
                if self.agent != Agent::Demo {
                    primary.push((Char('c'), tr("C Next task", "C 下一项任务")));
                }
                primary.push((Enter, tr("Enter Home", "回车 首页")));
            }
            _ => primary.push((Esc, tr("Esc Results", "Esc 返回成果"))),
        }
        let b = bar.inner(Margin::new(1, 0));
        self.controls.actions(f, row(b, 0), &primary);
        self.controls.buttons(f, row(b, 1), &secondary);
    }
}
