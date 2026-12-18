use super::{App, Attempt, Mode, Status, tr};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Margin, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

pub(super) const BG: Color = Color::Rgb(13, 18, 27);
pub(super) const PANEL: Color = Color::Rgb(22, 30, 43);
pub(super) const ACTIVE: Color = Color::Rgb(21, 57, 62);
pub(super) const MINT: Color = Color::Rgb(100, 232, 198);
pub(super) const BLUE: Color = Color::Rgb(143, 188, 255);
pub(super) const GOLD: Color = Color::Rgb(248, 199, 113);
const RED: Color = Color::Rgb(255, 132, 147);
pub(super) const INK: Color = Color::Rgb(224, 233, 246);
pub(super) const DIM: Color = Color::Rgb(144, 161, 185);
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
        tr("简体中文", "English").fg(INK),
    ])
    .right_aligned()
}

fn header(f: &mut Frame, app: &App, area: Rect) {
    fill(f, area, PANEL);
    let name = if app.sample {
        "shipping-rs".to_owned()
    } else {
        safe(&app.root.file_name().unwrap_or_default().to_string_lossy())
    };
    let [title, language] = Layout::horizontal([Min(1), Length(13)]).areas(area);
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
            " FON OS ".bg(MINT).fg(BG).bold(),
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
    at(f, language.inner(Margin::new(1, 0)), 1, language_hint());
}

