use super::{App, Attempt, Mode, Status, Target, tr};
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Margin, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

pub(super) const BG: Color = Color::Rgb(11, 16, 24);
pub(super) const PANEL: Color = Color::Rgb(18, 26, 38);
pub(super) const SURFACE: Color = Color::Rgb(25, 37, 52);
pub(super) const ACTIVE: Color = Color::Rgb(19, 52, 58);
pub(super) const EDGE: Color = Color::Rgb(69, 123, 126);
pub(super) const MINT: Color = Color::Rgb(101, 233, 200);
pub(super) const BLUE: Color = Color::Rgb(137, 190, 255);
pub(super) const GOLD: Color = Color::Rgb(248, 199, 113);
const RED: Color = Color::Rgb(255, 132, 147);
pub(super) const INK: Color = Color::Rgb(232, 239, 248);
pub(super) const DIM: Color = Color::Rgb(155, 173, 193);
const FAINT: Color = Color::Rgb(99, 120, 147);

pub(super) fn safe(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
pub(super) fn fill(f: &mut Frame, area: Rect, bg: Color) {
    f.render_widget(Block::default().bg(bg).fg(INK), area);
}
pub(super) fn at(f: &mut Frame, area: Rect, y: u16, line: Line<'_>) {
    if y < area.height {
        f.render_widget(line, Rect::new(area.x, area.y + y, area.width, 1));
    }
}

fn status(row: &Attempt) -> Span<'static> {
    let (label, color) = match &row.status {
        Status::Ready => (tr("Unchecked", "未检查"), DIM),
        Status::Running => (tr("Running", "检查中"), BLUE),
        Status::Done(r) if r.success => (tr("Pass", "通过"), MINT),
        Status::Done(_) => (tr("Fail", "失败"), RED),
        Status::Error(_) => (tr("Error", "出错"), GOLD),
        Status::Pending => (tr("Queued", "等待中"), DIM),
    };
    label.fg(color).bold()
}

pub(super) fn language_hint() -> Line<'static> {
    Line::from(vec![
        "F2 ".fg(MINT).bold(),
        crate::settings::current_language().name.fg(INK),
        " ▾".fg(MINT),
    ])
    .right_aligned()
}

/// Keep language and offline controls in place when switching Studio screens.
pub(super) fn studio_header(
    f: &mut Frame,
    controls: &mut super::Controls,
    title: &str,
    online: bool,
) {
    let bar = Rect::new(0, 0, f.area().width, 3);
    fill(f, bar, PANEL);
    let area = bar.inner(Margin::new(if bar.width >= 96 { 3 } else { 2 }, 0));
    let lang = language_hint();
    let x = area.right() - lang.width() as u16;
    controls.add(
        Rect::new(x, 1, lang.width() as u16, 1),
        Target::Key(KeyCode::F(2)),
    );
    at(f, area, 1, lang);
    let lock = if online {
        Line::from(vec![
            "F3 ".fg(MINT).bold(),
            tr("Offline only", "仅离线").fg(INK),
        ])
    } else {
        Line::from(tr("● Offline", "● 已锁定离线")).fg(GOLD)
    };
    let width = lock.width() as u16;
    let region = Rect::new(x - width - 3, 1, width, 1);
    if online {
        controls.add(region, Target::Key(KeyCode::F(3)));
    }
    at(f, region, 0, lock);
    let available = (region.x - area.x).saturating_sub(13) as usize;
    at(
        f,
        area,
        1,
        Line::from(vec![
            " mOne ".bg(ACTIVE).fg(MINT).bold(),
            "  /  ".fg(FAINT),
            clip(title, available).bold().fg(INK),
        ]),
    );
}

fn header(f: &mut Frame, app: &App, area: Rect) -> Rect {
    fill(f, area, PANEL);
    let name = if app.sample {
        tr("shipping-rs", "包邮规则").to_owned()
    } else {
        app.project_label.clone()
    };
    let button = language_hint();
    let [title, language] =
        Layout::horizontal([Min(1), Length(button.width() as u16 + 2)]).areas(area);
    let compact = area.width < 74;
    let [l, r] = if compact {
        [title, area]
    } else {
        Layout::horizontal([Min(1), Length(24)]).areas(title)
    };
    at(
        f,
        l,
        1,
        Line::from(vec![
            "  ".into(),
            " mOne ".bg(MINT).fg(BG).bold(),
            "   /  ".fg(FAINT),
            clip(
                &name,
                l.width.saturating_sub(if app.sample { 23 } else { 16 }) as usize,
            )
            .bold(),
            if app.sample {
                tr("   DEMO", "   演示").fg(GOLD)
            } else {
                "".into()
            },
        ]),
    );
    let passed = app
        .rows
        .iter()
        .filter(|a| matches!(&a.status,Status::Done(s) if s.success))
        .count();
    let failed = app
        .rows
        .iter()
        .filter(|a| matches!(&a.status,Status::Done(s) if !s.success))
        .count();
    let counts = if app.busy() {
        vec![
            format!(
                "{}  {}/{}  ",
                tr("Scanning", "正在检查"),
                app.next + 1,
                app.rows.len()
            )
            .fg(BLUE),
        ]
    } else if passed + failed > 0 {
        vec![
            format!("{} {}   ", passed, tr("passed", "通过")).fg(MINT),
            format!("{} {}  ", failed, tr("failed", "失败")).fg(RED),
        ]
    } else {
        vec![format!("{} {}  ", app.rows.len(), tr("workspaces", "个工作区")).fg(DIM)]
    };
    at(
        f,
        r,
        if compact { 2 } else { 1 },
        Line::from(counts).right_aligned(),
    );
    at(f, language.inner(Margin::new(1, 0)), 1, button);
    Rect::new(language.x, language.y + 1, language.width, 1)
}

