mod ask;
pub(super) mod lookup;
pub(super) use lookup::project_label;

use super::{
    actions::{append, cycle},
    health::Health,
    input::{self, Controls, Target},
    language::Picker,
    models, project,
    projects::Projects,
    session, tr,
    view::{ACTIVE, BG, BLUE, DIM, GOLD, INK, MINT, PANEL, at, clip, fill, safe, tail},
};
use crate::{Result, git, sandbox::Policy, settings};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::Stylize,
    text::Line,
    widgets::{Paragraph, Wrap},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Project(usize),
    Browse,
    Paste,
    Demo,
}

const ACTIONS: [Item; 3] = [Item::Browse, Item::Paste, Item::Demo];

enum Page {
    Ask,
    Start,
    Health,
    Folders {
        dir: PathBuf,
        items: Vec<PathBuf>,
        project: Option<PathBuf>,
    },
    Input(String),
    New {
        parent: PathBuf,
        value: String,
    },
    Locate {
        value: String,
        index: usize,
    },
}
enum Choice {
    Open(PathBuf),
    Demo,
    Exit,
}

struct OpenError {
    path: PathBuf,
    message: String,
}

fn containing_project(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|folder| folder.join(".git").exists())
        .map(Path::to_owned)
}

pub(super) fn can_open(path: &Path, guided: bool) -> bool {
    path.join(".git").exists() || (guided && path.is_dir() && containing_project(path).is_none())
}

struct Home {
    models: models::Picker,
    ask: ask::Ask,
    failed: Option<OpenError>,
    controls: Controls,
    language: Picker,
    cwd: PathBuf,
    access: super::Access,
    projects: Projects,
    health: Health,
    page: Page,
    index: usize,
    notice: String,
}

impl Home {
    fn browse_start(&self) -> PathBuf {
        // A desktop shortcut usually starts in the package directory.
        if self.access.guided
            && !self.cwd.join(".git").exists()
            && env::current_exe().is_ok_and(|exe| exe.parent() == Some(&self.cwd))
        {
            if let Some(parent) = self
                .projects
                .items
                .iter()
                .filter_map(|p| p.path.parent())
                .find(|p| p.is_dir())
            {
                return parent.to_owned();
            }
            if let Some(home) = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
            {
                return home;
            }
        }
        self.cwd.clone()
    }

    fn handle_open(&mut self, path: PathBuf, result: Result<bool>) -> bool {
        match result {
            Ok(false) => return true,
            Ok(true) => {
                self.landing();
                self.notice.clear();
            }
            Err(e) => {
                // Keep the picker, cursor and any path draft intact for retry.
                self.failed = Some(OpenError {
                    path,
                    message: e.to_string(),
                });
            }
        }
        false
    }

    fn menu(&self) -> Vec<Item> {
        let mut menu = Vec::new();
        if !self.projects.items.is_empty() {
            menu.push(Item::Project(0));
        }
        menu.extend(ACTIONS);
        for favorite in [true, false] {
            for (i, p) in self.projects.items.iter().enumerate().skip(1) {
                if p.favorite == favorite {
                    menu.push(Item::Project(i));
                }
            }
        }
        menu
    }

    fn start(&mut self) {
        self.index = 0;
        self.page = Page::Start;
    }

    fn landing(&mut self) {
        self.start();
        if self.access.guided {
            self.ask = ask::Ask::default();
            self.page = Page::Ask;
        }
    }

