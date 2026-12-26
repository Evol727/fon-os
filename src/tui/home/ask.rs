//! Studio starts with an editable task. No project is opened while typing.
use super::{
    Controls, Projects, Target, input,
    lookup::{self, Catalog, Hit, Reason},
    tr,
};
use crate::tui::{
    projects::Project,
    view::{ACTIVE, BLUE, DIM, GOLD, INK, MINT, PANEL, at, clip, fill, safe, studio_header, tail},
};
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::{Color, Stylize},
    text::Line,
};
use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Ask {
    text: String,
    cursor: usize,
    catalog: Option<Catalog>,
    hits: Vec<Hit>,
    selected: Option<usize>,
}

impl Ask {
    pub fn empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn draft(&self, path: &Path) -> &str {
        let title = self
            .hits
            .iter()
            .find(|h| h.path == path)
            .and_then(|h| h.title.as_deref());
        if lookup::name_only(&self.text, path, title) {
            ""
        } else {
            &self.text
        }
    }

    fn refresh(&mut self, cwd: &Path, projects: &Projects) {
        if self.empty() {
            self.hits.clear();
            self.selected = None;
            return;
        }
        let catalog = self.catalog.get_or_insert_with(|| {
            let home =
                env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
            Catalog::discover(cwd, projects, home.as_deref())
        });
        self.hits = catalog.rank(&self.text);
        if self.hits.first().is_some_and(|h| h.reason != Reason::Other) {
            self.hits.retain(|h| h.reason != Reason::Other);
        }
        self.selected = self.hits.first().and_then(|first| {
            (first.reason != Reason::Other
                && self
                    .hits
                    .get(1)
                    .is_none_or(|second| second.reason != first.reason))
            .then_some(0)
        });
    }

    pub fn paste(&mut self, text: &str, cwd: &Path, projects: &Projects, notice: &mut String) {
        notice.clear();
        input::insert_text(&mut self.text, &mut self.cursor, text, notice);
        self.refresh(cwd, projects);
    }

    pub fn key(
        &mut self,
        key: KeyCode,
        cwd: &Path,
        projects: &Projects,
        notice: &mut String,
    ) -> Option<PathBuf> {
        use KeyCode::*;
        match key {
            Up | Down if !self.hits.is_empty() => {
                let n = self.hits.len();
                self.selected = Some(match (key, self.selected) {
                    (Up, Some(i)) => (i + n - 1) % n,
                    (Up, None) => n - 1,
                    (_, Some(i)) => (i + 1) % n,
                    (_, None) => 0,
                });
            }
            Enter => {
                if let Some(i) = self.selected {
                    return Some(self.hits[i].path.clone());
                }
                *notice = if self.empty() {
                    tr(
                        "Describe a task or press Tab for projects.",
                        "请输入需求，或按 Tab 打开项目列表。",
                    )
                } else if self.hits.is_empty() {
                    tr(
                        "No local projects found. Tab opens the project list.",
                        "没找到本地项目。按 Tab 打开项目列表。",
                    )
                } else {
                    tr(
                        "Add a project name or select a project with ↓.",
                        "请补充项目名，或按 ↓ 选择一个项目。",
                    )
                }
                .into();
            }
            _ => {
                let old_len = self.text.len();
                input::edit_text(&mut self.text, &mut self.cursor, key, notice);
                if self.text.len() != old_len {
                    self.refresh(cwd, projects);
                }
            }
        }
        None
    }

    pub fn select(&mut self, i: usize) {
        self.selected = Some(i);
    }