fn sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    fill(f, area, PANEL);
    let inner = area.inner(Margin::new(1, 0));
    at(
        f,
        inner,
        1,
        Line::from(vec![
            " ".into(),
            tr("WORKSPACES", "工作区").bold(),
            format!("   {:02}", app.rows.len()).fg(DIM),
        ]),
    );
    let h = match area.height {
        0..=8 => 2,
        9..=16 => 3,
        _ => 4,
    };
    let slots = (area.height.saturating_sub(3) / h).max(1) as usize;
    let offset = (app.selected + 1).saturating_sub(slots);
    for (i, row) in app.rows.iter().enumerate().skip(offset).take(slots) {
        let top = 3 + (i - offset) as u16 * h;
        let row_area = Rect::new(inner.x, inner.y + top, inner.width, (h - 1).max(2));
        app.controls.add(row_area, Target::Row(i));
        let selected = i == app.selected;
        if selected {
            fill(f, row_area, ACTIVE);
        }
        let line = Line::from(vec![
            if selected {
                "▌ ".fg(MINT)
            } else {
                "  ".into()
            },
            row.name
                .clone()
                .bold()
                .fg(if selected { MINT } else { INK }),
        ]);
        let [left, right] = Layout::horizontal([Min(1), Length(10)]).areas(row_area);
        at(f, left, 0, line);
        at(
            f,
            right,
            0,
            Line::from(vec![status(row), " ".into()]).right_aligned(),
        );
        let tag = match (app.sample, row.name.as_str()) {
            (true, "A") => tr("Adjust amount", "只改包邮金额").into(),
            (true, "B") => tr("Include the limit", "满 50 元也包邮").into(),
            _ => format!("#{}", &row.task.base[..8]),
        };
        at(
            f,
            row_area,
            1,
            Line::from(vec![
                if selected {
                    "▌ ".fg(MINT)
                } else {
                    "  ".into()
                },
                Span::styled(tag, Style::new().fg(DIM)),
            ]),
        );
        if h == 4 && selected {
            at(f, row_area, 2, Line::from("▌").fg(MINT));
        }
    }
    let base = 3 + app.rows.len().min(slots) as u16 * h;
    if app.sample && area.height >= base + 9 {
        if let Some(Attempt {
            status: Status::Done(report),
            ..
        }) = app.selected()
        {
            for (i, (test, amount)) in [
                ("below_limit", "49.99"),
                ("at_limit", "50.00"),
                ("above_limit", "50.01"),
            ]
            .iter()
            .enumerate()
            {
                let verdict = if report.text.contains(&format!("test {test} ... ok")) {
                    tr("Pass", "通过").fg(MINT)
                } else if report.text.contains(&format!("test {test} ... FAILED")) {
                    tr("Fail", "失败").fg(RED)
                } else {
                    continue;
                };
                at(
                    f,
                    inner,
                    base + i as u16,
                    Line::from(vec![
                        format!("  {amount}{}     ", tr("", " 元")).fg(DIM),
                        verdict,
                    ]),
                );
            }
        }
    }
    if area.height >= base + 6 {
        let y = area.height - 6;
        at(
            f,
            inner,
            y,
            Line::from(format!(
                " {}",
                "─".repeat(inner.width.saturating_sub(2) as usize)
            ))
            .fg(FAINT),
        );
        at(
            f,
            inner,
            y + 1,
            Line::from(format!(" {}", tr("CHECK", "检查方式"))).fg(DIM),
        );
        let command = match app.command {
            [] => tr("Not set", "未指定").to_owned(),
            ["cargo", ..] if app.sample => tr("cargo test --offline", "离线运行测试").to_owned(),
            ["git", ..] if app.sample => tr("git grep --all-match", "检查包邮条件").to_owned(),
            ["powershell.exe", ..] if app.sample => tr("PowerShell", "检查包邮条件").to_owned(),
            [program, ..] => safe(program),
        };
        at(f, inner, y + 2, Line::from(format!(" {command}")).fg(BLUE));
        if let Some(row) = app.selected() {
            at(
                f,
                inner,
                y + 4,
                Line::from(vec![
                    format!(" {}  ", tr("Base", "起点")).fg(DIM),
                    row.task.base[..8].to_owned().fg(INK),
                ]),
            );
        }
    }
}

pub(super) fn changes(patch: &[u8]) -> (usize, usize) {
    let (mut add, mut del) = (0, 0);
    let mut hunk = false;
    for line in patch.split(|&b| b == b'\n') {
        if line.starts_with(b"diff --git ") {
            hunk = false;
        }
        if line.starts_with(b"@@ ") {
            hunk = true;
        }
        if hunk {
            match line.first() {
                Some(b'+') => add += 1,
                Some(b'-') => del += 1,
                _ => (),
            }
        }
    }
    (add, del)
}

// mOne always uses --no-renames and a/ and b/ prefixes. A filename
// itself can contain " b/", so don't split on an arbitrary occurrence.
pub(super) fn diff_file(header: &str) -> String {
    for (i, _) in header.match_indices(" b/") {
        if header[..i].strip_prefix("a/") == Some(&header[i + 3..]) {
            return safe(&header[i + 3..]);
        }
    }
    safe(header)
}

pub(super) fn diff_lines(patch: &[u8], width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut in_hunk = false;
    let mut number = 0u32;
    for line in String::from_utf8_lossy(patch).lines() {
        if let Some(file) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            lines.push(Line::from(format!("  {}", diff_file(file))).fg(BLUE).bold());
        } else if line.starts_with("@@ ") {
            number = line
                .split_whitespace()
                .nth(2)
                .and_then(|pos| pos.trim_start_matches('+').split(',').next()?.parse().ok())
                .unwrap_or(0);
            in_hunk = true;
            lines.push(Line::from(format!("  {}", safe(line))).fg(FAINT));
        } else if in_hunk {
            let (sign, text, bg) = match line.as_bytes().first() {
                Some(b'+') => ("+", MINT, Color::Rgb(17, 53, 49)),
                Some(b'-') => ("-", RED, Color::Rgb(57, 31, 43)),
                _ => (" ", INK, BG),
            };
            let id = if sign == "-" || line.starts_with('\\') {
                "    ".into()
            } else {
                let id = format!("{number:>4}");
                number = number.saturating_add(1);
                id
            };
            let code = safe(&line.get(1..).unwrap_or("").replace('\t', "    "));
            let mut row = Line::from(vec![
                format!("{id}  ").fg(FAINT),
                format!("{sign} ").fg(text).bold(),
                code.fg(text),
            ])
            .bg(bg);
            if sign != " " && row.width() < width {
                row.push_span(" ".repeat(width - row.width()));
            }
            lines.push(row);
        } else if !line.starts_with("index ")
            && !line.starts_with("--- ")
            && !line.starts_with("+++ ")
        {
            lines.push(Line::from(format!("  {}", safe(line))).fg(DIM));
        }
    }
    lines
}