    fn browse(&mut self, dir: PathBuf) -> Result<()> {
        let mut items: Vec<PathBuf> = fs::read_dir(&dir)?
            .flatten()
            .filter(|e| {
                !e.file_name().to_string_lossy().starts_with('.')
                    && e.file_type().is_ok_and(|t| t.is_dir())
            })
            .map(|e| e.path())
            .collect();
        items.sort_by_cached_key(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        });
        self.index = 0;
        let project = containing_project(&dir);
        self.page = Page::Folders {
            dir,
            items,
            project,
        };
        Ok(())
    }

    fn key(&mut self, key: KeyCode) -> Result<Option<Choice>> {
        use KeyCode::*;
        if self.models.open() && key != F(3) {
            if self.models.handle(key) {
                self.notice = if self.models.active().is_some() && self.health.codex.is_none() {
                    tr(
                        "Saved. Install local Codex to use this model.",
                        "已保存。使用自定义模型需要安装本机 Codex CLI。",
                    )
                } else {
                    tr("Model updated. No task sent.", "已更新模型，未发送任务。")
                }
                .into();
            }
            return Ok(None);
        }
        if self.language.handle(key, &mut self.notice) {
            return Ok(None);
        }
        self.notice.clear();
        if let Some(error) = self.failed.take() {
            match input::shortcut(key) {
                Enter => {
                    if self.health.git.is_none() {
                        self.health = Health::detect();
                    }
                    return Ok(Some(Choice::Open(error.path)));
                }
                Esc => (),
                Char('p') => self.page = Page::Input(error.path.to_string_lossy().into_owned()),
                Char('q') => return Ok(Some(Choice::Exit)),
                _ => self.failed = Some(error),
            }
            return Ok(None);
        }
        if let Page::New { parent, value } = &mut self.page {
            match key {
                Esc => {
                    let parent = parent.clone();
                    let selected = self.index;
                    self.browse(parent)?;
                    if let Page::Folders { items, .. } = &self.page {
                        self.index = selected.min(items.len());
                    }
                }
                Backspace => {
                    value.pop();
                }
                Char(c) => append(value, &c.to_string(), 101),
                Enter => {
                    let path = crate::snapshot::create_folder(parent, value)?;
                    self.page = Page::Input(path.to_string_lossy().into_owned());
                    return Ok(Some(Choice::Open(path)));
                }
                _ => (),
            }
            return Ok(None);
        }
        if let Page::Input(value) | Page::Locate { value, .. } = &mut self.page {
            match key {
                Esc => self.start(),
                Backspace => {
                    value.pop();
                }
                Char(c) => append(value, &c.to_string(), 4096),
                Enter => {
                    let text = value.trim().trim_matches(['"', '\'']);
                    if text.is_empty() {
                        return Ok(None);
                    }
                    let path = self.cwd.join(text);
                    if !path.is_dir() {
                        return Err(tr(
                            "Folder not found. Check the path.",
                            "找不到目录，请检查路径。",
                        )
                        .into());
                    }
                    if can_open(&path, self.access.guided) {
                        return Ok(Some(Choice::Open(path)));
                    }
                    if matches!(self.page, Page::Locate { .. }) {
                        return Err(tr(
                            "Select a Git project. Esc cancels.",
                            "请选择 Git 项目目录，或按 Esc 取消。",
                        )
                        .into());
                    }
                    self.browse(path)?;
                }
                _ => (),
            }
            return Ok(None);
        }
        if key == F(3) {
            self.access.lock()?;
            self.models = models::Picker::default();
            self.notice = self.access.label();
            return Ok(None);
        }
        if key == F(8)
            && self.access.can_request_network
            && matches!(self.page, Page::Ask | Page::Start)
        {
            self.models.show();
            return Ok(None);
        }
        if matches!(self.page, Page::Ask) {
            match key {
                Esc if self.ask.empty() => return Ok(Some(Choice::Exit)),
                Esc => self.landing(),
                Tab => self.start(),
                F(1) => self.page = Page::Health,
                Enter if self.ask.empty() && !self.projects.items.is_empty() => {
                    self.start();
                    return self.key(Enter);
                }
                _ => {
                    return Ok(self
                        .ask
                        .key(key, &self.cwd, &self.projects, &mut self.notice)
                        .map(Choice::Open));
                }
            }
            return Ok(None);
        }
        let key = input::shortcut(key);
        if matches!(self.page, Page::Health) {
            match key {
                F(1) | Esc | Enter if self.access.guided => self.page = Page::Ask,
                F(1) | Esc | Enter => self.start(),
                Char('r') => self.health = Health::detect(),
                Char('q') => return Ok(Some(Choice::Exit)),
                _ => (),
            }
            return Ok(None);
        }
        match key {
            Char('q') => return Ok(Some(Choice::Exit)),
            Char('d') => return Ok(Some(Choice::Demo)),
            Char('p') => self.page = Page::Input(String::new()),
            F(1) => self.page = Page::Health,
            Char('h') => {
                let dir = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .ok_or(tr("No home folder", "无法确定用户主目录。"))?;
                self.browse(dir.into())?;
            }
            _ => {
                match &self.page {
                    Page::Start => {
                        let menu = self.menu();
                        let selected = menu[self.index];
                        match (key, selected) {
                            (Tab | Esc, _) if self.access.guided => self.page = Page::Ask,
                            (Esc, _) => return Ok(Some(Choice::Exit)),
                            (Delete, Item::Project(i)) => {
                                self.projects.items.remove(i);
                                self.index = self.index.min(menu.len() - 2);
                                self.projects.write()?;
                                self.notice = tr(
                                    "Forgot this path. Files are unchanged.",
                                    "已移除记录，项目文件保持原样。",
                                )
                                .into();
                            }
                            (Char('f'), Item::Project(i)) => {
                                let p = &mut self.projects.items[i];
                                p.favorite = !p.favorite;
                                let favorite = p.favorite;
                                let path = p.path.clone();
                                let result = self.projects.write();
                                self.index = self
                                    .menu()
                                    .iter()
                                    .position(|item| match item {
                                        Item::Project(j) => self.projects.items[*j].path == path,
                                        _ => false,
                                    })
                                    .unwrap_or(0);
                                result?;
                                self.notice = if favorite {
                                    tr("Added to favorites.", "已收藏。")
                                } else {
                                    tr("Removed from favorites.", "已取消收藏。")
                                }
                                .into();
                            }
                            (Enter, Item::Browse) => {
                                self.browse(self.browse_start())?;
                                if let (true, Page::Folders { items, .. }, Some(recent)) =
                                    (self.access.guided, &self.page, self.projects.items.first())
                                {
                                    if let Some(i) = items.iter().position(|p| p == &recent.path) {
                                        self.index = i + 1;
                                    }
                                }
                            }
                            (Enter, Item::Paste) => self.page = Page::Input(String::new()),
                            (Enter, Item::Demo) => return Ok(Some(Choice::Demo)),
                            (Enter, Item::Project(i)) => {
                                let path = self.projects.items[i].path.clone();
                                if !can_open(&path, self.access.guided) {
                                    self.page = Page::Locate {
                                        value: String::new(),
                                        index: i,
                                    };
                                    self.notice = tr(
                                        "Project missing. Enter updates this path. Esc cancels.",
                                        "找不到原项目。回车更新路径，按 Esc 取消。",
                                    )
                                    .into();
                                } else {
                                    return Ok(Some(Choice::Open(path)));
                                }
                            }
                            _ => cycle(&mut self.index, menu.len(), key),
                        }
                    }
                    Page::Folders {
                        dir,
                        items,
                        project,
                    } => match key {
                        Char('n') if self.access.guided && project.is_none() => {
                            self.page = Page::New {
                                parent: dir.clone(),
                                value: String::new(),
                            };
                        }
                        Esc => self.start(),
                        Left | Backspace => {
                            if let Some(parent) = dir.parent() {
                                let from = dir.clone();
                                self.browse(parent.to_path_buf())?;
                                if let Page::Folders { items, .. } = &self.page {
                                    self.index =
                                        items.iter().position(|p| p == &from).map_or(0, |i| i + 1);
                                }
                            } else {
                                self.start()
                            }
                        }
                        Enter | Right => {
                            if self.index == 0 {
                                if let Some(root) = project {
                                    return Ok(Some(Choice::Open(root.clone())));
                                }
                                if self.access.guided && key == Enter {
                                    return Ok(Some(Choice::Open(dir.clone())));
                                }
                                let path = dir.clone();
                                self.browse(path)?;
                                if !self.access.guided
                                    && matches!(self.page, Page::Folders { project: None, .. })
                                {
                                    self.notice=tr("No Git project here. Select a Git folder or go up (←).","这里没有 Git 项目。请选带 Git 标记的目录，或按 ← 返回上级。").into();
                                }
                                return Ok(None);
                            }
                            let path = items[self.index - 1].clone();
                            if key == Enter
                                && (path.join(".git").exists()
                                    || (self.access.guided && path.join(".fon/tasks").is_dir()))
                            {
                                return Ok(Some(Choice::Open(path)));
                            }
                            self.browse(path)?
                        }
                        _ => cycle(&mut self.index, items.len() + 1, key),
                    },
                    Page::Input(_)
                    | Page::Locate { .. }
                    | Page::New { .. }
                    | Page::Health
                    | Page::Ask => {
                        unreachable!()
                    }
                }
            }
        }
        Ok(None)
    }

    fn hub(&mut self, f: &mut Frame, size: Rect) {
        use KeyCode::*;
        let (w, h) = (size.width, size.height);
        let wide = w >= 96 && h >= 20;
        let menu = self.menu();
        let pad = if wide { 3 } else { 2 };
        super::view::studio_header(
            f,
            &mut self.controls,
            tr("Projects", "我的项目"),
            self.access.can_request_network,
        );
        let side = if wide { (w / 5 * 2).min(58) } else { w };
        let panel = Rect::new(0, 3, side, h - 6);
        if wide {
            fill(f, panel, PANEL);
        }
        let col = panel.inner(Margin::new(pad, 0));
        at(
            f,
            col,
            0,
            Line::from(tr("  Open or continue", "  打开或继续")).fg(DIM),
        );
        let gap = if h >= 36 {
            3
        } else if h >= 23 {
            2
        } else {
            1
        };
        let slots = ((col.height - 2) / gap).max(1) as usize;
        let start = (self.index + 1).saturating_sub(slots);
        for (i, item) in menu.iter().enumerate().skip(start).take(slots) {
            let (title, hint) = match item {
                Item::Browse => (tr("＋ Open project", "＋ 打开项目").to_owned(), "›"),
                Item::Paste => (tr("Paste path", "粘贴路径").to_owned(), "P"),
                Item::Demo => (tr("Try offline demo", "体验离线任务").to_owned(), "D"),
                Item::Project(n) => {
                    let p = &self.projects.items[*n];
                    let prefix = if *n == 0 {
                        tr("Continue  ", "继续  ")
                    } else {
                        ""
                    };
                    let name = &p.label;
                    (
                        format!("{prefix}{name}"),
                        if p.favorite { "★" } else { "☆" },
                    )
                }
            };
            let y = col.y + 2 + (i - start) as u16 * gap;
            let rect = Rect::new(col.x, y, col.width, 1);
            let active = i == self.index;
            if active {
                fill(f, rect, ACTIVE);
            }
            let color = if active { MINT } else { INK };
            at(
                f,
                rect,
                0,
                Line::from(format!(
                    "{} {}",
                    if active { "▌" } else { " " },
                    clip(&title, col.width as usize - 6)
                ))
                .fg(color)
                .bold(),
            );
            at(
                f,
                rect,
                0,
                Line::from(format!("{hint} "))
                    .right_aligned()
                    .fg(if hint == "★" { GOLD } else { color }),
            );
            self.controls.add(rect, Target::Row(i));
            if matches!(item, Item::Project(_)) {
                self.controls
                    .add(Rect::new(rect.right() - 3, y, 3, 1), Target::Favorite(i));
            }
        }
        if wide {
            let detail =
                Rect::new(side, 3, w - side, h - 6).inner(Margin::new((w / 28).clamp(3, 9), 0));
            let y = (detail.height - 5) / 2;
            let (title, subtitle, action) = match menu[self.index] {
                Item::Project(n) => {
                    let path = &self.projects.items[n].path;
                    (
                        self.projects.items[n].label.clone(),
                        safe(&path.to_string_lossy()),
                        tr("Continue project", "继续项目"),
                    )
                }
                Item::Demo => (
                    tr("Free shipping from 50", "订单满 50 元包邮").into(),
                    tr(
                        "Local simulation in a temporary project. No account needed.",
                        "在临时项目里模拟一次修改，无需账号。",
                    )
                    .into(),
                    tr("Try it", "开始体验"),
                ),
                Item::Browse => (
                    tr("Open a project", "打开项目").into(),
                    tr("Choose a trusted project folder.", "选择可信的项目文件夹。").into(),
                    tr("Browse", "浏览文件夹"),
                ),
                Item::Paste => (
                    tr("Open by path", "通过路径打开").into(),
                    tr(
                        "Use the project's local folder path.",
                        "使用项目在本机的文件夹路径。",
                    )
                    .into(),
                    tr("Enter path", "输入路径"),
                ),
            };
            at(
                f,
                detail,
                y + 1,
                Line::from(clip(&title, detail.width as usize))
                    .fg(INK)
                    .bold(),
            );
            at(
                f,
                detail,
                y + 2,
                Line::from(tail(&subtitle, detail.width as usize)).fg(DIM),
            );
            let cta = format!("  {action}  →  ");
            let button = Rect::new(
                detail.x,
                detail.y + y + 4,
                Line::from(cta.clone()).width() as u16,
                1,
            );
            at(f, button, 0, Line::from(cta).fg(BG).bg(MINT).bold());
            self.controls.add(button, Target::Key(Enter));
        }
        let info = Rect::new(pad, h - 3, w - 2 * pad, 1);
        if !self.notice.is_empty() {
            at(f, info, 0, Line::from(safe(&self.notice)).fg(GOLD));
        } else if !self.ask.empty() {
            at(
                f,
                info,
                0,
                Line::from(tr(
                    "Your draft will open with the project.",
                    "打开项目时会带上刚才的需求。",
                ))
                .fg(MINT),
            );
        } else if let Item::Project(n) = menu[self.index] {
            let path = safe(&self.projects.items[n].path.to_string_lossy());
            at(
                f,
                info,
                0,
                Line::from(if wide {
                    tr(
                        "F Pin or unpin    Del Forget path",
                        "F 收藏或取消    Del 移除记录",
                    )
                    .into()
                } else {
                    tail(&path, info.width as usize)
                })
                .fg(DIM),
            );
        }
        let bar = Rect::new(0, h - 2, w, 2);
        fill(f, bar, PANEL);
        let line = bar.inner(Margin::new(pad, 0));
        at(f, line, 0, self.health.summary());
        self.controls
            .add(Rect::new(line.x, line.y, line.width, 1), Target::Key(F(1)));
        self.controls.actions(
            f,
            Rect::new(line.x, h - 1, line.width, 1),
            &[
                (Enter, tr("Enter Open", "回车 打开")),
                (Tab, tr("Tab Task", "Tab 说需求")),
                (Char('h'), tr("H Home folder", "H 用户目录")),
                (Char('q'), tr("Q Quit", "Q 退出")),
            ],
        );
    }

    fn draw(&mut self, f: &mut Frame) {
        use KeyCode::*;
        self.controls.clear();
        let size = f.area();
        fill(f, size, BG);
        if size.width < 60 || size.height < 16 {
            at(
                f,
                size,
                0,
                Line::from(tr(
                    "Resize to 60×16. Q exits.",
                    "请放大到 60×16，按 Q 退出。",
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
        if let Some(error) = &self.failed {
            let inner = size.inner(Margin::new(3, 1));
            at(
                f,
                inner,
                1,
                Line::from(tr("Could not open project", "未能打开项目"))
                    .fg(GOLD)
                    .bold(),
            );
            at(
                f,
                inner,
                3,
                Line::from(tail(
                    &safe(&error.path.to_string_lossy()),
                    inner.width as usize,
                ))
                .fg(BLUE),
            );
            f.render_widget(
                Paragraph::new(safe(&error.message))
                    .wrap(Wrap { trim: true })
                    .fg(INK),
                Rect::new(inner.x, inner.y + 5, inner.width, inner.height - 8),
            );
            self.controls.buttons(
                f,
                Rect::new(inner.x, inner.bottom() - 2, inner.width, 1),
                &[
                    (Enter, tr("Enter Retry", "回车 重试")),
                    (Esc, tr("Esc Back", "Esc 返回")),
                    (Char('p'), tr("P Edit path", "P 修改路径")),
                ],
            );
            return;
        }
        if matches!(self.page, Page::Ask) {
            self.ask.draw(
                f,
                &mut self.controls,
                self.projects.items.first(),
                self.access.can_request_network,
                self.models
                    .active()
                    .map(|p| p.model.as_str())
                    .unwrap_or_else(|| {
                        if self.health.codex.is_some() {
                            "ChatGPT"
                        } else if self.health.isolated {
                            "Codex · API"
                        } else {
                            tr("Codex not found", "未找到 Codex")
                        }
                    }),
                &self.notice,
            );
            return;
        }
        if self.access.guided && matches!(self.page, Page::Start) {
            self.hub(f, size);
            return;
        }
        let area = size;
        let w = area.width;
        let h = area.height;
        let inside = area.inner(Margin::new(2, 0));
        let width = inside.width as usize;
        let banner = Rect::new(area.x, area.y, w, 3);
        fill(f, banner, PANEL);
        at(
            f,
            inside,
            1,
            Line::from(vec![
                " mOne ".bg(MINT).fg(BG).bold(),
                match self.access.commands {
                    _ if self.access.can_request_network => tr("   /   Studio", "   /   工作台"),
                    Policy::Host => tr("   /   Home", "   /   首页"),
                    Policy::Sandbox(_) => tr("   /   Sandbox", "   /   离线沙箱"),
                }
                .fg(INK)
                .bold(),
                if width >= 58 {
                    format!("    v{}", env!("CARGO_PKG_VERSION")).fg(DIM)
                } else {
                    "".into()
                },
            ]),
        );
        let language = super::view::language_hint();
        let button = language.width() as u16;
        at(f, inside, 1, language);
        self.controls.add(
            Rect::new(inside.right() - button, inside.y + 1, button, 1),
            Target::Key(F(2)),
        );
        let menu = self.menu();
        let mut row = |i: usize, y: u16, label: &str, hint: &str, pin: bool| {
            let on = self.index == i;
            let line = Rect::new(inside.x, inside.y + y, inside.width, 1);
            self.controls.add(line, Target::Row(i));
            if on {
                fill(f, line, ACTIVE);
            }
            let reserve = Line::from(hint).width() + 5;
            at(
                f,
                line,
                0,
                Line::from(vec![
                    if on { "▌ ".fg(MINT) } else { "  ".fg(DIM) },
                    clip(label, width.saturating_sub(reserve))
                        .fg(if on { MINT } else { INK })
                        .bold(),
                ]),
            );
            at(
                f,
                line,
                0,
                Line::from(format!("{hint} "))
                    .fg(if on { MINT } else { DIM })
                    .right_aligned(),
            );
            if pin {
                let w = reserve as u16 - 3;
                self.controls.add(
                    Rect::new(line.right() - w, line.y, w, 1),
                    Target::Favorite(i),
                );
            }
        };
        let footer: &[(KeyCode, &str)] = match &self.page {
            Page::Ask => unreachable!(),
            Page::Health => {
                self.health.draw(f, inside);
                &[
                    (Esc, tr("Esc Home", "Esc 首页")),
                    (Char('r'), tr("R Recheck", "R 重新检测")),
                ]
            }
            Page::Start => {
                let has_last = !self.projects.items.is_empty();
                let spacing = if h >= 22 { 2 } else { 1 };
                let top = 6;
                let fixed = ACTIONS.len() + usize::from(has_last);
                let heading = top + fixed as u16 * spacing;
                let slots = h.saturating_sub(heading + 4) as usize;
                let offset = (self.index + 1).saturating_sub(fixed + slots);
                for (i, item) in menu.iter().enumerate() {
                    let y = if i < fixed {
                        top + i as u16 * spacing
                    } else if (fixed + offset..fixed + offset + slots).contains(&i) {
                        heading + 1 + (i - fixed - offset) as u16
                    } else {
                        continue;
                    };
                    match item {
                        Item::Browse => row(
                            i,
                            y,
                            tr("Open a project", "打开本地项目"),
                            tr("Browse folders", "浏览文件夹"),
                            false,
                        ),
                        Item::Paste => {
                            row(i, y, tr("Paste a folder path", "粘贴项目路径"), "P", false)
                        }
                        Item::Demo => row(
                            i,
                            y,
                            tr("Try the shipping demo", "体验包邮演示"),
                            tr("D · No AI account", "D · 无需 AI 账号"),
                            false,
                        ),
                        Item::Project(n) => {
                            let p = &self.projects.items[*n];
                            let hint = if p.favorite {
                                tr("★ Unpin", "★ 取消收藏")
                            } else {
                                tr("☆ Pin", "☆ 收藏")
                            };
                            let label = if *n == 0 {
                                tr("Continue  ", "继续  ")
                            } else {
                                ""
                            };
                            let copy = if p.selected.is_empty() {
                                String::new()
                            } else {
                                format!("[{}]  ", clip(&p.selected, 12))
                            };
                            let available = width.saturating_sub(
                                Line::from(format!("{label}{copy}{hint}")).width() + 5,
                            );
                            let path = tail(&safe(&p.path.to_string_lossy()), available);
                            row(i, y, &format!("{label}{copy}{path}"), hint, true);
                        }
                    }
                }
                at(
                    f,
                    inside,
                    3,
                    Line::from(match self.access.commands {
                        _ if self.access.can_request_network => tr(
                            "Ask before going online. F3 Lock offline until exit",
                            "每次联网需确认。按 F3 锁定离线，退出前有效。",
                        )
                        .into(),
                        Policy::Host => tr(
                            "Trusted projects only. F3  Enable offline sandbox",
                            "仅打开可信项目。按 F3 开启本次会话的离线沙箱。",
                        )
                        .into(),
                        Policy::Sandbox(_) => self.access.label(),
                    })
                    .fg(DIM),
                );
                at(f, inside, 4, self.health.summary());
                self.controls.add(
                    Rect::new(inside.x, inside.y + 4, inside.width, 1),
                    Target::Key(F(1)),
                );
                if self.access.commands == Policy::Host || self.access.can_request_network {
                    self.controls.add(
                        Rect::new(inside.x, inside.y + 3, inside.width, 1),
                        Target::Key(F(3)),
                    );
                }
                if has_last {
                    let header = tr(
                        "FAVORITES & RECENT   F Pin / unpin   Del Forget",
                        "收藏与最近   ·   F 收藏或取消   Del 移除记录",
                    );
                    at(f, inside, heading, Line::from(header).fg(BLUE).bold());
                    if menu.len() == fixed {
                        at(
                            f,
                            inside,
                            heading + 1,
                            Line::from(tr(
                                "  Last project is shown above.",
                                "  上次的项目可在上方直接继续。",
                            ))
                            .fg(DIM),
                        );
                    }
                } else {
                    at(
                        f,
                        inside,
                        heading,
                        Line::from(tr("FIRST PROJECT", "第一次用自己的项目"))
                            .fg(BLUE)
                            .bold(),
                    );
                    at(
                        f,
                        inside,
                        heading + 1,
                        Line::from(tr(
                            "  F4 + Enter  Make a copy    F7  Start an assistant",
                            "  F4 + 回车  创建副本       F7  启动编程助手",
                        ))
                        .fg(INK),
                    );
                    if heading + 2 < h - 3 {
                        at(
                            f,
                            inside,
                            heading + 2,
                            Line::from(tr(
                                "  F5          Save progress  F6  Load a new copy",
                                "  F5         保存进度       F6  读档到新副本",
                            ))
                            .fg(INK),
                        );
                    }
                }
                &[
                    (Enter, tr("Enter Open", "回车 打开")),
                    (Char('h'), tr("H Home folder", "H 用户目录")),
                    (Char('q'), tr("Q Quit", "Q 退出")),
                    (F(3), tr("F3 Offline", "F3 仅离线")),
                ]
            }
            Page::Folders {
                dir,
                items,
                project,
            } => {
                let slots = (h - 8) as usize;
                let start = (self.index + 1).saturating_sub(slots);
                for i in (start..=items.len()).take(slots) {
                    let y = 5 + (i - start) as u16;
                    if i == 0 {
                        match project {
                            Some(p) if p == dir => {
                                row(i, y, tr("Open this project", "打开当前项目"), "Git", false)
                            }
                            Some(p) => row(
                                i,
                                y,
                                &format!(
                                    "{}  {}",
                                    tr("Open parent project", "打开所属项目"),
                                    tail(&safe(&p.to_string_lossy()), width.saturating_sub(30))
                                ),
                                "Git",
                                false,
                            ),
                            None if self.access.guided => row(
                                i,
                                y,
                                tr("Use this folder", "用当前文件夹开始"),
                                tr("Local snapshot", "本地快照"),
                                false,
                            ),
                            None => row(
                                i,
                                y,
                                tr("No Git project in this folder", "此目录不是 Git 项目"),
                                tr("Refresh", "刷新"),
                                false,
                            ),
                        }
                    } else {
                        let p = &items[i - 1];
                        let name = safe(&p.file_name().unwrap_or_default().to_string_lossy());
                        row(
                            i,
                            y,
                            &name,
                            if p.join(".git").exists() {
                                "Git"
                            } else if self.access.guided && p.join(".fon/tasks").is_dir() {
                                "mOne"
                            } else {
                                "›"
                            },
                            false,
                        );
                    }
                }
                at(
                    f,
                    inside,
                    3,
                    Line::from(tail(&safe(&dir.to_string_lossy()), width)).fg(BLUE),
                );
                if self.access.guided && project.is_none() {
                    &[
                        (Enter, tr("Enter Open", "回车 打开")),
                        (Char('n'), tr("N New project", "N 新建项目")),
                        (Left, tr("← Up", "← 上级")),
                        (Esc, tr("Esc Back", "Esc 返回")),
                    ]
                } else {
                    &[
                        (Enter, tr("Enter Open", "回车 打开")),
                        (Left, tr("← Parent", "← 上级")),
                        (Char('p'), tr("P Path", "P 路径")),
                        (Esc, tr("Esc Back", "Esc 返回")),
                    ]
                }
            }
            Page::New { parent, value } => {
                at(
                    f,
                    inside,
                    3,
                    Line::from(tail(&safe(&parent.to_string_lossy()), width)).fg(BLUE),
                );
                at(
                    f,
                    inside,
                    5,
                    Line::from(tr("Name your new project", "给新项目起个名字")).bold(),
                );
                at(
                    f,
                    inside,
                    7,
                    Line::from(format!("› {}_", tail(value, width - 4))).fg(MINT),
                );
                at(
                    f,
                    inside,
                    9,
                    Line::from(tr(
                        "Create an empty folder here. No Git setup needed.",
                        "在上方目录新建空文件夹，无需初始化 Git。",
                    ))
                    .fg(DIM),
                );
                &[
                    (Enter, tr("Enter Create and open", "回车 创建并打开")),
                    (Esc, tr("Esc Cancel", "Esc 取消")),
                ]
            }
            Page::Input(value) | Page::Locate { value, .. } => {
                let locating = matches!(self.page, Page::Locate { .. });
                if let Page::Locate { index, .. } = self.page {
                    let old = &self.projects.items[index].path;
                    at(
                        f,
                        inside,
                        3,
                        Line::from(tail(&safe(&old.to_string_lossy()), width)).fg(GOLD),
                    );
                }
                at(
                    f,
                    inside,
                    5,
                    Line::from(if locating {
                        tr(
                            "Paste the new location of this project",
                            "请粘贴上方项目移动后的位置",
                        )
                    } else {
                        tr(
                            "Paste the project folder path",
                            "请输入或粘贴项目文件夹路径",
                        )
                    })
                    .bold(),
                );
                at(
                    f,
                    inside,
                    7,
                    Line::from(format!("› {}_", tail(value, width - 4))).fg(MINT),
                );
                at(
                    f,
                    inside,
                    9,
                    Line::from(if self.access.guided {
                        tr(
                            "Choose a trusted local folder. No commits needed.",
                            "选择可信的本地文件夹即可，空目录也可以。",
                        )
                    } else {
                        tr(
                            "A local Git repository with at least one commit.",
                            "请使用至少有一次提交的本地 Git 项目。",
                        )
                    })
                    .fg(DIM),
                );
                if locating {
                    &[
                        (Enter, tr("Enter Update path", "回车 更新路径")),
                        (Esc, tr("Esc Cancel", "Esc 取消")),
                    ]
                } else {
                    &[
                        (Enter, tr("Enter Open", "回车 打开")),
                        (Esc, tr("Esc Cancel", "Esc 取消")),
                    ]
                }
            }
        };
        let hint = if self.notice.is_empty() {
            match self.page {
                Page::Folders { project: None, .. } if self.access.guided => tr(
                    "Choose a folder. mOne keeps local copies in .fon.",
                    "选择项目文件夹。副本和存档会保存在 .fon 里。",
                ),
                Page::New { .. } => tr(
                    "Existing folders are never replaced.",
                    "不会覆盖已有文件夹。",
                ),
                Page::Folders { project: None, .. } => tr(
                    "Select a Git folder. Use ← to go up.",
                    "请选择带 Git 标记的目录，按 ← 返回上级。",
                ),
                Page::Health => tr(
                    "R rechecks installed tools. Esc returns home.",
                    "按 R 重新检测工具，按 Esc 返回首页。",
                ),
                Page::Input(_) => tr(
                    "Enter opens the folder. Esc cancels.",
                    "按回车打开目录，按 Esc 取消输入。",
                ),
                Page::Locate { .. } => tr(
                    "Keep the favorite and last copy at the new path.",
                    "将保留收藏状态和上次选中的副本。",
                ),
                _ => tr(
                    "Click a row or use ↑ ↓ and Enter.",
                    "单击选项即可打开，也可以用方向键选择后按回车。",
                ),
            }
        } else {
            &self.notice
        };
        at(
            f,
            inside,
            h - 3,
            Line::from(clip(&safe(hint), width)).fg(if self.notice.is_empty() {
                DIM
            } else {
                GOLD
            }),
        );
        fill(f, Rect::new(area.x, area.y + h - 1, w, 1), PANEL);
        self.controls.buttons(
            f,
            Rect::new(inside.x, inside.y + h - 1, inside.width, 1),
            footer,
        );
    }

    fn mouse(&mut self, mouse: event::MouseEvent) -> Option<KeyCode> {
        if self.models.open() {
            return self.models.mouse(self.controls.hit(mouse)?);
        }
        if self.language.open() {
            return self.language.mouse(self.controls.hit(mouse)?);
        }
        match self.controls.hit(mouse)? {
            Target::Key(key) => Some(key),
            Target::Favorite(i) => {
                self.index = i;
                Some(KeyCode::Char('f'))
            }
            Target::Row(i) => {
                if matches!(self.page, Page::Ask) {
                    self.ask.select(i);
                } else {
                    self.index = i;
                }
                Some(KeyCode::Enter)
            }
            _ => None,
        }
    }

    fn choose(&mut self) -> Result<Choice> {
        session(|terminal| {
            loop {
                self.models.poll();
                let size = terminal.draw(|f| self.draw(f))?.area;
                let small = size.width < 60 || size.height < 16;
                if self.models.waiting() && !event::poll(std::time::Duration::from_millis(60))? {
                    continue;
                }
                let event = match event::read()? {
                    Event::Mouse(mouse) if !small => match self.mouse(mouse) {
                        Some(code) => Event::Key(input::key_event(code)),
                        None => continue,
                    },
                    other => other,
                };
                match event {
                    Event::Key(k)
                        if k.kind != KeyEventKind::Release
                            && !(k.kind == KeyEventKind::Repeat
                                && !matches!(
                                    k.code,
                                    KeyCode::Up
                                        | KeyCode::Down
                                        | KeyCode::Left
                                        | KeyCode::Right
                                        | KeyCode::Backspace
                                )) =>
                    {
                        if small && self.language.open() && k.code == KeyCode::Esc {
                            self.language.handle(k.code, &mut self.notice);
                            continue;
                        }
                        if (k.code == KeyCode::Char('c')
                            && k.modifiers.contains(KeyModifiers::CONTROL))
                            || (small && matches!(k.code, KeyCode::Char('q' | 'Q') | KeyCode::Esc))
                        {
                            return Ok(Choice::Exit);
                        }
                        if small
                            || k.modifiers.intersects(
                                KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                            )
                        {
                            continue;
                        }
                        if matches!(self.page, Page::Ask)
                            && self.failed.is_none()
                            && !self.models.open()
                            && !self.language.open()
                            && k.code == KeyCode::Enter
                            && k.modifiers.contains(KeyModifiers::SHIFT)
                        {
                            self.ask
                                .paste("\n", &self.cwd, &self.projects, &mut self.notice);
                            continue;
                        }
                        match self.key(k.code) {
                            Ok(Some(c)) => return Ok(c),
                            Err(e) => self.notice = e.to_string(),
                            _ => (),
                        }
                    }
                    Event::Paste(text)
                        if !small && !self.language.open() && self.failed.is_none() =>
                    {
                        if self.models.open() {
                            self.models.paste(&text);
                            continue;
                        }
                        if matches!(self.page, Page::Ask) {
                            self.ask
                                .paste(&text, &self.cwd, &self.projects, &mut self.notice);
                            continue;
                        }
                        if !matches!(
                            self.page,
                            Page::Input(_) | Page::Locate { .. } | Page::New { .. }
                        ) {
                            self.page = Page::Input(String::new());
                        }
                        if let Page::New { value, .. } = &mut self.page {
                            append(value, &text, 101)
                        } else if let Page::Input(value) | Page::Locate { value, .. } =
                            &mut self.page
                        {
                            append(value, &text, 4096);
                        }
                    }
                    _ => (),
                }
            }
        })
    }
}

pub fn home(cwd: &Path, folder: Option<&str>, access: impl Into<super::Access>) -> Result<()> {
    let mut ui = Home {
        models: models::Picker::load(settings::state_dir()),
        ask: ask::Ask::default(),
        failed: None,
        controls: Controls::default(),
        language: Picker::default(),
        cwd: cwd.to_owned(),
        access: access.into(),
        projects: Projects::read(settings::state_dir()),
        health: Health::detect(),
        page: Page::Start,
        index: 0,
        notice: String::new(),
    };
    ui.landing();
    let mut next = folder.map(|s| Choice::Open(cwd.join(s)));
    if let Some(Choice::Open(path)) = &next {
        ui.page = Page::Input(path.to_string_lossy().into_owned());
        if path.is_dir() && !can_open(path, ui.access.guided) {
            match ui.browse(path.clone()) {
                Ok(()) => next = None,
                Err(err) => {
                    ui.notice = err.to_string();
                    next = None;
                }
            }
        }
    }
    loop {
        let choice = if let Some(c) = next.take() {
            c
        } else {
            ui.choose()?
        };
        let attempted = match &choice {
            Choice::Open(p) => Some(p.clone()),
            _ => None,
        };
        let mut unsent = None;
        let result = match choice {
            Choice::Exit => return Ok(()),
            Choice::Demo if ui.access.guided => super::studio::demo(&mut ui.access),
            Choice::Demo => project(cwd, true, &[], Some(&mut ui.projects), &mut ui.access),
            Choice::Open(path) => (|| {
                if !ui.access.guided && path.join(".git").exists() && ui.health.git.is_some() {
                    git::head(&path)?;
                }
                if let Page::Locate { index, .. } = ui.page {
                    ui.projects.relocate(index, &path)?;
                    ui.page = Page::Input(path.to_string_lossy().into_owned());
                }
                if ui.access.guided {
                    use super::studio::Return;
                    let draft = ui.ask.draft(&path);
                    match super::studio::open(
                        &path,
                        &mut ui.projects,
                        &mut ui.access,
                        &mut ui.models,
                        false,
                        draft,
                    )? {
                        Return::Quit => Ok(false),
                        Return::Home => Ok(true),
                        Return::Unsent(task) => {
                            unsent = Some(task);
                            Ok(true)
                        }
                    }
                } else {
                    project(&path, false, &[], Some(&mut ui.projects), &mut ui.access)
                }
            })(),
        };
        if let Some(path) = attempted {
            if ui.handle_open(path, result) {
                return Ok(());
            }
            if let Some(task) = unsent {
                ui.ask.paste(&task, &ui.cwd, &ui.projects, &mut ui.notice);
            }
            continue;
        }
        ui.landing();
        match result {
            Ok(false) => return Ok(()),
            Ok(true) => ui.notice.clear(),
            Err(e) => ui.notice = e.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    pub(super) fn picker(cwd: &Path) -> Home {
        Home {
            models: models::Picker::default(),
            ask: ask::Ask::default(),
            failed: None,
            controls: Controls::default(),
            language: Picker::default(),
            cwd: cwd.to_owned(),
            access: super::super::Access::studio(Policy::Host).unwrap(),
            projects: Projects::default(),
            health: Health {
                git: Some("git".into()),
                ..Health::default()
            },
            page: Page::Start,
            index: 0,
            notice: String::new(),
        }
    }

    #[test]
    fn enter_offers_plain_directories_and_the_containing_project() {
        let root = crate::demo::create_temp_project("picker").unwrap();
        let repo = root.join("工程");
        let child = repo.join("src");
        fs::create_dir_all(&child).unwrap();
        fs::create_dir(repo.join(".git")).unwrap();
        let mut ui = picker(&root);
        let mut term = Terminal::new(TestBackend::new(210, 51)).unwrap();
        term.draw(|f| ui.draw(f)).unwrap();
        let screen = format!("{}", term.backend());
        assert!(!screen.contains(tr("Describe task", "说出需求")));
        assert!(!screen.contains(tr("Work in a copy.", "自动准备副本和存档")));
        ui.key(KeyCode::Enter).unwrap();
        assert!(matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(p)) if p==root));
        assert!(matches!(&ui.page,Page::Folders{dir,..} if dir==&root));
        ui.key(KeyCode::Down).unwrap();
        ui.key(KeyCode::Right).unwrap();
        ui.key(KeyCode::Down).unwrap();
        ui.key(KeyCode::Enter).unwrap();
        assert!(matches!(&ui.page,Page::Folders{dir,..} if dir==&child));
        // Read the completed frame. TestBackend's incremental display may
        // retain previous symbols under the trailing cell of a wide glyph.
        let frame = term.draw(|f| ui.draw(f)).unwrap();
        let row: String = (0..frame.area.width)
            .map(|x| frame.buffer[(x, 5)].symbol())
            .collect::<String>()
            .replace(' ', "");
        assert!(
            row.contains(tr("Openparentproject", "打开所属项目")),
            "{row}"
        );
        let key = ui.mouse(ui.controls.click(Target::Row(0))).unwrap();
        assert!(matches!(ui.key(key).unwrap(),Some(Choice::Open(p)) if p==repo));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn create_or_resume_a_project_without_git_setup() {
        let root = crate::demo::create_temp_project("picker-new").unwrap();
        let mut ui = picker(&root);
        ui.browse(root.clone()).unwrap();
        let mut term = Terminal::new(TestBackend::new(60, 16)).unwrap();
        term.draw(|f| ui.draw(f)).unwrap();
        let key = ui
            .mouse(ui.controls.click(Target::Key(KeyCode::Char('n'))))
            .unwrap();
        ui.key(key).unwrap();
        for c in "../sibling".chars() {
            ui.key(KeyCode::Char(c)).unwrap();
        }
        assert!(ui.key(KeyCode::Enter).is_err());
        ui.key(KeyCode::Esc).unwrap();
        ui.key(KeyCode::Char('N')).unwrap();
        for c in "我的 mOne QPD".chars() {
            ui.key(KeyCode::Char(c)).unwrap();
        }
        let Some(Choice::Open(project)) = ui.key(KeyCode::Enter).unwrap() else {
            panic!()
        };
        assert_eq!(project, root.join("我的 mOne QPD"));
        assert!(!project.join(".git").exists());
        assert!(crate::snapshot::create_folder(&root, "我的 mOne QPD").is_err());
        ui.projects = Projects::read(Some(root.join("prefs")));
        ui.projects.remember(&project, "").unwrap();
        ui.start();
        assert!(matches!(ui.key(KeyCode::Enter).unwrap(), Some(Choice::Open(p)) if p==project));
        crate::workspace::ensure_storage(&project).unwrap();
        ui.projects.remember(&project, "A").unwrap();
        ui.start();
        assert!(matches!(ui.key(KeyCode::Enter).unwrap(), Some(Choice::Open(p)) if p==project));
        ui.start();
        ui.key(KeyCode::Char('P')).unwrap();
        for c in "我的 mOne QPD".chars() {
            ui.key(KeyCode::Char(c)).unwrap();
        }
        assert!(matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(p)) if p==project));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_open_retries_same_project_and_escape_keeps_selection_and_draft() {
        let root = crate::demo::create_temp_project("retry").unwrap();
        let repo = root.join("test project");
        fs::create_dir(&repo).unwrap();
        git::output(git::command(&repo).args(["init", "-q"])).unwrap();
        let mut ui = picker(&root);
        ui.browse(root.clone()).unwrap();
        ui.key(KeyCode::Down).unwrap();
        let selected = ui.index;
        let mut term = Terminal::new(TestBackend::new(60, 16)).unwrap();
        for _ in 0..2 {
            let Some(Choice::Open(path)) = ui.key(KeyCode::Enter).unwrap() else {
                panic!("expected open")
            };
            assert_eq!(path, repo);
            let error = git::head(&path).unwrap_err();
            assert!(!ui.handle_open(path, Err(error)));
            term.draw(|f| ui.draw(f)).unwrap();
            assert!(
                format!("{}", term.backend())
                    .contains(tr("Could not open project", "未能打开项目"))
            );
        }
        let back = ui
            .mouse(ui.controls.click(Target::Key(KeyCode::Esc)))
            .unwrap();
        ui.key(back).unwrap();
        assert_eq!(ui.index, selected);
        assert!(matches!(&ui.page,Page::Folders{dir,..} if dir==&root));
        ui.page = Page::Input("test project".into());
        let error = git::head(&repo).unwrap_err();
        ui.handle_open(repo.clone(), Err(error));
        ui.key(KeyCode::Esc).unwrap();
        assert!(matches!(&ui.page,Page::Input(s) if s=="test project"));
        assert!(!repo.join(".fon").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn studio_home_uses_resized_terminal_and_rebuilds_mouse_targets() {
        let mut ui = Home {
            models: models::Picker::default(),
            ask: ask::Ask::default(),
            failed: None,
            controls: Controls::default(),
            language: Picker::default(),
            cwd: env::temp_dir(),
            access: super::super::Access::studio(Policy::Host).unwrap(),
            projects: Projects::default(),
            health: Health::default(),
            page: Page::Start,
            index: 0,
            notice: String::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 16)).unwrap();
        for (width, height) in [(60, 16), (112, 32), (210, 51), (60, 16)] {
            terminal.backend_mut().resize(width, height);
            terminal.resize(Rect::new(0, 0, width, height)).unwrap();
            terminal.draw(|f| ui.draw(f)).unwrap();
            let lang = ui.controls.click(Target::Key(KeyCode::F(2)));
            assert!(lang.column > width - 20);
            let exit = ui.controls.click(Target::Key(KeyCode::Char('q')));
            assert_eq!(exit.row, height - 1);
            let demo = ui.controls.click(Target::Row(2));
            assert_eq!(ui.mouse(demo), Some(KeyCode::Enter));
            assert!(matches!(
                ui.key(KeyCode::Enter).unwrap(),
                Some(Choice::Demo)
            ));
            ui.start();
        }
    }

    #[test]
    fn language_picker_keeps_the_path_and_studio_lock() {
        let mut ui = Home {
            models: models::Picker::default(),
            ask: ask::Ask::default(),
            failed: None,
            controls: Controls::default(),
            language: Picker::default(),
            cwd: env::temp_dir(),
            access: super::super::Access::studio(Policy::Host).unwrap(),
            projects: Projects::default(),
            health: Health::default(),
            page: Page::Start,
            index: 0,
            notice: String::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 16)).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        assert!(ui.access.can_request_network);
        let lock = ui.controls.click(Target::Key(KeyCode::F(3)));
        assert_eq!(lock.row, 1);
        let key = ui.mouse(lock).unwrap();
        ui.key(key).unwrap();
        assert!(!ui.access.can_request_network);

        ui.key(KeyCode::Char('p')).unwrap();
        for c in "输入 Qd".chars() {
            ui.key(KeyCode::Char(c)).unwrap();
        }
        terminal.draw(|f| ui.draw(f)).unwrap();
        let key = ui
            .mouse(ui.controls.click(Target::Key(KeyCode::F(2))))
            .unwrap();
        ui.key(key).unwrap();
        assert!(ui.language.open());
        terminal.draw(|f| ui.draw(f)).unwrap();
        let current = settings::current_language_index();
        let other = (current + 1) % settings::LANGUAGES.len();
        assert_eq!(ui.mouse(ui.controls.click(Target::Row(other))), None);
        assert!(ui.key(KeyCode::Char('d')).unwrap().is_none());
        terminal.draw(|f| ui.draw(f)).unwrap();
        let screen = format!("{}", terminal.backend());
        for label in ["English", "简体中文", tr("✓ Current", "✓ 当前")] {
            assert!(screen.contains(label), "{screen}");
        }
        assert!(
            screen.contains(&format!("▌  {}", settings::LANGUAGES[other].name)),
            "{screen}"
        );
        let cancel = ui.controls.click(Target::Key(KeyCode::Esc));
        let key = ui.mouse(cancel).unwrap();
        ui.key(key).unwrap();
        assert!(!ui.language.open());
        assert_eq!(settings::current_language_index(), current);
        assert!(matches!(&ui.page, Page::Input(path) if path == "输入 Qd"));
        ui.start();
        ui.key(KeyCode::F(3)).unwrap();
        assert!(!ui.access.can_request_network);
        assert!(matches!(ui.access.commands, Policy::Sandbox(_)));
    }

    #[test]
    fn pick_recent_and_forget_only_the_path() {
        let root = crate::demo::create_temp_project("recent").unwrap();
        let project = root.join("练习 Project");
        fs::create_dir_all(project.join(".git")).unwrap();
        let file = Some(root.join("state"));
        let mut ui = Home {
            models: models::Picker::default(),
            ask: ask::Ask::default(),
            failed: None,
            controls: Controls::default(),
            language: Picker::default(),
            cwd: root.clone(),
            access: Policy::Host.into(),
            projects: Projects::read(file.clone()),
            health: Health::default(),
            page: Page::Start,
            index: 0,
            notice: String::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 16)).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let screen = format!("{}", terminal.backend());
        for label in ["mOne", "F2", "F3", settings::current_language().name] {
            assert!(screen.contains(label), "Missing {label}: {screen}");
        }
        assert!(!screen.contains(tr("Language / 语言", "界面语言")));
        assert_eq!(ui.menu().len(), 3);
        let demo = ui.controls.click(Target::Row(2));
        assert_eq!(demo.row, 8);
        let setup = ui.controls.click(Target::Key(KeyCode::F(1)));
        let key = ui.mouse(setup).unwrap();
        ui.key(key).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let setup = format!("{}", terminal.backend());
        assert!(setup.contains("PATH") && setup.contains("Codex"), "{setup}");
        assert!(setup.contains(if cfg!(windows) {
            "AppContainer"
        } else {
            "bubblewrap"
        }));
        ui.key(KeyCode::Esc).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let key = ui.mouse(demo).unwrap();
        assert!(matches!(ui.key(key).unwrap(), Some(Choice::Demo)));
        ui.start();
        ui.key(KeyCode::F(3)).unwrap();
        ui.key(KeyCode::F(3)).unwrap();
        assert!(matches!(ui.access.commands, Policy::Sandbox(_)));
        ui.access.commands = Policy::parse(&["--sandbox", "--timeout", "45", "home"])
            .unwrap()
            .0;
        ui.key(KeyCode::F(3)).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        assert!(format!("{}", terminal.backend()).contains(tr("45s", "45 秒")));
        ui.key(KeyCode::Enter).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let item = ui.controls.click(Target::Row(1));
        let key = ui.mouse(item).unwrap();
        assert!(matches!(ui.key(key).unwrap(),Some(Choice::Open(path)) if path==project));
        ui.start();
        ui.key(KeyCode::Char('p')).unwrap();
        for c in "练习 Project".chars() {
            ui.key(KeyCode::Char(c)).unwrap();
        }
        assert!(
            matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(path)) if path==project)
        );
        ui.projects.remember(&project, "B").unwrap();
        ui.projects.remember(&project, "B").unwrap();
        ui.projects = Projects::read(file.clone());
        assert_eq!(ui.projects.items.len(), 1);
        ui.start();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let screen = format!("{}", terminal.backend());
        assert!(
            screen.contains(tr("Continue", "继续")) && screen.contains("[B]"),
            "{screen}"
        );
        let key = ui.mouse(ui.controls.click(Target::Favorite(0))).unwrap();
        ui.key(key).unwrap();
        assert!(Projects::read(file.clone()).items[0].favorite);
        assert!(
            matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(path)) if path==project)
        );
        let moved = root.join("新项目 QfD");
        fs::rename(&project, &moved).unwrap();
        assert!(ui.key(KeyCode::Enter).unwrap().is_none());
        assert!(matches!(ui.page, Page::Locate { .. }) && !ui.notice.is_empty());
        ui.key(KeyCode::Esc).unwrap();
        assert_eq!(Projects::read(file.clone()).items[0].path, project);
        assert!(ui.key(KeyCode::Enter).unwrap().is_none());
        for c in "新项目 QfD".chars() {
            assert!(ui.key(KeyCode::Char(c)).unwrap().is_none());
        }
        assert!(matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(p)) if p == moved));
        ui.projects.relocate(0, &moved).unwrap();
        let updated = Projects::read(file.clone());
        assert!(updated.items[0].favorite);
        assert_eq!(updated.items[0].path, moved);
        assert_eq!(updated.items[0].selected, "B");
        ui.start();
        ui.key(KeyCode::Delete).unwrap();
        assert!(Projects::read(file).items.is_empty());
        assert!(moved.join(".git").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