fn sidebar(f: &mut Frame, app: &App, area: Rect) {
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
    let h = if area.height >= 17 { 4 } else { 3 };
    let slots = (area.height.saturating_sub(4) / h).max(1) as usize;
    let offset = (app.selected + 1).saturating_sub(slots);
    for (i, row) in app.rows.iter().enumerate().skip(offset).take(slots) {
        let top = 3 + (i - offset) as u16 * h;
        let row_area = Rect::new(inner.x, inner.y + top, inner.width, h - 1);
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
            Line::from(format!(" {}", tr("CHECK", "检查命令"))).fg(DIM),
        );
        let command = match app.command {
            [] => tr("Not set", "未指定").to_owned(),
            ["cargo", ..] if app.sample => "cargo test --offline".to_owned(),
            ["git", ..] if app.sample => "git grep --all-match".to_owned(),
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

fn changes(patch: &[u8]) -> (usize, usize) {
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

fn diff_lines(patch: &[u8], width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut in_hunk = false;
    let mut number = 0u32;
    for line in String::from_utf8_lossy(patch).lines() {
        if let Some(file) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            let name = file.rsplit_once(" b/").map_or(file, |(_, path)| path);
            lines.push(Line::from(format!("  {}", safe(name))).fg(BLUE).bold());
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

fn detail(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(row) = app.selected() else {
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
            Line::from(tr(
                "N then Enter  ·  Create a copy",
                "按 N 再回车，创建第一个副本",
            ))
            .centered(),
        );
        at(
            f,
            area,
            6,
            Line::from(tr("L  Load an existing save", "按 L 从已有存档恢复进度"))
                .fg(DIM)
                .centered(),
        );
        return;
    };
    let (add, del) = changes(&row.patch);
    at(
        f,
        area,
        1,
        Line::from(vec![
            format!(" {} ", row.name).bg(MINT).fg(BG).bold(),
            format!("   {} ", tr("Diff", "代码差异"))
                .fg(if app.logs { DIM } else { MINT })
                .bold(),
            " / ".fg(FAINT),
            format!(" {}  ", tr("Check log", "测试输出"))
                .fg(if app.logs { MINT } else { DIM })
                .bold(),
            "Tab ".fg(FAINT),
        ]),
    );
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
        Status::Done(r) => format!("{} ms", r.elapsed.as_millis()),
        Status::Error(e) => safe(e),
        _ => String::new(),
    };
    let mut details = vec![status(row), format!("  {info}").fg(DIM)];
    if app.sample && app.command == super::demo::SOURCE_CHECK {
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
    let lines = if app.logs {
        let raw = match &row.status {
            Status::Done(r) => r.text.as_str(),
            Status::Error(e) => e.as_str(),
            Status::Ready => tr(
                "Launch with a check: fon tui -- cargo test",
                "请用 fon tui -- cargo test 指定检查命令。",
            ),
            _ => tr("Waiting for output…", "等待检查完成…"),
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
                    "No edits yet. A opens an assistant. S saves your progress.",
                    "副本与起点一致。按 A 启动助手，按 S 存档。",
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

fn dialog(f: &mut Frame, app: &App, area: Rect) {
    use crate::agent;
    if matches!(app.mode, Mode::Browse) {
        return;
    }
    let name = app.selected().map(|r| r.name.as_str()).unwrap_or("");
    // Keep the whole workspace list visible on wide terminals. On compact
    // terminals, clear the entire band so no double-width glyph straddles it.
    let dock = if area.width >= 91 && area.height >= 22 {
        Rect::new(29, 4, area.width - 29, area.height - 6)
    } else {
        Rect::new(0, 1, area.width, area.height - 2)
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
    let footer = match &app.mode {
        Mode::Browse => return,
        Mode::Test => {
            title = tr("Run Rust tests?", "运行 Rust 测试？");
            lines.push(title_line("cargo test".to_string()));
            lines.push(Line::from(tr(
                "Run in every workspace in order.",
                "将依次测试每一份副本。",
            )));
            lines.push(
                Line::from(tr(
                    "Only run code you trust. Tests can access your files and the network.",
                    "仅运行你信任的代码。测试能访问本机文件和网络。",
                ))
                .fg(GOLD),
            );
            tr(
                "Y  Run tests    Any other key  Cancel",
                "Y  运行测试    其他键  取消",
            )
        }
        Mode::Help => {
            title = tr("Keyboard", "快捷键");
            let text = tr(
                "↑ ↓   Select       Tab    Diff / log\n← →   Scroll       PgUp / PgDn   Page\nN     New          F      Fork\nS     Save         L      Load a copy\nA     Assistant    R      Refresh\nT     Run checks   Enter  Apply\nF2    Language / 语言\nEsc   Back         Q      Quit",
                "↑ ↓   切换方案     Tab    差异 / 测试输出\n← →   滚动一行     PgUp / PgDn   翻页\nN     新建副本     F    从选中项分叉\nS     存档         L    读档到新副本\nA     编程助手     R    刷新文件\nT     重新测试     Enter 写回\nF2    语言 / Language\nEsc   返回         Q    退出",
            );
            lines.extend(text.lines().map(Line::from));
            tr("Press any key to close.", "按任意键返回。")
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
            tr(
                "Y  Apply    Any other key  Cancel",
                "Y  确认写回     其他键  取消",
            )
        }
        Mode::Name { input, .. } | Mode::Restore { input, .. } => {
            title = match &app.mode {
                Mode::Restore { entry, .. } => {
                    lines.push(title_line(entry.name.clone()));
                    lines.push(Line::from(tr(
                        "Your existing workspaces will stay intact.",
                        "当前进度会保留，读档只创建新副本。",
                    )));
                    tr("Load save", "读档")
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
            tr("Enter  Create     Esc  Cancel", "Enter  创建     Esc  取消")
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
            tr("Enter  Save     Esc  Cancel", "Enter  存档     Esc  取消")
        }
        Mode::History { entries, index } => {
            title = tr("Save history", "存档记录");
            let slots = body.height.saturating_sub(5).max(1) as usize;
            let start = (*index + 1).saturating_sub(slots);
            for (i, row) in entries.iter().enumerate().skip(start).take(slots) {
                let item = format!("{}   ·   {}   ·   {}", row.age(), row.source, row.name);
                lines.push(choice(clip(&item, body.width as usize - 4), *index == i));
            }
            let row = &entries[*index];
            lines.push(Line::from(""));
            lines.push(
                Line::from(format!(
                    "  {}/{}   #{}   ·   {}",
                    index + 1,
                    entries.len(),
                    row.id,
                    &row.base[..8]
                ))
                .fg(DIM),
            );
            lines.push(Line::from(row.name.clone()).fg(MINT));
            tr(
                "↑↓  Select    Enter  Load into a new copy    Esc  Back",
                "↑↓  选择    Enter  读档到新副本    Esc  返回",
            )
        }
        Mode::Agents { paths, index } => {
            title = tr("Coding assistants", "编程助手");
            for (i, (label, _)) in agent::TOOLS.iter().enumerate() {
                let available = if paths[i].is_some() {
                    tr("Available", "可用")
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
                Line::from(tr(
                    "Automatically save files before launch.",
                    "启动前自动存档，退出助手后回到这里。",
                ))
                .fg(DIM),
            );
            tr(
                "↑↓  Select    Enter  Review    Esc  Cancel",
                "↑↓  选择    Enter  查看详情    Esc  取消",
            )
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
            tr(
                "Enter  Review    Esc  Cancel",
                "Enter  查看详情    Esc  取消",
            )
        }
        Mode::Start(path) => {
            title = tr("Start this assistant?", "启动编程助手？");
            lines.push(title_line(format!(
                "{}   {name}",
                tr("Workspace", "工作区")
            )));
            lines.push(
                Line::from(tr(
                    "Save first. You can load a new copy with L.",
                    "启动前将自动存档，按 L 可读档到新副本。",
                ))
                .fg(DIM),
            );
            lines.push(
                Line::from(tr(
                    "No sandbox. Only run a trusted tool.",
                    "没有安全沙箱。请只运行可信程序。",
                ))
                .fg(GOLD),
            );
            lines.push(
                Line::from(tr(
                    "The tool has your permissions and network access.",
                    "助手拥有你的系统权限，也可以访问网络。",
                ))
                .fg(GOLD),
            );
            lines.push(Line::from(safe(&path.display().to_string())).fg(BLUE));
            tr(
                "Y  Save and start    Any other key  Cancel",
                "Y  存档并启动    其他键  取消",
            )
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
    f.render_widget(
        Paragraph::new(lines).fg(INK).wrap(Wrap { trim: false }),
        content,
    );
    at(f, keys, 0, Line::from(footer).fg(MINT));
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
    let [top, topic, panes, info, keys] =
        Layout::vertical([Length(3), Length(2), Min(7), Length(2), Length(1)]).areas(area);
    header(f, app, top);
    let subject = if app.sample {
        tr(
            "Free shipping from 50.00, including exactly 50.00",
            "订单满 50 元包邮，包含刚好 50 元的订单",
        )
    } else {
        tr(
            "Local files only. Commands run with host permissions.",
            "本地工作区。命令仍具有宿主权限。",
        )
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
    detail(f, app, right.inner(Margin::new(2, 0)));
    let hint = if app.notice.is_empty() {
        if app.sample && app.command == super::demo::SOURCE_CHECK {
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
                "N  New    F  Fork    R  Refresh    T  Check    Esc  Back",
                "N 新建   F 分叉   R 刷新   T 检查   Esc 返回",
            )
        }
    } else {
        &app.notice
    };
    at(
        f,
        info,
        1,
        Line::from(format!("  {}", safe(hint))).fg(if app.notice.is_empty() { DIM } else { GOLD }),
    );
    fill(f, keys, PANEL);
    let mut hints = vec![
        ("↑↓", tr("Select", "选择")),
        ("Tab", tr("View", "切换")),
        ("S", tr("Save", "存档")),
        ("L", tr("Load", "读档")),
        ("A", "AI"),
        ("Enter", tr("Apply", "写回")),
        ("?", tr("Help", "帮助")),
        ("Q", tr("Quit", "退出")),
    ];
    if area.width < 76 {
        hints.remove(1);
        hints.remove(0);
    } else if area.width >= 94 {
        hints.insert(2, ("T", tr("Test", "测试")));
        hints.insert(2, ("N", tr("New", "新建")));
    }
    let mut items = vec![];
    for (key, desc) in hints {
        items.push(format!("  {key} ").fg(MINT).bold());
        items.push(desc.fg(INK));
    }
    at(f, keys, 0, Line::from(items));
    dialog(f, app, area);
}
