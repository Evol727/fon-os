use super::{Agent, Desk, Page, Target, tr};
use crate::tui::view::{
    ACTIVE, BG, BLUE, DIM, GOLD, INK, MINT, PANEL, at, changes, clip, diff_lines, fill,
    language_hint, safe, tail,
};
use crossterm::event::KeyCode::{self, *};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::Stylize,
    text::Line,
    widgets::{Block, BorderType, Paragraph, Wrap},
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

impl Desk<'_> {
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
            Page::Chats => tr("Choose a conversation", "选择对话"),
            Page::Consent => tr(
                "Allow Codex online for this turn?",
                "允许 Codex 本次联网吗？",
            ),
            Page::Running => tr("Working", "任务进行中"),
            Page::Results if !self.error.is_empty() => tr("Task interrupted", "任务未完成"),
            Page::Results if self.outcome.as_ref().is_some_and(|o| !o.passed) => {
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
        let banner = Rect::new(0, 0, w, 3);
        fill(f, banner, PANEL);
        let name = safe(&self.root.file_name().unwrap_or_default().to_string_lossy());
        let top = banner.inner(Margin::new(2, 0));
        let lang = language_hint();
        let len = lang.width() as u16;
        let label = if self.agent == Agent::Demo {
            tr("Demo project", "临时演示项目").into()
        } else {
            name
        };
        at(
            f,
            top,
            1,
            Line::from(vec![
                " FON OS ".bg(MINT).fg(BG).bold(),
                "   /   ".fg(DIM),
                clip(&label, (top.width - len - 18) as usize).fg(INK).bold(),
            ]),
        );
        at(f, top, 1, lang);
        self.controls
            .add(Rect::new(top.right() - len, 1, len, 1), Target::Key(F(2)));
        let (left, center, right) = columns(Rect::new(0, 3, w, h - 6));
        if let Some(area) = left {
            self.rail(f, area, &label);
        }
        if let Some(area) = right {
            self.details(f, area);
        }
        let pad = if center.height >= 20 { 2 } else { 0 };
        let main = center.inner(Margin::new((center.width / 32).clamp(2, 5), pad));
        at(f, main, 0, Line::from(self.title()).fg(MINT).bold());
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
            } else if matches!(self.agent, Agent::Codex(_)) {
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
                Line::from(format!("  {}  {v}", i + 1)).fg(if step == i { MINT } else { DIM }),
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
        at(
            f,
            r,
            4,
            Line::from(if self.page == Page::Applied {
                tr("Applied to project", "已写回原项目")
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
            .map(|l| {
                let path = String::from_utf8_lossy(l);
                safe(path.rsplit_once(" b/").map_or(&path, |(_, p)| p))
            })
    }

    fn compose(&mut self, f: &mut Frame, r: Rect) {
        let codex = matches!(self.agent, Agent::Codex(_));
        let first = row(r, 0);
        at(
            f,
            first,
            0,
            Line::from(vec![
                tr(" Agent  ", " 助手  ").fg(BLUE),
                format!(
                    " {} {} ",
                    self.agent.title(),
                    if self.agent == Agent::Demo { "" } else { "▾" }
                )
                .fg(INK)
                .bg(ACTIVE)
                .bold(),
            ]),
        );
        if self.agent != Agent::Demo {
            self.controls.add(first, Target::Key(F(7)));
        }
        if codex {
            let chat = row(r, 1);
            at(
                f,
                chat,
                0,
                Line::from(format!(
                    " {} ▾",
                    clip(&safe(&self.context()), r.width as usize - 4)
                ))
                .fg(BLUE),
            );
            self.controls.add(chat, Target::Key(F(6)));
        }
        let inset = if r.height > 14 { 4 } else { 2 };
        let field = Rect::new(r.x, r.y + inset, r.width, r.height - inset - 1);
        let border = Block::bordered()
            .border_type(BorderType::Rounded)
            .fg(if codex { MINT } else { DIM });
        f.render_widget(border, field);
        let inside = field.inner(Margin::new(2, 1));
        if codex && !self.prompt.is_empty() {
            let (before, after) = self.prompt.split_at(self.cursor);
            let content = format!("{before}▏{after}");
            let text = paragraph(&content);
            let y = paragraph(&format!("{before}▏"))
                .line_count(inside.width)
                .saturating_sub(inside.height as usize);
            f.render_widget(text.scroll((y as u16, 0)), inside);
        } else {
            let placeholder = match self.agent {
                Agent::Demo if !self.patch.is_empty() => tr(
                    "Add a test for an empty order without losing the earlier fix.",
                    "保留上轮修改，再补一个零元订单不包邮的测试。",
                ),
                Agent::Demo => tr(
                    "Offer free shipping for orders of 50 or more. Include exactly 50.",
                    "请把包邮门槛从 60 元改成满 50 元，刚好 50 元也要包邮。",
                ),
                Agent::Inspect if self.access.can_request_network && self.choices.len() == 1 => tr(
                    "Codex not found. Install its CLI and restart Studio, or run offline checks.",
                    "未找到 Codex。安装 Codex CLI 后重开工作台，或先运行离线检查。",
                ),
                Agent::Inspect => tr(
                    "Check the current copy offline. No AI changes will be made.",
                    "离线检查当前副本，不调用 AI，也不会修改项目。",
                ),
                Agent::Codex(_) => tr(
                    "Describe a change, e.g. add a dark mode and check that it works…",
                    "输入需求，例如「给首页加一个深色模式，并检查效果」…",
                ),
            };
            f.render_widget(paragraph(placeholder).fg(DIM), inside);
        }
        if !self.patch.is_empty() {
            at(
                f,
                r,
                r.height - 1,
                Line::from(format!(
                    "{}  {}",
                    tr("Already in copy", "副本已有改动"),
                    self.stats()
                ))
                .fg(GOLD),
            );
        }
    }

    fn list(&mut self, f: &mut Frame, r: Rect) {
        let mut rows: Vec<String> = if self.page == Page::Agents {
            self.choices.iter().map(|c| c.title().into()).collect()
        } else {
            self.chats
                .iter()
                .map(|c| {
                    format!(
                        "{}   {}   {}   {}",
                        c.label(),
                        c.when(),
                        c.short_id(),
                        safe(c.name())
                    )
                })
                .collect()
        };
        rows.push(
            if self.page == Page::Agents {
                tr("Other assistants · Advanced", "其他助手 · 高级工具")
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
        let lines =
            match self.page {
                Page::Diff => diff_lines(&self.patch, r.width as usize),
                Page::Log => self
                    .outcome
                    .as_ref()
                    .map(|o| o.log.lines().map(|s| Line::from(safe(s))).collect())
                    .filter(|v: &Vec<_>| !v.is_empty())
                    .unwrap_or_else(|| vec![Line::from(tr("No check output.", "没有检查输出。"))]),
                Page::Consent => {
                    let Agent::Codex(path) = &self.agent else {
                        return;
                    };
                    vec![
                        Line::from(tr(
                            "Outside Fon sandbox. Codex can read files and send data online.",
                            "在 Fon 沙箱外运行。Codex 可读取本机文件并发送数据。",
                        ))
                        .fg(GOLD),
                        Line::from(format!("Codex  {}", safe(&path.to_string_lossy()))),
                        Line::from(format!(
                            "{}  {}",
                            tr("Copy", "副本"),
                            safe(
                                &self
                                    .root
                                    .join(".fon/tasks")
                                    .join(&self.name)
                                    .join("work")
                                    .to_string_lossy()
                            )
                        )),
                        Line::from(safe(&self.context())).fg(BLUE),
                        Line::from(tr(
                            "Workspace write · offline shell · one request",
                            "副本可写 · 命令默认离线 · 仅允许本轮",
                        ))
                        .fg(DIM),
                        Line::from(safe(&self.request_text())),
                    ]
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
                    if !self.outcome.as_ref().is_some_and(|o| o.passed) {
                        v.push(
                            Line::from(tr(
                                "No passing check on record.",
                                "本次没有通过检查的记录。",
                            ))
                            .fg(GOLD),
                        )
                    }
                    if let Some(o) = &self.outcome {
                        v.push(Line::from(&*o.check).fg(DIM))
                    }
                    v.extend(self.files().map(Line::from));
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
                        "Review and commit the files when ready.",
                        "请核对原项目，需要时再提交。",
                    )),
                ],
                _ => {
                    let mut v = vec![Line::from(self.stats()).fg(BLUE).bold()];
                    if !self.error.is_empty() {
                        v.push(Line::from(safe(&self.error)).fg(GOLD))
                    }
                    if let Some(o) = &self.outcome {
                        let status = if o.passed {
                            tr("Passed", "通过")
                        } else {
                            tr("Not passed", "未通过")
                        };
                        v.push(
                            Line::from(format!("{status}  ·  {}", safe(&o.check)))
                                .fg(if o.passed { MINT } else { GOLD }),
                        );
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
                    v.push(Line::from(""));
                    v.extend(self.files().take(20).map(|s| Line::from(s).fg(DIM)));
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
                if matches!(self.agent, Agent::Codex(_)) {
                    primary.push((F(6), tr("F6 Chat", "F6 对话")))
                }
                secondary.push((F(1), tr("F1 Advanced", "F1 高级工具")));
                if self.access.can_request_network {
                    secondary.push((F(3), tr("F3 Offline", "F3 仅离线")))
                }
                secondary.push((Esc, tr("Esc Home", "Esc 首页")));
            }
            Page::Agents | Page::Chats => primary.extend([
                (Enter, tr("Enter Select", "回车 选择")),
                (Esc, tr("Esc Back", "Esc 返回")),
            ]),
            Page::Running => primary.push((Esc, tr("Esc Stop", "Esc 停止任务"))),
            Page::Results => {
                if !self.patch.is_empty() && !self.blocked {
                    primary.push((Enter, tr("Enter Accept", "回车 接受成果")))
                }
                if self.can_refine() {
                    primary.push((Char('c'), tr("C Refine", "C 继续优化")))
                }
                if self.save.is_some() {
                    primary.push((Char('d'), tr("D Discard", "D 放弃本轮")))
                }
                secondary.extend([
                    (Char('v'), tr("V Diff", "V 看改动")),
                    (Char('l'), tr("L Checks", "L 看检查")),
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
                primary.push((Esc, tr("Esc Cancel", "Esc 取消")));
            }
            Page::Applied => primary.push((Enter, tr("Enter Home", "回车 首页"))),
            _ => primary.push((Esc, tr("Esc Results", "Esc 返回成果"))),
        }
        let b = bar.inner(Margin::new(1, 0));
        self.controls.buttons(f, row(b, 0), &primary);
        self.controls.buttons(f, row(b, 1), &secondary);
    }
}
