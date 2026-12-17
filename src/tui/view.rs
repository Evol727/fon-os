use super::{App, Attempt, Mode, Status, tr};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Margin, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
};

const BG: Color = Color::Rgb(13, 18, 27);
const PANEL: Color = Color::Rgb(22, 30, 43);
const ACTIVE: Color = Color::Rgb(21, 57, 62);
const MINT: Color = Color::Rgb(100, 232, 198);
const BLUE: Color = Color::Rgb(143, 188, 255);
const GOLD: Color = Color::Rgb(248, 199, 113);
const RED: Color = Color::Rgb(255, 132, 147);
const INK: Color = Color::Rgb(224, 233, 246);
const DIM: Color = Color::Rgb(144, 161, 185);
const FAINT: Color = Color::Rgb(99, 120, 147);

fn safe(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
fn fill(f: &mut Frame, area: Rect, bg: Color) {
    f.render_widget(Block::default().bg(bg).fg(INK), area);
}
fn at(f: &mut Frame, area: Rect, y: u16, line: Line<'_>) {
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

fn header(f: &mut Frame, app: &App, area: Rect) {
    fill(f, area, PANEL);
    let name = if app.sample {
        "shipping-rs".to_owned()
    } else {
        safe(&app.root.file_name().unwrap_or_default().to_string_lossy())
    };
    let [l, r] = Layout::horizontal([Min(1), Length(24)]).areas(area);
    at(
        f,
        l,
        1,
        Line::from(vec![
            "  ".into(),
            " FON OS ".bg(MINT).fg(BG).bold(),
            "   /  ".fg(FAINT),
            name.bold(),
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
    at(f, r, 1, Line::from(counts).right_aligned());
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
                "N  Create from a clean Git commit",
                "按 N 从干净的 Git 提交创建副本",
            ))
            .centered(),
        );
        at(
            f,
            area,
            6,
            Line::from(tr("Try: fon tui --demo", "也可以运行 fon tui --demo"))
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
                _ => tr("No changes from base.", "与起点没有差异。"),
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
    let name = app.selected().map(|r| r.name.as_str()).unwrap_or("");
    let (title,body)=match &app.mode{
        Mode::Browse=>return,
        Mode::Help=>(tr("Keyboard","快捷键"),tr(
            "↑ ↓   Select     Tab   Diff / log\n← →   Scroll     PgUp / PgDn   Page\nN     New        F     Fork selected\nR     Reload files     T   Run checks\nEnter Apply      Q     Exit\n\nPress any key to close.",
            "↑ ↓ 切换方案    Tab  差异 / 测试输出\n← → 滚动一行    PgUp / PgDn 翻页\nN   新建副本    F    从选中项分叉\nR   刷新文件    T    重新测试\nEnter 写回      Q    退出\n\n按任意键返回。").to_owned()),
        Mode::Confirm=>{
            let dest=if app.sample{tr("temporary demo","临时演示项目")}else{tr("original project","原项目")};
            let prompt=tr("Apply reviewed changes?","确认写回看过的改动？");
            let warning=if app.selected().is_some_and(|r|matches!(&r.status,Status::Done(report) if report.success)){""}else{
                tr("Checks have not passed.","这份方案尚未通过测试。")
            };
            (prompt,format!("{name}  →  {dest}\n{warning}\n\n{}",tr("Y  Apply    Any other key  Cancel","Y  确认写回     其他键  取消")))
        }
        Mode::Name{fork,input}=>(
            if *fork{tr("Fork selected workspace","从选中项分叉")}else{tr("New workspace","新建副本")},
            format!("{}  {input}_\n\n{}",tr("Name","名称"),tr("Enter  Create   Esc  Cancel","Enter  创建    Esc  取消"))
        )
    };
    let w = area.width.min(62) - 2;
    let h = area.height.min(13);
    let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    f.render_widget(ratatui::widgets::Clear, rect);
    let border = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(MINT))
        .title(format!(" {title} "))
        .bg(PANEL);
    f.render_widget(border, rect);
    f.render_widget(
        Paragraph::new(body).fg(INK).wrap(Wrap { trim: false }),
        rect.inner(Margin::new(3, 2)),
    );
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
                "R  Refresh from disk before review.",
                "R 刷新磁盘上的改动。",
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
        ("T", tr("Test", "测试")),
        ("Enter", tr("Apply", "写回")),
        ("?", tr("Help", "帮助")),
        ("Q", tr("Quit", "退出")),
    ];
    if area.width < 68 {
        hints.remove(2);
    } else if area.width >= 94 {
        hints.insert(2, ("F", tr("Fork", "分叉")));
        hints.insert(2, ("R", tr("Refresh", "刷新")));
    }
    let mut items = vec![];
    for (key, desc) in hints {
        items.push(format!("  {key} ").fg(MINT).bold());
        items.push(desc.fg(INK));
    }
    at(f, keys, 0, Line::from(items));
    dialog(f, app, area);
}