// Only explain the two bundled edits. Unknown changes go straight to the
// real diff, even if an assistant edited a copy with the original demo name.
fn shipping_example(patch: &[u8]) -> Option<bool> {
    let diff = std::str::from_utf8(patch).ok()?;
    if !diff.starts_with("diff --git a/src/lib.rs b/src/lib.rs\nindex ") {
        return None;
    }
    let (_, hunk) = diff.split_once("\n@@ ")?;
    if hunk.contains("\ndiff --git ") || hunk.contains("\n@@ ") {
        return None;
    }
    let edits = hunk
        .lines()
        .skip(1) // The hunk's line numbers also start with a minus sign.
        .filter(|s| s.starts_with(['+', '-']))
        .collect::<Vec<_>>();
    match edits.as_slice() {
        ["-    let threshold = 6000;", "+    let threshold = 5000;"] => Some(false),
        [
            "-    let threshold = 6000;",
            "-    cents > threshold",
            "+    let threshold = 5000;",
            "+    cents >= threshold",
        ] => Some(true),
        _ => None,
    }
}

fn demo_summary(app: &App) -> Option<bool> {
    if !app.sample || matches!(app.mode, Mode::Confirm) {
        return None;
    }
    let row = app.selected()?;
    let inclusive = shipping_example(&row.patch)?;
    if app.logs {
        let Status::Done(report) = &row.status else {
            return None;
        };
        // If a check failed to run, show its actual error instead of the
        // expected result of the example.
        let checked = if app.command.first() == Some(&"cargo") {
            report.text.contains("test at_limit ... ")
        } else {
            matches!(report.outcome.code(), Some(0 | 1))
        };
        if !checked || report.success != inclusive {
            return None;
        }
    }
    Some(inclusive)
}

fn explain_shipping(
    inclusive: bool,
    checks: bool,
    cargo: bool,
    row: &Attempt,
) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(tr(
            "Goal   Free shipping from 50.00",
            "目标   满 50 元就包邮",
        ))
        .fg(BLUE)
        .bold(),
        Line::default(),
    ];
    if !checks {
        lines.push(
            Line::from(tr(
                "Before   More than 60.00",
                "原来   订单超过 60 元才包邮",
            ))
            .fg(DIM),
        );
        lines.push(
            Line::from(if inclusive {
                tr("Now      50.00 or more", "现在   订单满 50 元就包邮")
            } else {
                tr("Now      More than 50.00", "现在   订单超过 50 元才包邮")
            })
            .fg(INK)
            .bold(),
        );
        lines.push(Line::default());
        lines.push(
            Line::from(if inclusive {
                tr(
                    "Exactly 50.00 qualifies, too.",
                    "刚好 50 元也能包邮，符合要求。",
                )
            } else {
                tr(
                    "Exactly 50.00 still costs extra.",
                    "刚好 50 元仍要付运费。试试方案 B。",
                )
            })
            .fg(if inclusive { MINT } else { GOLD }),
        );
        return lines;
    }
    let Status::Done(report) = &row.status else {
        return lines;
    };
    if cargo {
        for (test, label) in [
            (
                "below_limit",
                tr("49.99   Below the limit", "49.99 元   未满包邮金额"),
            ),
            (
                "at_limit",
                tr("50.00   At the limit", "50.00 元   刚好达到门槛"),
            ),
            (
                "above_limit",
                tr("50.01   Above the limit", "50.01 元   超过包邮金额"),
            ),
        ] {
            let verdict = if report.text.contains(&format!("test {test} ... ok")) {
                tr("Pass", "通过").fg(MINT)
            } else if report.text.contains(&format!("test {test} ... FAILED")) {
                tr("Fail", "未通过").fg(RED)
            } else {
                tr("No result", "无结果").fg(DIM)
            };
            lines.push(Line::from(vec![label.into(), "   ".into(), verdict]));
        }
    } else {
        lines.push(Line::from(tr("Threshold   50.00", "包邮门槛   50 元")));
        lines.push(Line::from(if inclusive {
            tr(
                "Comparison   Greater than or equal",
                "判断条件   大于或等于（≥）",
            )
        } else {
            tr(
                "Comparison   Strictly greater",
                "判断条件   大于（>），未包含等于",
            )
        }));
        lines.push(Line::default());
        lines.push(
            Line::from(tr(
                "Source check only. No code ran.",
                "仅核对源码中的条件，未运行示例代码。",
            ))
            .fg(DIM),
        );
    }
    lines.push(Line::from(report.outcome.to_string()).fg(DIM));
    lines
}

