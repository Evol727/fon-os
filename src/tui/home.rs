use super::{
    actions::{append, cycle},
    health::Health,
    input::{self, Controls, Target},
    language::Picker,
    project,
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
    Start,
    Health,
    Folders { dir: PathBuf, items: Vec<PathBuf> },
    Input(String),
    Locate { value: String, index: usize },
}
enum Choice {
    Open(PathBuf),
    Demo,
    Exit,
}

struct Home {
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
        self.page = Page::Folders { dir, items };
        Ok(())
    }

    fn key(&mut self, key: KeyCode) -> Result<Option<Choice>> {
        use KeyCode::*;
        if self.language.handle(key, &mut self.notice) {
            return Ok(None);
        }
        self.notice.clear();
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
                    if path.join(".git").exists() {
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
                    self.notice = tr(
                        "No Git project here. Choose a project or press D for a demo.",
                        "这里没有 Git 项目。请选择带 Git 标记的目录，或按 D 体验。",
                    )
                    .into();
                }
                _ => (),
            }
            return Ok(None);
        }
        if key == F(3) {
            self.access.lock()?;
            self.notice = self.access.label();
            return Ok(None);
        }
        let key = input::shortcut(key);
        if matches!(self.page, Page::Health) {
            match key {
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
            _ => match &self.page {
                Page::Start => {
                    let menu = self.menu();
                    let selected = menu[self.index];
                    match (key, selected) {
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
                        (Enter, Item::Browse) => self.browse(self.cwd.clone())?,
                        (Enter, Item::Paste) => self.page = Page::Input(String::new()),
                        (Enter, Item::Demo) => return Ok(Some(Choice::Demo)),
                        (Enter, Item::Project(i)) => {
                            let path = self.projects.items[i].path.clone();
                            if !path.join(".git").exists() {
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
                Page::Folders { dir, items } => match key {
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
                            return Ok(Some(Choice::Open(dir.clone())));
                        }
                        let path = items[self.index - 1].clone();
                        if key == Enter && path.join(".git").exists() {
                            return Ok(Some(Choice::Open(path)));
                        }
                        self.browse(path)?
                    }
                    _ => cycle(&mut self.index, items.len() + 1, key),
                },
                Page::Input(_) | Page::Locate { .. } | Page::Health => unreachable!(),
            },
        }
        Ok(None)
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
        let w = size.width.min(88) - 4;
        let h = size.height.min(26);
        let area = Rect::new((size.width - w) / 2, (size.height - h) / 2, w, h);
        let inside = area.inner(Margin::new(2, 0));
        let width = inside.width as usize;
        let banner = Rect::new(area.x, area.y, w, 3);
        fill(f, banner, PANEL);
        at(
            f,
            inside,
            1,
            Line::from(vec![
                " FON OS ".bg(MINT).fg(BG).bold(),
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
            Page::Folders { dir, items } => {
                let slots = (h - 8) as usize;
                let start = (self.index + 1).saturating_sub(slots);
                for i in (start..=items.len()).take(slots) {
                    let y = 5 + (i - start) as u16;
                    if i == 0 {
                        row(
                            i,
                            y,
                            tr("Open this folder", "打开当前目录"),
                            if dir.join(".git").exists() { "Git" } else { "" },
                            false,
                        );
                    } else {
                        let p = &items[i - 1];
                        let name = safe(&p.file_name().unwrap_or_default().to_string_lossy());
                        row(
                            i,
                            y,
                            &name,
                            if p.join(".git").exists() {
                                "Git"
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
                &[
                    (Enter, tr("Enter Open", "回车 打开")),
                    (Left, tr("← Parent", "← 上级")),
                    (Char('p'), tr("P Path", "P 路径")),
                    (Esc, tr("Esc Back", "Esc 返回")),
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
                    Line::from(tr(
                        "A local Git repository with at least one commit.",
                        "请使用至少有一次提交的本地 Git 项目。",
                    ))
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
                self.index = i;
                Some(KeyCode::Enter)
            }
            _ => None,
        }
    }

    fn choose(&mut self) -> Result<Choice> {
        session(|terminal| {
            loop {
                let size = terminal.draw(|f| self.draw(f))?.area;
                let small = size.width < 60 || size.height < 16;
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
                        match self.key(k.code) {
                            Ok(Some(c)) => return Ok(c),
                            Err(e) => self.notice = e.to_string(),
                            _ => (),
                        }
                    }
                    Event::Paste(text) if !small && !self.language.open() => {
                        if !matches!(self.page, Page::Input(_) | Page::Locate { .. }) {
                            self.page = Page::Input(String::new());
                        }
                        if let Page::Input(value) | Page::Locate { value, .. } = &mut self.page {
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
    let mut next = folder.map(|s| Choice::Open(cwd.join(s)));
    loop {
        let choice = if let Some(c) = next.take() {
            c
        } else {
            ui.choose()?
        };
        let result = match choice {
            Choice::Exit => return Ok(()),
            _ if ui.health.git.is_none() => Err(tr(
                "Install Git on PATH first. F1 for setup.",
                "请先安装 Git 并加入 PATH。按 F1 查看环境。",
            )
            .into()),
            Choice::Demo => project(cwd, true, &[], Some(&mut ui.projects), &mut ui.access),
            Choice::Open(path) => git::head(&path).and_then(|_| {
                if let Page::Locate { index, .. } = ui.page {
                    ui.projects.relocate(index, &path)?;
                }
                project(&path, false, &[], Some(&mut ui.projects), &mut ui.access)
            }),
        };
        ui.start();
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

    #[test]
    fn language_picker_keeps_the_path_and_studio_lock() {
        let mut ui = Home {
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
        assert_eq!(lock.row, 3);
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
        for label in ["FON OS", "F2", "F3", settings::current_language().name] {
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