    pub fn draw(
        &self,
        f: &mut Frame,
        controls: &mut Controls,
        recent: Option<&Project>,
        online: bool,
        model: &str,
        notice: &str,
    ) {
        let (w, h) = (f.area().width, f.area().height);
        studio_header(f, controls, tr("Studio", "工作台"), online);
        // Leave room for two unambiguous project paths even at 60 × 16.
        let width = (w - 6).min(84);
        let x = (w - width) / 2;
        let mut y = 3 + u16::from(h >= 17) + h.saturating_sub(22) / 3;
        if h >= 22 {
            wordmark(f, Rect::new(x, y, width, 4));
            y += 5;
        }
        at(
            f,
            Rect::new(x, y, width, 1),
            0,
            Line::from(tr("What would you like to do?", "今天想做什么？"))
                .centered()
                .fg(INK)
                .bold(),
        );
        y += if h >= 24 { 2 } else { 1 };
        let field = Rect::new(x, y, width, (h / 5).clamp(5, 7));
        self.compose(f, controls, field, recent.is_some());

        let top = field.bottom() + u16::from(h >= field.bottom() + 8);
        let list = Rect::new(x, top, width, h - 2 - top);
        if self.empty() {
            if let Some(project) = recent {
                at(
                    f,
                    list,
                    0,
                    Line::from(tr("  Last opened", "  上次打开")).fg(DIM),
                );
                let tag = if project.selected.is_empty() {
                    String::new()
                } else {
                    format!("{} {}", tr("Copy", "副本"), project.selected)
                };
                let rect =
                    project_row(f, list, 0, &project.path, Some(&project.label), &tag, false);
                controls.add(rect, Target::Key(KeyCode::Enter));
            } else {
                at(
                    f,
                    list,
                    1,
                    Line::from(tr(
                        "mOne matches local projects as you type.",
                        "输入需求，mOne 会在本机查找匹配的项目。",
                    ))
                    .centered()
                    .fg(DIM),
                );
            }
        } else {
            self.suggestions(f, controls, list);
        }
        if !notice.is_empty() {
            at(
                f,
                Rect::new(x, h - 2, width, 1),
                0,
                Line::from(clip(&safe(notice), width as usize)).fg(GOLD),
            );
        }
        let footer = Rect::new(0, h - 1, w, 1);
        fill(f, footer, PANEL);
        let bar = footer.inner(Margin::new(2, 0));
        let escape = if self.empty() {
            tr("Esc Quit", "Esc 退出")
        } else {
            tr("Esc Clear", "Esc 清空")
        };
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let version_len = Line::from(version.as_str()).width() as u16;
        at(f, bar, 0, Line::from(version).fg(DIM).right_aligned());
        let right = bar.right() - version_len - Line::from(escape).width() as u16 - 4;
        controls.buttons(
            f,
            Rect::new(right, bar.y, bar.right() - right, 1),
            &[(KeyCode::Esc, escape)],
        );
        let label = tr("F1 Setup", "F1 环境检查");
        controls.buttons(f, bar, &[(KeyCode::F(1), label)]);
        let mut left = bar.x + Line::from(label).width() as u16 + 4;
        if online {
            let models = tr("F8 Model/API", "F8 模型/API");
            controls.buttons(
                f,
                Rect::new(left, bar.y, right - left, 1),
                &[(KeyCode::F(8), models)],
            );
            left += Line::from(models).width() as u16 + 4;
        }
        let (status, color) = if online {
            (model, MINT)
        } else {
            (tr("Local checks", "本地检查"), BLUE)
        };
        let status = clip(status, right.saturating_sub(left + 3) as usize);
        if right >= left + 7 {
            at(
                f,
                Rect::new(left, bar.y, right - left, 1),
                0,
                Line::from(vec!["● ".fg(color), status.fg(DIM)]),
            );
        }
    }

    fn compose(&self, f: &mut Frame, controls: &mut Controls, field: Rect, recent: bool) {
        use KeyCode::*;
        let inside = input::field(f, field, true);
        let top = u16::from(field.height >= 7);
        let editor = Rect::new(
            inside.x,
            inside.y + top,
            inside.width,
            inside.height - top - 1,
        );
        input::editor(
            f,
            editor,
            &self.text,
            self.cursor,
            tr(
                "Try “Add a search button to mOne”",
                "输入需求，例如「帮我在 mOne 加个搜索按钮」",
            ),
        );

        let row = Rect::new(inside.x, inside.bottom() - 1, inside.width, 1);
        let action = match self.selected {
            Some(i) if self.draft(&self.hits[i].path).is_empty() => {
                (Enter, tr("Enter Open →", "回车 打开 →"))
            }
            Some(_) => (Enter, tr("Enter Review →", "回车 核对 →")),
            None if self.empty() && recent => (Enter, tr("Enter Continue →", "回车 继续 →")),
            None if !self.hits.is_empty() => (Down, tr("↓ Choose", "↓ 选项目")),
            None => (Tab, tr("Tab Projects →", "Tab 我的项目 →")),
        };
        let width = Line::from(action.1).width() as u16 + 2;
        let button = Rect::new(row.right() - width, row.y, width, 1);
        controls.actions(f, button, &[action]);
        let mut left = row.x;
        if action.0 != Tab {
            let text = tr("Tab Projects", "Tab 我的项目");
            controls.buttons(f, row, &[(Tab, text)]);
            left += Line::from(text).width() as u16 + 5;
        }
        let hint = tr("Shift+Enter New line", "Shift+Enter 换行");
        if button.x.saturating_sub(left) > Line::from(hint).width() as u16 {
            at(
                f,
                Rect::new(left, row.y, button.x - left, 1),
                0,
                Line::from(hint).fg(DIM),
            );
        }
    }