fn detail(f: &mut Frame, app: &mut App, area: Rect, example: Option<bool>) {
    app.controls.detail = Some(area);
    let Some(row) = app.rows.get(app.selected) else {
        for (y, key) in [(4, KeyCode::F(4)), (6, KeyCode::F(6))] {
            app.controls.add(
                Rect::new(area.x, area.y + y, area.width, 1),
                Target::Key(key),
            );
        }
        at(
            f,
            area,
            2,
            Line::from(tr("No workspaces yet", "还没有工作区"))
                .fg(MINT)
                .bold()
                .centered(),
        );
        at(
            f,
            area,
            4,
            Line::from(tr("F4  Create the first copy", "F4  创建第一个副本")).centered(),
        );
        at(
            f,
            area,
            6,
            Line::from(tr("F6  Load an existing save", "F6  从已有存档恢复进度"))
                .fg(DIM)
                .centered(),
        );
        return;
    };
    let (add, del) = changes(&row.patch);
    let explain = example.is_some();
    let changes_label = if explain {
        tr("Changes", "改动说明")
    } else {
        tr("Diff", "代码差异")
    };
    let logs_label = if explain {
        tr("Results", "检查结果")
    } else {
        tr("Check log", "原始日志")
    };
    let stats_width = format!(" +{add}  -{del} ").len() as u16;
    let available = area.width.saturating_sub(stats_width);
    let name = clip(&row.name, available.saturating_sub(25).max(1) as usize);
    let mut x = area.x + Line::from(name.as_str()).width() as u16 + 2;
    let mut title = vec![format!(" {name} ").bg(MINT).fg(BG).bold()];
    for (text, target, active) in [
        (format!(" {changes_label} "), Target::Logs(false), !app.logs),
        (format!(" {logs_label} "), Target::Logs(true), app.logs),
        ("Tab".to_owned(), Target::Key(KeyCode::Tab), false),
    ] {
        let span = text.fg(if active { MINT } else { DIM });
        let width = span.width() as u16;
        if x + width > area.x + available {
            break;
        }
        app.controls.add(Rect::new(x, area.y + 1, width, 1), target);
        title.push(if active { span.bg(ACTIVE).bold() } else { span });
        x += width;
    }
    at(f, area, 1, Line::from(title));
    at(
        f,
        area,
        1,
        Line::from(vec![
            format!(" +{add} ").fg(MINT),
            format!(" -{del} ").fg(RED),
        ])
        .right_aligned(),
    );
    let info = match &row.status {
        Status::Done(r) => format!("{} {}", r.elapsed.as_millis(), tr("ms", "毫秒")),
        Status::Error(e) => safe(e),
        _ => String::new(),
    };
    let mut details = vec![status(row), format!("  {info}").fg(DIM)];
    if app.sample && app.command.first() != Some(&"cargo") {
        details.push(tr("   Source check only", "   仅检查源码文本").fg(GOLD));
    } else if app.sample {
        if let Status::Done(report) = &row.status {
            if report.text.contains("3 passed; 0 failed") {
                details.push(tr("   All 3 tests passed", "   3 项测试全部通过").fg(MINT));
            } else if report.text.contains("at_limit ... FAILED") {
                details.push(tr("   Failed at 50.00", "   刚好 50 元时未包邮").fg(RED));
            }
        }
    }
    at(f, area, 3, Line::from(details));
    let body = Rect::new(
        area.x,
        area.y + 5,
        area.width,
        area.height.saturating_sub(5),
    );
    let lines = if let Some(inclusive) = example {
        explain_shipping(
            inclusive,
            app.logs,
            app.command.first() == Some(&"cargo"),
            row,
        )
    } else if app.logs {
        let raw = match &row.status {
            Status::Done(r) => {
                let text = if r.text.is_empty() {
                    tr("No output.", "命令没有输出。")
                } else {
                    r.text.as_str()
                };
                format!("{}\n\n{text}", r.outcome)
            }
            Status::Error(e) => e.clone(),
            Status::Ready => tr(
                "Launch with a check: mOne tui -- cargo test",
                "请用 mOne tui -- cargo test 指定检查命令。",
            )
            .into(),
            _ => tr("Waiting for output…", "等待检查完成…").into(),
        };
        raw.lines()
            .map(|s| {
                let color = if s.contains("FAILED") || s.starts_with("error") {
                    RED
                } else if s.contains(" ok") {
                    MINT
                } else {
                    INK
                };
                Line::from(safe(s)).fg(color)
            })
            .collect()
    } else if row.patch.is_empty() {
        vec![
            Line::from(match row.status {
                Status::Running | Status::Pending => tr("Reading workspace…", "正在读取工作区…"),
                Status::Error(_) => tr("Tab  Show error", "按 Tab 查看错误"),
                _ => tr(
                    "No edits yet. F7 opens assistants. F5 saves progress.",
                    "副本与起点一致。按 F7 选择助手，按 F5 存档。",
                ),
            })
            .fg(DIM),
        ]
    } else {
        diff_lines(&row.patch, body.width as usize)
    };
    let content = Paragraph::new(lines).wrap(Wrap { trim: false });
    let limit = content
        .line_count(body.width)
        .saturating_sub(body.height as usize)
        .min(u16::MAX as usize) as u16;
    app.limit = limit;
    app.scroll = app.scroll.min(limit);
    f.render_widget(content.scroll((app.scroll, 0)), body);
}

