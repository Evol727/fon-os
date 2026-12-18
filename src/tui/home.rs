use super::{
    actions::{append, cycle},
    project, session, tr,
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

const MENU_ROWS: usize = 4;

#[derive(Default)]
struct Recent {
    file: Option<PathBuf>,
    items: Vec<PathBuf>,
}

impl Recent {
    fn read(file: Option<PathBuf>) -> Self {
        let items = file
            .as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .unwrap_or_default()
            .lines()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .take(5)
            .collect();
        Self { file, items }
    }
    fn remember(&mut self, path: &Path) {
        if path
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
        {
            return;
        }
        self.items.retain(|p| p != path);
        self.items.insert(0, path.to_owned());
        self.items.truncate(5);
        self.write();
    }
    fn write(&self) {
        if let Some(file) = &self.file {
            if let Some(parent) = file.parent() {
                let _ = fs::create_dir_all(parent);
                if let Ok(meta) = fs::symlink_metadata(file) {
                    if !meta.is_file() {
                        return;
                    }
                }
                let contents = self
                    .items
                    .iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\n");
                let _ = fs::write(file, contents);
            }
        }
    }
}

enum Page {
    Start,
    Folders { dir: PathBuf, items: Vec<PathBuf> },
    Input(String),
}
enum Choice {
    Open(PathBuf),
    Demo,
    Exit,
}

struct Home {
    cwd: PathBuf,
    policy: Policy,
    recent: Recent,
    page: Page,
    index: usize,
    notice: String,
}

impl Home {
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
        self.notice.clear();
        if key == F(2) {
            self.notice = settings::toggle_language();
            return Ok(None);
        }
        if key == F(3) {
            self.policy.enable()?;
            self.notice = self.policy.label();
            return Ok(None);
        }
        if let Page::Input(value) = &mut self.page {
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
        match key {
            Char('q' | 'Q') => return Ok(Some(Choice::Exit)),
            Char('d' | 'D') => return Ok(Some(Choice::Demo)),
            Char('p' | 'P') => self.page = Page::Input(String::new()),
            Char('h' | 'H') => {
                let dir = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .ok_or("No home folder")?;
                self.browse(dir.into())?;
            }
            _ => match &self.page {
                Page::Start => match key {
                    Esc => return Ok(Some(Choice::Exit)),
                    Delete if self.index >= MENU_ROWS => {
                        self.recent.items.remove(self.index - MENU_ROWS);
                        self.recent.write();
                        self.index = self.index.min(self.recent.items.len() + MENU_ROWS - 1);
                    }
                    Enter => match self.index {
                        0 => self.browse(self.cwd.clone())?,
                        1 => self.page = Page::Input(String::new()),
                        2 => return Ok(Some(Choice::Demo)),
                        3 => self.notice = settings::toggle_language(),
                        n => {
                            return Ok(Some(Choice::Open(
                                self.recent.items[n - MENU_ROWS].clone(),
                            )));
                        }
                    },
                    _ => cycle(&mut self.index, self.recent.items.len() + MENU_ROWS, key),
                },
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
                Page::Input(_) => unreachable!(),
            },
        }
        Ok(None)
    }

    fn draw(&self, f: &mut Frame) {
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
                match self.policy {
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
        at(f, inside, 1, super::view::language_hint());
        let mut row = |i: usize, y: u16, label: &str, hint: &str| {
            let on = self.index == i;
            let line = Rect::new(inside.x, inside.y + y, inside.width, 1);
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
        };
        let footer = match &self.page {
            Page::Start => {
                let space = if h >= 21 { 2 } else { 1 };
                row(
                    0,
                    5,
                    tr("Open a project", "打开本地项目"),
                    tr("Browse folders", "浏览文件夹"),
                );
                row(1, 5 + space, tr("Paste a folder path", "粘贴项目路径"), "P");
                row(
                    2,
                    5 + space * 2,
                    tr("Try the shipping demo", "体验包邮演示"),
                    "D",
                );
                row(
                    3,
                    5 + space * 3,
                    "Language / 语言",
                    tr("切换到简体中文", "Switch to English"),
                );
                let recent = 6 + space * MENU_ROWS as u16;
                let slots = h.saturating_sub(recent + 4).max(1) as usize;
                let start = (self.index + 1).saturating_sub(MENU_ROWS + slots);
                for (i, p) in self.recent.items.iter().enumerate().skip(start).take(slots) {
                    row(
                        i + MENU_ROWS,
                        recent + 1 + (i - start) as u16,
                        &tail(&safe(&p.to_string_lossy()), width - 8),
                        "",
                    );
                }
                at(
                    f,
                    inside,
                    3,
                    Line::from(match self.policy {
                        Policy::Host => tr(
                            "Trusted projects only. F3  Enable offline sandbox",
                            "请选择可信项目。按 F3 开启本次会话的离线沙箱。",
                        )
                        .into(),
                        Policy::Sandbox(_) => self.policy.label(),
                    })
                    .fg(DIM),
                );
                at(
                    f,
                    inside,
                    recent,
                    Line::from(tr(
                        "RECENT   ·   Del forgets a path",
                        "最近打开   ·   Del 移除记录",
                    ))
                    .fg(BLUE)
                    .bold(),
                );
                if self.recent.items.is_empty() {
                    at(
                        f,
                        inside,
                        recent + 1,
                        Line::from(tr(
                            "  Your projects will appear here.",
                            "  打开过的项目会显示在这里。",
                        ))
                        .fg(DIM),
                    );
                    if h >= 24 {
                        at(
                            f,
                            inside,
                            recent + 4,
                            Line::from(tr("FIRST PROJECT", "第一次用自己的项目"))
                                .fg(BLUE)
                                .bold(),
                        );
                        at(
                            f,
                            inside,
                            recent + 5,
                            Line::from(tr(
                                "  N + Enter   Make a copy    A   Start an assistant",
                                "  N + 回车  创建副本       A   启动编程助手",
                            ))
                            .fg(INK),
                        );
                        at(
                            f,
                            inside,
                            recent + 6,
                            Line::from(tr(
                                "  S           Save progress  L   Load a new copy",
                                "  S         保存进度       L   读档到新副本",
                            ))
                            .fg(INK),
                        );
                    }
                }
                tr(
                    "↑↓ Select   Enter Open   H Home folder   Q Quit",
                    "↑↓ 选择    Enter 打开    H 用户目录    Q 退出",
                )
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
                        );
                    }
                }
                at(
                    f,
                    inside,
                    3,
                    Line::from(tail(&safe(&dir.to_string_lossy()), width)).fg(BLUE),
                );
                tr(
                    "↑↓ Select   Enter Open   ← Parent   P Path   Esc Back",
                    "↑↓ 选择   Enter 打开   ← 上级   P 路径   Esc 返回",
                )
            }
            Page::Input(value) => {
                at(
                    f,
                    inside,
                    5,
                    Line::from(tr(
                        "Paste the project folder path",
                        "请输入或粘贴项目文件夹路径",
                    ))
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
                tr("Enter  Open    Esc  Cancel", "Enter  打开    Esc  取消")
            }
        };
        let hint = if self.notice.is_empty() {
            tr(
                "Local saves    /    Restore to a new copy    /    AI tools",
                "本地存档    /    读档到新副本    /    编程助手",
            )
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
        at(f, inside, h - 1, Line::from(footer).fg(MINT));
    }

    fn choose(&mut self) -> Result<Choice> {
        session(|terminal| {
            loop {
                let size = terminal.draw(|f| self.draw(f))?.area;
                let small = size.width < 60 || size.height < 16;
                match event::read()? {
                    Event::Key(k)
                        if k.kind != KeyEventKind::Release
                            && !(k.kind == KeyEventKind::Repeat
                                && matches!(k.code, KeyCode::F(2) | KeyCode::Enter)) =>
                    {
                        if (k.code == KeyCode::Char('c')
                            && k.modifiers.contains(KeyModifiers::CONTROL))
                            || (small && matches!(k.code, KeyCode::Char('q' | 'Q') | KeyCode::Esc))
                        {
                            return Ok(Choice::Exit);
                        }
                        if small {
                            continue;
                        }
                        match self.key(k.code) {
                            Ok(Some(c)) => return Ok(c),
                            Err(e) => self.notice = e.to_string(),
                            _ => (),
                        }
                    }
                    Event::Paste(text) if !small => {
                        if !matches!(self.page, Page::Input(_)) {
                            self.page = Page::Input(String::new());
                        }
                        if let Page::Input(value) = &mut self.page {
                            append(value, &text, 4096);
                        }
                    }
                    _ => (),
                }
            }
        })
    }
}

pub fn home(cwd: &Path, folder: Option<&str>, policy: Policy) -> Result<()> {
    let mut ui = Home {
        cwd: cwd.to_owned(),
        policy,
        recent: Recent::read(settings::state_dir().map(|dir| dir.join("recent.txt"))),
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
            Choice::Demo => project(cwd, true, &[], true, &mut ui.policy),
            Choice::Open(path) => git::head(&path).and_then(|_| {
                ui.recent.remember(&path);
                project(&path, false, &[], true, &mut ui.policy)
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
    fn pick_recent_and_forget_only_the_path() {
        let root = crate::demo::create_temp_project("recent").unwrap();
        let project = root.join("练习 Project");
        fs::create_dir_all(project.join(".git")).unwrap();
        let file = Some(root.join("state/recent.txt"));
        let mut ui = Home {
            cwd: root.clone(),
            policy: Policy::Host,
            recent: Recent::read(file.clone()),
            page: Page::Start,
            index: 0,
            notice: String::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 16)).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        let screen = format!("{}", terminal.backend());
        for label in [
            "FON OS",
            "F2",
            "F3",
            "Language / 语言",
            tr("切换到简体中文", "Switch to English"),
        ] {
            assert!(screen.contains(label), "Missing {label}: {screen}");
        }
        ui.key(KeyCode::F(3)).unwrap();
        ui.key(KeyCode::F(3)).unwrap();
        assert!(matches!(ui.policy, Policy::Sandbox(_)));
        ui.policy = Policy::parse(&["--sandbox", "--timeout", "45", "home"])
            .unwrap()
            .0;
        ui.key(KeyCode::F(3)).unwrap();
        terminal.draw(|f| ui.draw(f)).unwrap();
        assert!(format!("{}", terminal.backend()).contains("45s"));
        ui.key(KeyCode::Enter).unwrap();
        ui.key(KeyCode::Down).unwrap();
        assert!(
            matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(path)) if path==project)
        );
        ui.start();
        ui.key(KeyCode::Char('p')).unwrap();
        for c in "练习 Project".chars() {
            ui.key(KeyCode::Char(c)).unwrap();
        }
        assert!(
            matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(path)) if path==project)
        );
        ui.recent.remember(&project);
        ui.recent.remember(&project);
        ui.recent = Recent::read(file.clone());
        assert_eq!(ui.recent.items.len(), 1);
        ui.start();
        ui.key(KeyCode::End).unwrap();
        assert!(
            matches!(ui.key(KeyCode::Enter).unwrap(),Some(Choice::Open(path)) if path==project)
        );
        ui.key(KeyCode::Delete).unwrap();
        assert!(Recent::read(file).items.is_empty());
        assert!(project.join(".git").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