    fn suggestions(&self, f: &mut Frame, controls: &mut Controls, r: Rect) {
        let heading = if self.hits.is_empty() {
            tr(
                "No local project found. Press Tab to browse.",
                "没找到本地项目，按 Tab 浏览。",
            )
        } else if self.selected.is_some() {
            tr("Selected project", "已选项目")
        } else if self.hits[0].reason == Reason::Other {
            tr(
                "Add a name or choose below.",
                "请补充项目名，或从下方选择。",
            )
        } else {
            tr("Choose a matching project", "请选择要修改的项目")
        };
        at(
            f,
            r,
            0,
            Line::from(format!("  {heading}")).fg(if self.selected.is_some() {
                MINT
            } else {
                GOLD
            }),
        );
        if self.hits.len() > 1 {
            let hint = format!(
                "{}  {}  ",
                self.hits.len(),
                tr("matches  ↑ ↓", "个项目  ↑ ↓")
            );
            at(f, r, 0, Line::from(hint.fg(DIM)).right_aligned());
        }
        let slots = ((r.height - 1) / row_height(r)) as usize;
        let start = (self.selected.unwrap_or(0) + 1).saturating_sub(slots);
        for (i, hit) in self.hits.iter().enumerate().skip(start).take(slots) {
            let reason = match hit.reason {
                Reason::Other => "",
                Reason::Keywords(_) => tr("Keywords", "关键词匹配"),
                Reason::Title => tr("README title", "项目标题匹配"),
                _ => tr("Name", "项目名匹配"),
            };
            let rect = project_row(
                f,
                r,
                (i - start) as u16,
                &hit.path,
                hit.title.as_deref().filter(|_| hit.reason == Reason::Title),
                reason,
                self.selected == Some(i),
            );
            controls.add(rect, Target::Row(i));
        }
    }
}

fn row_height(r: Rect) -> u16 {
    if r.height >= 8 { 3 } else { 2 }
}

fn project_row(
    f: &mut Frame,
    list: Rect,
    index: u16,
    path: &Path,
    title: Option<&str>,
    tag: &str,
    selected: bool,
) -> Rect {
    let h = row_height(list);
    let rect = Rect::new(list.x, list.y + 1 + index * h, list.width, 2);
    let area = rect.inner(Margin::new(2, 0));
    let folder = path.file_name().unwrap_or_default().to_string_lossy();
    let name = safe(title.unwrap_or(&folder));
    let marker = if selected { MINT } else { BLUE };
    fill(f, rect, if selected { ACTIVE } else { PANEL });
    let tag = clip(tag, (area.width / 3) as usize);
    let tag_width = Line::from(tag.as_str()).width();
    at(
        f,
        area,
        0,
        Line::from(vec![
            if selected {
                "▌ ".fg(marker)
            } else {
                "› ".fg(marker)
            },
            clip(&name, area.width as usize - tag_width - 5)
                .fg(INK)
                .bold(),
        ]),
    );
    at(f, area, 0, Line::from(tag.fg(marker)).right_aligned());
    at(
        f,
        area,
        1,
        Line::from(vec![
            (if selected { "▌ " } else { "  " }).fg(marker),
            tail(&safe(&path.to_string_lossy()), area.width as usize - 2).fg(DIM),
        ]),
    );
    rect
}