fn dialog(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::agent;
    use KeyCode::*;
    if matches!(app.mode, Mode::Browse) {
        return;
    }
    app.controls.clear();
    let name = app
        .rows
        .get(app.selected)
        .map(|r| r.name.as_str())
        .unwrap_or("");
    // Keep the whole workspace list visible on wide terminals. On compact
    // terminals, clear the entire band so no double-width glyph straddles it.
    let dock = if area.width >= 91 && area.height >= 22 {
        Rect::new(29, 4, area.width - 29, area.height - 6)
    } else {
        // Keep the language button above the modal, even in a text editor.
        Rect::new(0, 2, area.width, area.height - 2)
    };
    let w = dock.width.min(78) - 2;
    let h = dock.height.min(17);
    let rect = Rect::new(
        dock.x + (dock.width - w) / 2,
        dock.y + (dock.height - h) / 2,
        w,
        h,
    );
    let body = rect.inner(Margin::new(3, 2));
    let mut lines = Vec::new();

    let title;
    let title_line = |text: String| Line::from(text).fg(MINT).bold();
    let choice = |text: String, on: bool| {
        let line = Line::from(format!("{}  {text}", if on { "▌" } else { " " }));
        if on {
            line.fg(MINT).bg(ACTIVE).bold()
        } else {
            line.fg(INK)
        }
    };
    let footer: &[(KeyCode, &str)] = match &app.mode {
        Mode::Browse | Mode::Smart(_) => return,
        Mode::Test => {
            title = tr("Run Rust tests?", "运行 Rust 测试？");
            lines.push(title_line("cargo test".to_string()));
            lines.push(Line::from(tr(
                "Run in every workspace in order.",
                "将依次测试每一份副本。",
            )));
            lines.push(Line::from(app.access.commands.label()).fg(GOLD));
            &[
                (Esc, tr("Esc Cancel", "Esc 取消")),
                (Char('y'), tr("Y Run tests", "Y 运行测试")),
            ]
        }
        Mode::Help => {
            title = tr("Keyboard", "快捷键");
            let text = tr(
                "↑ ↓   Select       Tab    Diff / log\n← →   Scroll       PgUp / PgDn   Page\nF4/N  New          F      Fork\nF5/S  Save         F6/L   Timeline · Tab before AI\nF7/A  Assistant    R      Refresh\nF8/T  Run checks   Enter  Review before applying\nF2    Language     F3     Lock offline until exit\nEsc   Back         Q      Quit",
                "↑ ↓   切换方案     Tab    改动 / 检查结果\n← →   滚动一行     PgUp / PgDn   翻页\nF4/N  新建副本     F      从选中项分叉\nF5/S  存档         F6/L   时间线 · Tab 找 AI 动手前\nF7/A  编程助手     R      刷新文件\nF8/T  重新检查     回车   查看写回提示\nF2    选择语言     F3     锁定本次离线\nEsc   返回         Q      退出",
            );
            lines.extend(text.lines().map(Line::from));
            lines.push(Line::from(if app.sample {
                tr(
                    "F9    Team         V      Demo summary / original",
                    "F9    协作消息     V      切换演示说明和原文",
                )
            } else {
                tr("F9    Inbox and shared memory", "F9    协作消息与共享记忆")
            }));
            if matches!(app.access.commands, super::Policy::Sandbox(_)) {
                lines.push(Line::from(tr("F10   Smart Sandbox", "F10   智能沙箱")));
            }
            &[(Esc, tr("Esc Back", "Esc 返回"))]
        }
        Mode::Confirm => {
            title = tr("Apply reviewed changes?", "确认写回看过的改动？");
            let dest = if app.sample {
                tr("temporary demo", "临时演示项目")
            } else {
                tr("original project", "原项目")
            };
            lines.push(title_line(format!("{name}  →  {dest}")));
            lines.push(Line::from(safe(&app.root.display().to_string())).fg(DIM));
            if !app
                .selected()
                .is_some_and(|r| matches!(&r.status,Status::Done(report) if report.success))
            {
                lines.push(
                    Line::from(tr("Checks have not passed.", "这份方案尚未通过测试。")).fg(GOLD),
                );
            }
            &[
                (Esc, tr("Esc Cancel", "Esc 取消")),
                (Char('y'), tr("Y Apply", "Y 确认写回")),
            ]
        }
        Mode::Name { input, .. } | Mode::Restore { input, .. } => {
            title = match &app.mode {
                Mode::Restore { entry, .. } => {
                    lines.push(title_line(format!("{}  ·  {}", entry.when(), entry.source)));
                    lines.push(Line::from(entry.description()).fg(BLUE));
                    lines.push(Line::from(tr(
                        "Your existing workspaces will stay intact.",
                        "当前进度会保留，读档只创建新副本。",
                    )));
                    if entry.before_edit() {
                        tr("Return to before AI edits", "回到 AI 动手前")
                    } else {
                        tr("Load save", "读档")
                    }
                }
                Mode::Name { fork: true, .. } => tr("Fork selected workspace", "从当前副本分叉"),
                _ => tr("New workspace", "新建工作区"),
            };
            lines.push(Line::from(""));
            lines.push(
                Line::from(format!(
                    "{}  {}",
                    tr("New name", "新副本名称"),
                    if input.is_empty() {
                        format!("[{}]", app.next_name())
                    } else {
                        format!("{input}_")
                    }
                ))
                .fg(MINT),
            );
            lines.push(
                Line::from(tr(
                    "Letters, numbers, - and _  ·  Enter accepts default",
                    "可用英文字母、数字、- 和 _，直接回车使用默认名",
                ))
                .fg(DIM),
            );
            &[
                (Enter, tr("Enter Create", "回车 创建副本")),
                (Esc, tr("Esc Cancel", "Esc 取消")),
            ]
        }
        Mode::Save(input) => {
            title = tr("Save progress", "保存进度");
            lines.push(title_line(format!("{}   {name}", tr("Workspace", "副本"))));
            lines.push(
                Line::from(tr(
                    "Git-visible files only. No chat or ignored files.",
                    "保存 Git 可见的文件，不含对话或被忽略的新文件。",
                ))
                .fg(DIM),
            );
            lines.push(Line::from(""));
            lines.push(Line::from(format!("{}  {input}_", tr("Title", "存档名"))).fg(MINT));
            lines.push(
                Line::from(tr(
                    "Leave blank for a quick save.",
                    "留空即可快速存档，重名也会保留旧进度。",
                ))
                .fg(DIM),
            );
            &[
                (Enter, tr("Enter Save", "回车 存档")),
                (Esc, tr("Esc Cancel", "Esc 取消")),
            ]
        }
        Mode::Relay { entries, .. } => {
            title = tr("Collaboration", "协作");
            lines.push(title_line(format!(
                "{name}   ·   {}",
                tr(
                    "Inbox and shared memory · newest first",
                    "收到的结论与项目共享记忆 · 最新在前"
                )
            )));
            lines.push(
                Line::from(tr(
                    "Untrusted data. Verify before use.",
                    "以下内容来自副本，请先核对，不要照抄执行。",
                ))
                .fg(GOLD),
            );
            if entries.is_empty() {
                lines.push(
                    Line::from(tr(
                        "No messages. Select Write to share a result.",
                        "还没有消息。点「写结论」分享第一条。",
                    ))
                    .fg(DIM),
                );
            }
            for entry in entries {
                let topic = match &entry.key {
                    Some(key) => format!("{}  {key}", tr("Shared", "共享")),
                    None => format!("→ {name}   {}", tr("Direct", "定向消息")),
                };
                lines.push(
                    Line::from(format!(
                        "#{}  {}  {topic}   ·   {}",
                        entry.seq,
                        entry.from,
                        &entry.base[..8]
                    ))
                    .fg(BLUE),
                );
                lines.push(Line::from(format!("  {}", safe(&entry.text))).fg(INK));
                lines.push(Line::default());
            }
            &[
                (Enter, tr("Enter Write", "回车 写结论")),
                (F(9), tr("F9 Refresh", "F9 刷新")),
                (PageUp, "↑"),
                (PageDown, "↓"),
                (Esc, tr("Esc Back", "Esc 返回")),
            ]
        }
        Mode::Compose {
            targets,
            index,
            text,
        } => {
            title = tr("Write a conclusion", "写结论");
            let target = if *index == 0 {
                format!("{}  note-{name}", tr("Project memory", "项目共享记忆"))
            } else {
                format!("{}  {}", tr("Send to", "只发给"), targets[*index - 1])
            };
            lines.push(title_line(format!("{name}  →  {target}")));
            lines.push(
                Line::from(tr(
                    "Tab changes recipient. Never include secrets.",
                    "按 Tab 切换接收方。请勿填写口令、密钥等敏感信息。",
                ))
                .fg(GOLD),
            );
            lines.push(
                Line::from(if *index == 0 {
                    tr(
                        "Updates this copy's shared note for all agents.",
                        "更新本副本的共享结论，项目内所有助手都能读取。",
                    )
                } else {
                    tr(
                        "Appends a message to this copy's inbox.",
                        "追加到指定副本的收件箱。",
                    )
                })
                .fg(DIM),
            );
            lines.push(Line::default());
            let max_width = body.width as usize * 2 - 6;
            lines.push(Line::from(format!("› {}_", tail(text, max_width))).fg(INK));
            &[
                (Tab, tr("Tab Recipient", "Tab 接收方")),
                (Enter, tr("Enter Send", "回车 发送")),
                (Esc, tr("Esc Cancel", "Esc 取消")),
            ]
        }
        Mode::History { entries, index } => {
            title = tr("Timeline · Newest first", "存档时间线 · 最新在前");
            let jump = entries.iter().any(|save| save.before_for(Some(name)));
            lines.push(
                Line::from(tr(
                    "   Local time         Copy    Reason",
                    "   本机时间           副本    存档原因",
                ))
                .fg(BLUE),
            );
            let slots = body.height.saturating_sub(7).max(1) as usize;
            let start = (*index + 1).saturating_sub(slots);
            for (i, row) in entries.iter().enumerate().skip(start).take(slots) {
                app.controls.add(
                    Rect::new(body.x, body.y + lines.len() as u16, body.width, 1),
                    Target::Row(i),
                );
                let item = format!(
                    "{}   {:5}   {}",
                    row.when(),
                    clip(&row.source, 5),
                    row.description()
                );
                lines.push(choice(clip(&item, body.width as usize - 4), *index == i));
            }
            let row = &entries[*index];
            lines.push(
                Line::from(format!(
                    "  {}/{}   #{}   ·   {}",
                    index + 1,
                    entries.len(),
                    row.id,
                    row.age()
                ))
                .fg(DIM),
            );
            lines.push(
                Line::from(format!(
                    "{} → {} {}",
                    row.source,
                    tr("new copy", "新副本"),
                    app.next_name()
                ))
                .fg(BLUE),
            );
            lines.push(Line::from(row.description()).fg(MINT));
            if jump {
                &[
                    (Enter, tr("Enter New copy", "回车 新副本")),
                    (Tab, tr("Tab Before AI", "Tab 回到 AI 动手前")),
                    (Esc, tr("Esc Back", "Esc 返回")),
                ]
            } else {
                &[
                    (Enter, tr("Enter Restore a copy", "回车 读档到新副本")),
                    (Esc, tr("Esc Back", "Esc 返回")),
                ]
            }
        }
        Mode::Agents { paths, index } => {
            title = tr("Coding assistants", "编程助手");
            for i in 0..=paths.len() {
                app.controls.add(
                    Rect::new(body.x, body.y + i as u16, body.width, 1),
                    Target::Row(i),
                );
            }
            for (i, (label, program)) in agent::TOOLS.iter().enumerate() {
                let available = if paths[i].is_some()
                    && app.access.can_request_network
                    && *program == "codex"
                {
                    tr("Choose chat · ask each time", "选择对话 · 逐次确认联网")
                } else if paths[i].is_some() {
                    tr("Installed", "已安装")
                } else {
                    tr("Not found", "未找到")
                };
                lines.push(choice(format!("{label:16} {available}"), *index == i));
            }
            lines.push(choice(
                tr("Custom program…", "自定义程序…").to_string(),
                *index == paths.len(),
            ));
            lines.push(Line::from(""));
            lines.push(
                Line::from(match app.access.commands {
                    _ if app.access.can_request_network => tr(
                        "Only Codex can go online. Other tools stay offline.",
                        "仅 Codex 可单独授权联网，其他程序仍离线运行。",
                    ),
                    super::Policy::Sandbox(_) => tr(
                        "Offline. Cloud assistants need host mode.",
                        "沙箱内不能联网或登录云端助手。",
                    ),
                    super::Policy::Host => tr(
                        "Automatically save files before launch.",
                        "启动前自动存档，退出助手后回到这里。",
                    ),
                })
                .fg(DIM),
            );
            &[
                (Enter, tr("Enter Review", "回车 查看详情")),
                (Esc, tr("Esc Cancel", "Esc 取消")),
            ]
        }
        Mode::Chats { chats, index, .. } => {
            title = tr("Codex · Choose a chat", "Codex · 选择对话");
            let width = body.width as usize;
            lines.push(title_line(clip(
                &format!("{}  {name}", tr("Working copy", "工作副本")),
                width,
            )));
            lines.push(
                Line::from(if chats.is_empty() {
                    tr(
                        "No local chat found for this project or copy.",
                        "未找到这个项目或副本的本地对话。",
                    )
                } else {
                    tr(
                        "Copy chats first, then project chats.",
                        "优先显示本副本对话，其次是原项目对话。",
                    )
                })
                .fg(DIM),
            );
            let slots = body.height.saturating_sub(7).max(2) as usize;
            let start = (*index + 1).saturating_sub(slots);
            for i in (start..=chats.len()).take(slots) {
                let text = if let Some(chat) = chats.get(i) {
                    format!("{}  {}  {}", chat.label(), chat.when(), chat.name())
                } else {
                    tr("New chat", "新建空白对话").to_owned()
                };
                app.controls.add(
                    Rect::new(body.x, body.y + lines.len() as u16, body.width, 1),
                    Target::Row(i),
                );
                lines.push(choice(clip(&text, width - 4), *index == i));
            }
            lines.push(Line::default());
            if let Some(chat) = chats.get(*index) {
                lines.push(
                    Line::from(format!(
                        "{}   #{}",
                        clip(chat.name(), width - 14),
                        chat.short_id()
                    ))
                    .fg(BLUE),
                );
                lines.push(
                    Line::from(match chat.origin {
                        crate::codex::Origin::Project => tr(
                            "Fork into this copy. The original chat stays intact.",
                            "带着历史在副本里继续，原项目的对话保持不变。",
                        ),
                        crate::codex::Origin::Copy => tr(
                            "Continue this copy's chat where you left off.",
                            "继续本副本上次的对话，沿用已有上下文。",
                        ),
                    })
                    .fg(MINT),
                );
            } else {
                lines.push(
                    Line::from(tr(
                        "Start without any past chat.",
                        "从空白对话开始，不携带旧对话。",
                    ))
                    .fg(BLUE),
                );
            }
            &[
                (Enter, tr("Enter Review", "回车 核对")),
                (Char('n'), tr("N New", "N 新对话")),
                (Char('r'), tr("R Refresh", "R 刷新")),
                (Esc, tr("Esc Back", "Esc 返回")),
            ]
        }
        Mode::Custom(input) => {
            title = tr("Custom program", "自定义程序");
            lines.push(Line::from(tr(
                "Paste a path or command name, without arguments.",
                "粘贴可执行文件的完整路径或命令名，不要附加参数。",
            )));
            lines.push(title_line(format!(
                "{}_",
                tail(input, body.width as usize - 2)
            )));
            &[
                (Enter, tr("Enter Review", "回车 查看详情")),
                (Esc, tr("Esc Cancel", "Esc 取消")),
            ]
        }
        Mode::Start(super::Assistant::OnlineCodex(path, chat)) => {
            title = tr("Allow Codex online once?", "本次允许 Codex 联网？");
            lines.push(title_line(format!(
                "{}  {name}",
                tr("Auto-save first · Copy", "先自动存档 · 使用副本")
            )));
            if let Some(chat) = chat {
                let label = format!("{}  {}  #{}  ", chat.label(), chat.when(), chat.short_id());
                let room = (body.width as usize).saturating_sub(Line::from(label.as_str()).width());
                lines.push(Line::from(format!("{label}{}", clip(chat.name(), room))).fg(BLUE));
            } else {
                lines.push(Line::from(tr("New chat", "新建空白对话")).fg(BLUE));
            }
            for label in [
                tr(
                    "External Codex runs on the host and can read local files.",
                    "外部 Codex 在 mOne 沙箱外运行，可读取本机文件。",
                ),
                tr(
                    "Code, chat, inbox and memory may go to the cloud.",
                    "代码、对话历史、消息和共享记忆可能发送到云端。",
                ),
                tr(
                    "No mOne file filters or timeout for Codex.",
                    "mOne 的敏感文件保护和超时限制不适用于它。",
                ),
                tr(
                    "Request offline shell. Codex manages approvals.",
                    "已请求命令离线，实际权限和授权由 Codex 管理。",
                ),
            ] {
                lines.push(Line::from(label).fg(GOLD));
            }
            lines.push(Line::from(safe(&path.display().to_string())).fg(BLUE));
            &[
                (Esc, tr("Esc Cancel", "Esc 取消")),
                (Char('y'), tr("Y Allow once", "Y 仅允许本次")),
            ]
        }
        Mode::Start(super::Assistant::Standard(path)) => {
            title = tr("Start this assistant?", "启动编程助手？");
            lines.push(title_line(format!("{}   {name}", tr("Workspace", "副本"))));
            lines.push(
                Line::from(tr(
                    "Save first. You can load a new copy with F6.",
                    "启动前将自动存档，按 F6 可读档到新副本。",
                ))
                .fg(DIM),
            );
            lines.push(Line::from(app.access.commands.label()).fg(GOLD));
            let warning = match app.access.commands {
                super::Policy::Host => tr("Only run a trusted tool.", "请只运行可信程序。"),
                super::Policy::Sandbox(_) => tr(
                    "No interactive input or host login.",
                    "无法交互输入或使用本机登录信息。",
                ),
            };
            lines.push(Line::from(warning).fg(GOLD));
            lines.push(
                Line::from(tr(
                    "Receives inbox and shared memory.",
                    "将提供本副本收到的结论和项目共享记忆。",
                ))
                .fg(DIM),
            );
            lines.push(Line::from(safe(&path.display().to_string())).fg(BLUE));
            &[
                (Esc, tr("Esc Cancel", "Esc 取消")),
                (Char('y'), tr("Y Save and start", "Y 存档并启动")),
            ]
        }
    };
    f.render_widget(ratatui::widgets::Clear, dock);
    fill(f, dock, BG);
    let border = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(MINT))
        .title(format!(" {title} "))
        .bg(PANEL);
    f.render_widget(border, rect);
    let [content, keys] = Layout::vertical([Min(1), Length(1)]).areas(body);
    let text = Paragraph::new(lines).fg(INK).wrap(Wrap { trim: false });
    app.review_clipped = matches!(app.mode, Mode::Start(_) | Mode::Confirm | Mode::Test)
        && text.line_count(content.width) > content.height as usize;
    let text = match &mut app.mode {
        Mode::Relay { offset, limit, .. } => {
            *limit = text
                .line_count(content.width)
                .saturating_sub(content.height as usize)
                .min(u16::MAX as usize) as u16;
            *offset = (*offset).min(*limit);
            text.scroll((*offset, 0))
        }
        _ => text,
    };
    f.render_widget(text, content);
    if app.review_clipped {
        app.controls.buttons(
            f,
            keys,
            &[(
                Esc,
                tr(
                    "Esc Cancel · Enlarge to review",
                    "Esc 取消 · 请放大窗口查看完整内容",
                ),
            )],
        );
        return;
    }
    // Separate confirmation from the previous dialog's primary action, so
    // double-clicking Review cannot also launch a program.
    if matches!(app.mode, Mode::Start(_) | Mode::Confirm | Mode::Test) {
        let [cancel, confirm] = Layout::horizontal([Percentage(50), Percentage(50)]).areas(keys);
        app.controls.buttons(f, cancel, &footer[..1]);
        app.controls.buttons(f, confirm, &footer[1..]);
    } else {
        app.controls.buttons(f, keys, footer);
    }
}

pub(super) fn clip(text: &str, width: usize) -> String {
    if Line::from(text).width() <= width {
        return text.to_string();
    }
    let mut s = String::new();
    for c in text.chars() {
        s.push(c);
        if Line::from(s.as_str()).width() >= width {
            s.pop();
            break;
        }
    }
    format!("{s}…")
}

pub(super) fn tail(text: &str, width: usize) -> String {
    if Line::from(text).width() <= width {
        return text.to_string();
    }
    let mut s = String::new();
    for c in text.chars().rev() {
        s.push(c);
        if Line::from(s.as_str()).width() >= width {
            s.pop();
            break;
        }
    }
    format!("…{}", s.chars().rev().collect::<String>())
}

pub(super) fn draw(f: &mut Frame, app: &mut App) {
    use KeyCode::*;
    app.controls.clear();
    app.review_clipped = false;
    let area = f.area();
    fill(f, area, BG);
    app.too_small = area.width < 60 || area.height < 16;
    if app.too_small {
        at(
            f,
            area,
            0,
            Line::from(tr(
                "Resize to 60x16 or larger. Q exits.",
                "请放大到 60×16 以上。Q 退出。",
            ))
            .fg(GOLD),
        );
        return;
    }
    if app.language.open() {
        app.language.draw(f, &mut app.controls);
        return;
    }
    if let Mode::Smart(panel) = &mut app.mode {
        panel.draw(f, &mut app.controls, app.access);
        return;
    }
    let [top, topic, panes, info, keys] =
        Layout::vertical([Length(3), Length(2), Min(7), Length(1), Length(2)]).areas(area);
    let language_button = header(f, app, top);
    let subject = if app.sample && app.access.commands == super::Policy::Host {
        tr(
            "Free shipping from 50.00, including exactly 50.00",
            "订单满 50 元包邮，包含刚好 50 元的订单",
        )
        .into()
    } else {
        app.access.label()
    };
    at(
        f,
        topic,
        0,
        Line::from(vec![
            tr("  Task    ", "  任务    ").fg(BLUE).bold(),
            subject.into(),
        ]),
    );
    let w = if area.width >= 91 { 29 } else { 21 };
    let [left, right] = Layout::horizontal([Length(w), Min(1)]).areas(panes);
    sidebar(f, app, left);
    let summary = demo_summary(app);
    detail(
        f,
        app,
        right.inner(Margin::new(2, 0)),
        summary.filter(|_| !app.raw_demo),
    );
    let hint = if app.notice.is_empty() {
        if summary.is_some() && app.raw_demo {
            tr(
                "V  Back to the explanation    Tab  Diff / log",
                "V 返回说明    Tab 切换代码差异和原始日志",
            )
        } else if summary.is_some() {
            tr(
                "V  Raw   Tab  Results   F6  Restore the pre-edit copy",
                "V 查看原文    Tab 检查结果    F6 体验回到修改前",
            )
        } else if app.sample && matches!(app.access.commands, super::Policy::Sandbox(_)) {
            tr(
                "Offline demo checks source text only.",
                "离线沙箱演示仅检查源码文本。",
            )
        } else if app.sample && app.command == super::demo::SOURCE_CHECK {
            tr(
                "Git checks two expressions. Install Rust to run the tests.",
                "未检测到 Cargo。当前用 Git 检查两处源码，安装 Rust 后可运行测试。",
            )
        } else if app.sample {
            tr(
                "Demo only. Apply changes to the temporary folder.",
                "演示模式，写回只影响临时项目。",
            )
        } else {
            tr(
                "Click a button below. F5 saves, F6 restores a copy.",
                "单击下方按钮即可操作。F5 存档，F6 读档到新副本。",
            )
        }
    } else {
        &app.notice
    };
    at(
        f,
        info,
        0,
        Line::from(format!("  {}", safe(hint))).fg(if app.notice.is_empty() { DIM } else { GOLD }),
    );
    fill(f, keys, PANEL);
    let [primary, secondary] = Layout::vertical([Length(1), Length(1)]).areas(keys);
    app.controls.buttons(
        f,
        primary,
        &[
            (F(4), tr("F4 New", "F4 新建")),
            (F(5), tr("F5 Save", "F5 存档")),
            (F(6), tr("F6 Load", "F6 读档")),
            (F(7), tr("F7 Agent", "F7 助手")),
            (Enter, tr("Enter Apply", "回车 写回")),
        ],
    );
    let mut more = vec![
        (
            Esc,
            if app.from_home {
                tr("Esc Home", "Esc 首页")
            } else {
                tr("Esc Exit", "Esc 退出")
            },
        ),
        (F(9), tr("F9 Team", "F9 协作")),
        (F(1), tr("F1 Help", "F1 帮助")),
        (F(8), tr("F8 Test", "F8 检查")),
        (Char('f'), tr("F Fork", "F 分叉")),
        (Char('r'), tr("R Refresh", "R 刷新")),
    ];
    if app.sample {
        more.insert(
            2,
            (
                Char('v'),
                if app.raw_demo {
                    tr("V Explain", "V 说明")
                } else {
                    tr("V Raw", "V 原文")
                },
            ),
        );
    }
    if matches!(app.access.commands, super::Policy::Sandbox(_)) {
        more.insert(4, (F(10), tr("F10 Smart", "F10 智能沙箱")));
    }
    if app.from_home {
        more.push((Char('q'), tr("Q Quit", "Q 退出")));
    }
    if app.access.commands == super::Policy::Host || app.access.can_request_network {
        more.push((F(3), tr("F3 Offline", "F3 仅离线")));
    }
    app.controls.buttons(f, secondary, &more);
    dialog(f, app, area);
    app.controls.add(language_button, Target::Key(F(2)));
}