fn wordmark(f: &mut Frame, area: Rect) {
    let letters = [
        ["          ", "▄██████▄", "        ", "        ", "    "],
        ["██▀███▀██▄", "██    ██", "██▀▀▀██▄", "▄██▀▀██▄", "    "],
        ["██  ██  ██", "██    ██", "██    ██", "██▀▀▀▀▀▀", "    "],
        ["██  ██  ██", "▀██████▀", "██    ██", "▀██████▀", "▄▄▄▄"],
    ];
    for (i, [m, o, n, e, cursor]) in letters.into_iter().enumerate() {
        let line = Line::from(vec![
            m.fg(MINT),
            " ".into(),
            o.fg(Color::Rgb(105, 222, 220)),
            " ".into(),
            n.fg(Color::Rgb(119, 206, 241)),
            " ".into(),
            e.fg(BLUE),
            " ".into(),
            cursor.fg(INK),
        ]);
        at(f, area, i as u16, line.centered());
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Choice, Page, tests::picker};
    use super::*;
    use crossterm::event::KeyCode::*;
    use ratatui::{Terminal, backend::TestBackend};
    use std::fs;

    #[test]
    fn resizing_keeps_the_composer_and_both_choices_clickable() {
        let mut ui = picker(&std::env::temp_dir());
        ui.landing();
        let mut terminal = Terminal::new(TestBackend::new(60, 16)).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let tab = ui.controls.click(Target::Key(Tab));
        assert_eq!(ui.mouse(tab), Some(Tab));
        ui.ask.text = format!("{}\n第二行", "写一段说明".repeat(20));
        ui.ask.cursor = ui.ask.text.len();
        ui.ask.hits = ["研发", "备份"]
            .map(|dir| Hit {
                path: PathBuf::from(dir).join("mOne"),
                reason: Reason::Name,
                title: None,
            })
            .into();
        for (w, h) in [
            (60, 16),
            (62, 17),
            (80, 21),
            (80, 22),
            (80, 24),
            (108, 30),
            (196, 55),
            (60, 16),
        ] {
            terminal.backend_mut().resize(w, h);
            terminal.resize(Rect::new(0, 0, w, h)).unwrap();
            let frame = terminal.draw(|f| ui.draw(f)).unwrap();
            assert_eq!(
                frame.buffer.content.iter().any(|c| c.symbol() == "█"),
                h >= 22
            );
            for target in [
                Target::Row(0),
                Target::Row(1),
                Target::Key(Tab),
                Target::Key(Down),
                Target::Key(Esc),
                Target::Key(F(2)),
                Target::Key(F(3)),
                Target::Key(F(8)),
            ] {
                assert_eq!(ui.controls.hit(ui.controls.click(target)), Some(target));
            }
            let down = ui.mouse(ui.controls.click(Target::Key(Down))).unwrap();
            assert!(ui.key(down).unwrap().is_none());
            terminal.draw(|f| ui.draw(f)).unwrap();
            let submit = ui.mouse(ui.controls.click(Target::Key(Enter))).unwrap();
            assert!(
                matches!(ui.key(submit).unwrap(),Some(Choice::Open(p)) if p==ui.ask.hits[0].path)
            );
            ui.ask.selected = None;
        }
    }

    #[test]
    fn model_menu_keeps_the_task_separate_from_keys_and_restores_saved_models() {
        let root = crate::demo::create_temp_project("models-home").unwrap();
        let mut ui = picker(&root);
        ui.landing();
        ui.models = super::super::models::Picker::load(Some(root.clone()));
        ui.ask.text = "unchanged".into();
        ui.ask.cursor = ui.ask.text.len();
        ui.key(F(8)).unwrap();
        ui.key(Char('n')).unwrap();
        ui.models.paste("http://127.0.0.1:11434/v1");
        ui.key(BackTab).unwrap();
        ui.models.paste("model-01");
        ui.key(F(9)).unwrap();
        assert_eq!(ui.models.active().unwrap().model, "model-01");
        ui.models = super::super::models::Picker::load(Some(root.clone()));
        assert_eq!(ui.models.active().unwrap().model, "model-01");
        ui.key(F(8)).unwrap();
        ui.key(Char('e')).unwrap();
        ui.key(F(5)).unwrap();
        ui.models.paste("model-02");
        ui.key(F(9)).unwrap();
        assert_eq!(ui.models.active().unwrap().model, "model-02");
        ui.key(F(8)).unwrap();
        ui.key(Delete).unwrap();
        ui.key(Esc).unwrap();
        assert_eq!(ui.models.active().unwrap().model, "model-02");
        ui.key(Delete).unwrap();
        ui.key(Char('y')).unwrap();
        assert!(ui.models.active().is_none() && !ui.models.open());
        ui.key(F(8)).unwrap();
        ui.key(Char('n')).unwrap();
        ui.key(Tab).unwrap();
        ui.models.paste("dummy-token");
        ui.key(F(3)).unwrap();
        ui.key(F(8)).unwrap();
        assert!(!ui.models.open() && !ui.access.can_request_network);
        assert_eq!(ui.ask.text, "unchanged");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn studio_starts_ready_for_a_task_and_opens_the_named_project() {
        let root = crate::demo::create_temp_project("ask").unwrap();
        let project = root.join("mOne");
        let other = root.join("Other");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("Cargo.toml"), "").unwrap();
        fs::create_dir(&other).unwrap();
        let mut ui = picker(&root);
        ui.projects = Projects::read(Some(root.join("prefs")));
        ui.projects.remember(&other, "A").unwrap();
        ui.landing();
        assert!(matches!(ui.page, Page::Ask));
        ui.ask.catalog = Some(Catalog::discover(&root, &ui.projects, None));
        for c in "FPQDH".chars() {
            assert!(ui.key(Char(c)).unwrap().is_none());
        }
        assert_eq!(ui.ask.text, "FPQDH");
        for _ in 0..5 {
            ui.key(Backspace).unwrap();
        }
        let task = "帮我在mOne加个按钮";
        for c in task.chars() {
            ui.key(Char(c)).unwrap();
        }
        ui.key(F(2)).unwrap();
        ui.key(Esc).unwrap();
        ui.key(Tab).unwrap();
        assert!(matches!(ui.page, Page::Start));
        ui.key(Tab).unwrap();
        for (w, h) in [(60, 16), (120, 30), (212, 52)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| ui.draw(f)).unwrap();
            let screen = format!("{}", t.backend());
            assert!(
                screen.contains(task) && screen.contains("mOne") && screen.contains("Tab"),
                "{screen}"
            );
        }
        assert_eq!(ui.ask.draft(&project), task);
        assert!(matches!(ui.key(Enter).unwrap(), Some(Choice::Open(p)) if p==project));
        assert_eq!(ui.projects.items[0].path, other);
        assert!(!project.join(".fon").exists() && !other.join(".fon").exists());
        ui.key(F(3)).unwrap();
        assert!(!ui.access.can_request_network);
        assert_eq!(ui.ask.draft(&project), task);
        ui.key(Esc).unwrap();
        assert!(matches!(ui.key(Enter).unwrap(), Some(Choice::Open(p)) if p==other));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ties_and_unknown_tasks_never_open_the_first_project_silently() {
        let root = crate::demo::create_temp_project("same-name").unwrap();
        let mut ui = picker(&root);
        ui.projects = Projects::read(Some(root.join("prefs")));
        let first = root.join("A/mOne");
        let second = root.join("B/mOne");
        for p in [&second, &first] {
            fs::create_dir_all(p).unwrap();
            ui.projects.remember(p, "A").unwrap();
        }
        ui.landing();
        ui.ask.catalog = Some(Catalog::discover(&root, &ui.projects, None));
        for c in "帮我在ｍＯＮＥ加个按钮".chars() {
            ui.key(Char(c)).unwrap();
        }
        assert_eq!(ui.ask.hits.len(), 2);
        assert!(ui.key(Enter).unwrap().is_none());
        ui.key(Down).unwrap();
        assert!(matches!(ui.key(Enter).unwrap(),Some(Choice::Open(p)) if p==first));
        let mut t = Terminal::new(TestBackend::new(60, 16)).unwrap();
        t.draw(|f| ui.draw(f)).unwrap();
        let hit = ui.mouse(ui.controls.click(Target::Row(1))).unwrap();
        assert!(matches!(ui.key(hit).unwrap(),Some(Choice::Open(p)) if p==second));
        ui.ask
            .paste("\n请保留布局", &root, &ui.projects, &mut ui.notice);
        assert!(ui.key(Enter).unwrap().is_none());
        assert!(ui.ask.draft(&second).ends_with("\n请保留布局"));
        ui.ask.text.clear();
        ui.ask.cursor = 0;
        for c in "完全不相关的需求".chars() {
            ui.key(Char(c)).unwrap();
        }
        assert!(ui.key(Enter).unwrap().is_none());
        assert!(!ui.notice.is_empty());
        assert!(!first.join(".fon").exists() && !second.join(".fon").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_local_siblings_and_keywords_without_visiting_private_or_nested_folders() {
        let root = crate::demo::create_temp_project("discover").unwrap();
        let home = root.join("home");
        let checkout = home.join("Projects/shop");
        let known = root.join("work/notes");
        let sibling = root.join("work/mOne");
        fs::create_dir_all(&known).unwrap();
        for p in [
            &checkout,
            &sibling,
            &root.join("work/.fon"),
            &root.join("work/credentials"),
            &root.join("work/archive/nested"),
            &root.join("work/node_modules"),
        ] {
            fs::create_dir_all(p).unwrap();
            fs::write(p.join("package.json"), "{}").unwrap();
        }
        fs::write(checkout.join("README.zh-CN.md"), "# 结算和包邮门槛").unwrap();
        fs::write(known.join("calendar.js"), "").unwrap();
        fs::write(known.join(".env-private"), "").unwrap();
        let mut history = Projects::read(Some(root.join("prefs")));
        history.remember(&known, "A").unwrap();
        let catalog = Catalog::discover(&root, &history, Some(&home));
        for (query, expected) in [
            ("帮我在mOne加个按钮", &sibling),
            ("M_ONE", &sibling),
            ("调整包邮门槛", &checkout),
            ("update the calendar", &known),
        ] {
            let hits = catalog.rank(query);
            assert_eq!(hits.len(), 3);
            assert_eq!(hits[0].path, *expected);
            assert!(hits[0].reason > hits[1].reason);
        }
        assert_eq!(catalog.rank("private")[0].reason, Reason::Other);
        assert!(lookup::name_only("mOne", &sibling, None));
        assert!(lookup::name_only("Ｍ-ＯＮＥ", &sibling, None));
        assert!(!lookup::name_only("帮我在mOne加个按钮", &sibling, None));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn renamed_project_uses_its_readme_title_and_keeps_the_real_path() {
        let root = crate::demo::create_temp_project("rename").unwrap();
        let project = root.join("Fon OS");
        fs::create_dir(&project).unwrap();
        assert_eq!(lookup::project_label(&project), "Fon OS");
        fs::write(project.join("README.md"), "# mOne\n").unwrap();
        let mut ui = picker(&root);
        ui.projects = Projects::read(Some(root.join("prefs")));
        ui.projects.remember(&project, "A").unwrap();
        let recent = &ui.projects.items[0];
        assert_eq!(recent.label, "mOne");
        assert_eq!(recent.path, project);
        ui.landing();
        ui.ask.catalog = Some(Catalog::discover(&root, &ui.projects, None));
        ui.ask
            .paste("ｍＯｎｅ", &root, &ui.projects, &mut ui.notice);
        assert_eq!(ui.ask.draft(&project), "");
        assert!(matches!(ui.key(Enter).unwrap(), Some(Choice::Open(p)) if p == project));
        ui.ask
            .paste("加个按钮", &root, &ui.projects, &mut ui.notice);
        assert_eq!(ui.ask.draft(&project), "ｍＯｎｅ加个按钮");
        assert_eq!(ui.ask.hits[0].reason, Reason::Title);
        let mut t = Terminal::new(TestBackend::new(100, 28)).unwrap();
        t.draw(|f| ui.draw(f)).unwrap();
        let screen = format!("{}", t.backend());
        assert!(screen.contains("mOne") && screen.contains("Fon OS"));
        assert_eq!(
            ui.ask.catalog.as_ref().unwrap().rank("money")[0].reason,
            Reason::Other
        );
        fs::remove_dir_all(root).unwrap();
    }
}
