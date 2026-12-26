mod actions;
mod demo;
mod health;
mod home;
mod input;
mod language;
mod models;
mod projects;
mod smart;
mod studio;
#[cfg(windows)]
pub(crate) use studio::desktop;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    Result, Task,
    execution::{self, Check, Report},
    sandbox::Policy,
    save::Save,
    tr,
};
use actions::Assistant;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
pub use home::home;
use input::{Controls, Target};
use std::{
    io::{self, IsTerminal},
    path::{Path, PathBuf},
    time::Duration,
};

/// Only Studio can offer one-shot network access to the connector or Codex.
/// An offline requirement from flags, the environment, or F3 always wins.
#[derive(Clone, Copy)]
pub struct Access {
    guided: bool,
    commands: Policy,
    can_request_network: bool,
}

impl From<Policy> for Access {
    fn from(commands: Policy) -> Self {
        Self {
            guided: false,
            commands,
            can_request_network: false,
        }
    }
}

impl Access {
    pub fn studio(mut commands: Policy) -> Result<Self> {
        let can_request_network = commands == Policy::Host;
        commands.enable()?;
        Ok(Self {
            guided: true,
            commands,
            can_request_network,
        })
    }

    fn lock(&mut self) -> Result<()> {
        self.commands.enable()?;
        self.can_request_network = false;
        Ok(())
    }

    fn label(self) -> String {
        if let (true, Policy::Sandbox(limit)) = (self.can_request_network, self.commands) {
            format!(
                "{} {}{}",
                tr(
                    "Ask before going online · Offline checks",
                    "联网逐次确认 · 项目检查离线"
                ),
                limit.as_secs(),
                tr("s", " 秒")
            )
        } else {
            self.commands.label()
        }
    }
}

enum Status {
    Pending,
    Ready,
    Running,
    Done(Report),
    Error(String),
}

struct Attempt {
    name: String,
    task: Task,
    patch: Vec<u8>,
    status: Status,
}

enum Mode {
    Browse,
    Help,
    Confirm,
    Test,
    Name {
        fork: bool,
        input: String,
    },
    Save(String),
    Relay {
        entries: Vec<crate::relay::Entry>,
        offset: u16,
        limit: u16,
    },
    Compose {
        targets: Vec<String>,
        index: usize,
        text: String,
    },
    History {
        entries: Vec<Save>,
        index: usize,
    },
    Restore {
        entry: Save,
        input: String,
    },
    Agents {
        paths: Vec<Option<PathBuf>>,
        index: usize,
    },
    Chats {
        path: PathBuf,
        chats: Vec<crate::codex::Chat>,
        index: usize,
    },
    Custom(String),
    Start(Assistant),
    Smart(Box<smart::Panel>),
}

impl Mode {
    fn editing(&self) -> bool {
        matches!(
            self,
            Self::Name { .. }
                | Self::Save(_)
                | Self::Restore { .. }
                | Self::Custom(_)
                | Self::Compose { .. }
        )
    }
}

struct App<'a> {
    root: &'a Path,
    project_label: String,
    access: Access,
    sample: bool,
    command: &'a [&'a str],
    rows: Vec<Attempt>,
    selected: usize,
    next: usize,
    checking: bool,
    process: Option<Check>,
    logs: bool,
    raw_demo: bool,
    scroll: u16,
    limit: u16,
    too_small: bool,
    review_clipped: bool,
    mode: Mode,
    notice: String,
    launch: Option<Assistant>,
    from_home: bool,
    back: bool,
    controls: Controls,
    language: language::Picker,
}

impl<'a> App<'a> {
    fn new(
        root: &'a Path,
        sample: bool,
        command: &'a [&'a str],
        access: impl Into<Access>,
    ) -> Result<Self> {
        let mut app = Self {
            root,
            project_label: home::project_label(root),
            access: access.into(),
            sample,
            command,
            rows: vec![],
            selected: 0,
            next: 0,
            checking: false,
            process: None,
            logs: false,
            raw_demo: false,
            scroll: 0,
            limit: 0,
            too_small: false,
            review_clipped: false,
            mode: Mode::Browse,
            notice: String::new(),
            launch: None,
            from_home: false,
            back: false,
            controls: Controls::default(),
            language: language::Picker::default(),
        };
        app.reload(!command.is_empty(), "")?;
        Ok(app)
    }

    fn reload(&mut self, check: bool, focus: &str) -> Result<()> {
        let rows = Task::list(self.root)?;
        self.selected = rows
            .iter()
            .position(|(name, _)| name == focus)
            .unwrap_or(if self.sample {
                1.min(rows.len().saturating_sub(1))
            } else {
                0
            });
        self.rows = rows
            .into_iter()
            .map(|(name, task)| Attempt {
                name,
                task,
                patch: Vec::new(),
                status: Status::Pending,
            })
            .collect();
        self.next = 0;
        self.checking = check && !self.command.is_empty();
        self.scroll = 0;
        self.notice.clear();
        Ok(())
    }

    fn busy(&self) -> bool {
        self.next < self.rows.len()
    }

    // Run at most one child at once. Check failures never skip a later copy.
    fn advance(&mut self) -> Result<()> {
        if let Mode::Smart(panel) = &mut self.mode {
            panel.poll();
        }
        let Some(row) = self.rows.get_mut(self.next) else {
            return Ok(());
        };
        let report = if !self.checking {
            Ok(Status::Ready)
        } else if let Some(active) = self.process.as_mut() {
            if !active.finished()? {
                return Ok(());
            }
            self.process
                .take()
                .expect("active check")
                .finish()
                .map(Status::Done)
        } else {
            let cmd = execution::program(&row.task, &row.name, self.command);
            match Check::start(
                self.access.commands,
                &row.task,
                cmd,
                execution::Purpose::Check { quiet: false },
            ) {
                Ok(process) => {
                    row.status = Status::Running;
                    self.process = Some(process);
                    return Ok(());
                }
                Err(err) => Err(err),
            }
        };
        row.status = match row.task.patch(None) {
            Ok(patch)
                if patch.len() > 512 * 1024
                    || patch.split(|&b| b == b'\n').take(20001).count() > 20000 =>
            {
                Status::Error(
                    tr(
                        "Large patch. Review with mOne diff in a terminal.",
                        "改动较大，请在终端通过 mOne diff 单独查看。",
                    )
                    .into(),
                )
            }
            Ok(patch) => {
                row.patch = patch;
                report.unwrap_or_else(|err| Status::Error(err.to_string()))
            }
            Err(err) => Status::Error(err.to_string()),
        };
        self.next += 1;
        Ok(())
    }

    fn selected(&self) -> Option<&Attempt> {
        self.rows.get(self.selected)
    }

    fn resume(&mut self, projects: &projects::Projects) {
        let Some(last) = projects.find(self.root).filter(|p| !p.selected.is_empty()) else {
            return;
        };
        if let Some(index) = self.rows.iter().position(|row| row.name == last.selected) {
            self.selected = index;
        } else {
            self.notice = format!(
                "{} {} · {}",
                tr("Missing copy", "找不到副本"),
                last.selected,
                tr(
                    "Choose another or use F6 to restore.",
                    "请选择其他副本，或按 F6 读档。"
                )
            );
        }
    }

    fn confirm(&self) -> Result<()> {
        let row = self
            .selected()
            .ok_or(tr("No workspace", "请先选择一个工作区。"))?;
        let fresh = Task::open(self.root, &row.name)?;
        if fresh.base != row.task.base {
            return Err(tr("Base changed. Refresh first.", "起点已变化，请先刷新。").into());
        }
        fresh.apply_reviewed(self.root, &row.patch)
    }

    fn key(&mut self, key: KeyEvent) -> Result<bool> {
        use KeyCode::*;
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            return Ok(
                key.modifiers == KeyModifiers::CONTROL && matches!(key.code, Char('c' | 'C'))
            );
        }
        if key.kind == KeyEventKind::Repeat
            && !matches!(
                key.code,
                Up | Down | Left | Right | PageDown | PageUp | Backspace
            )
        {
            return Ok(false);
        }
        let code = key.code;
        if code == F(3) && self.access.can_request_network && !self.mode.editing() {
            self.access.lock()?;
            if matches!(
                self.mode,
                Mode::Start(_) | Mode::Chats { .. } | Mode::Smart(_)
            ) {
                self.mode = Mode::Browse;
            }
            self.notice = self.access.label();
            return Ok(false);
        }
        if !self.too_small && self.language.handle(code, &mut self.notice) {
            return Ok(false);
        }
        if self.too_small {
            if self.language.open() {
                if code == Esc {
                    self.language.handle(code, &mut self.notice);
                }
                return Ok(matches!(code, Char('q' | 'Q')));
            }
            if self.mode.editing() && matches!(code, Char(_)) {
                return Ok(false);
            }
            self.mode = Mode::Browse;
            return Ok(matches!(code, Char('q' | 'Q') | Esc));
        }
        if self.review_clipped && matches!(code, Char('y' | 'Y')) {
            return Ok(false);
        }
        if let Mode::Smart(panel) = &mut self.mode {
            if panel.key(code, self.root, self.access)? {
                self.mode = Mode::Browse;
            }
            return Ok(false);
        }
        if !matches!(
            self.mode,
            Mode::Browse | Mode::Help | Mode::Confirm | Mode::Name { .. }
        ) {
            self.action_key(code)?;
            return Ok(false);
        }
        match &mut self.mode {
            Mode::Help => {
                self.mode = Mode::Browse;
                return Ok(false);
            }
            Mode::Confirm => {
                self.mode = Mode::Browse;
                if matches!(code, Char('y' | 'Y')) {
                    self.confirm()?;
                    self.notice = tr(
                        "Applied. Review git status before committing.",
                        "已写回。提交前请查看 git status。",
                    )
                    .into();
                }
                return Ok(false);
            }
            Mode::Name { fork, input } => {
                match code {
                    Esc => self.mode = Mode::Browse,
                    Char(c)
                        if input.len() < 48
                            && (c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
                    {
                        input.push(c)
                    }
                    Backspace => {
                        input.pop();
                    }
                    Enter => {
                        let mut name = input.clone();
                        let fork = *fork;
                        self.mode = Mode::Browse;
                        if name.is_empty() {
                            name = self.next_name();
                        }
                        let parent = if fork {
                            self.selected().map(|r| &r.task)
                        } else {
                            None
                        };
                        if self.access.guided {
                            crate::snapshot::Start::capture(self.root)?
                                .fork(self.root, &name, parent)?;
                        } else {
                            Task::create(self.root, &name, parent)?;
                        }
                        self.reload(false, &name)?;
                    }
                    _ => (),
                }
                return Ok(false);
            }
            _ => (),
        }
        self.notice.clear();
        let code = input::shortcut(code);
        match code {
            Char('q') | Esc => {
                self.back = self.from_home && code == Esc;
                return Ok(true);
            }
            Char('?') | F(1) => self.mode = Mode::Help,
            Up | Down | Char('j' | 'k') if !self.rows.is_empty() => {
                let count = self.rows.len();
                self.selected = if matches!(code, Up | Char('k')) {
                    (self.selected + count - 1) % count
                } else {
                    (self.selected + 1) % count
                };
                self.scroll = 0;
            }
            Tab | BackTab => {
                self.logs = !self.logs;
                self.scroll = 0;
            }
            Char('v') if self.sample => {
                self.raw_demo = !self.raw_demo;
                self.scroll = 0;
            }
            Left | PageUp => {
                self.scroll = self.scroll.saturating_sub(if code == Left { 1 } else { 8 })
            }
            Right | PageDown => {
                self.scroll = self
                    .scroll
                    .saturating_add(if code == Right { 1 } else { 8 })
                    .min(self.limit)
            }
            Home => self.scroll = 0,
            End => self.scroll = self.limit,
            _ if self.busy() => {
                self.notice = tr("Wait for checks to finish.", "请等本轮检查完成。").into()
            }
            F(3) => {
                let host = self.access.commands == Policy::Host;
                self.access.lock()?;
                if host {
                    if self.sample {
                        self.command = demo::command(self.root, self.access.commands);
                    }
                    let name = self.selected().map(|r| r.name.clone()).unwrap_or_default();
                    self.reload(false, &name)?;
                }
                self.notice = tr(
                    "Offline sandbox on until exit. F8 reruns checks.",
                    "已开启离线沙箱，退出前一直有效。按 F8 重新检查。",
                )
                .into();
            }
            Char('n' | 'f') if code == Char('n') || self.selected().is_some() => {
                self.mode = Mode::Name {
                    fork: code == Char('f'),
                    input: String::new(),
                };
            }
            Char('l') => {
                let entries = Save::list(self.root)?;
                if entries.is_empty() {
                    self.notice = tr(
                        "No saves yet. Press F5 to save a workspace.",
                        "还没有存档。选中副本后按 F5 存档。",
                    )
                    .into();
                } else {
                    self.mode = Mode::History { entries, index: 0 };
                }
            }
            F(9) if self.selected().is_some() => self.open_relay()?,
            F(10) if self.access.commands == Policy::Host => {
                self.notice = tr(
                    "Open mOne studio for Smart Sandbox.",
                    "请从工作台 mOne studio 打开智能沙箱。",
                )
                .into();
            }
            F(10) if self.selected().is_some() => {
                self.mode = Mode::Smart(Box::new(smart::Panel::new(&self.rows[self.selected])?));
            }
            Char('s' | 'a') | F(9) | F(10) if self.selected().is_none() => {
                self.notice = tr(
                    "Press F4 then Enter to create a workspace.",
                    "先点 F4 新建，再确认创建第一个副本。",
                )
                .into();
            }
            Char('s') => self.mode = Mode::Save(String::new()),
            Char('a') => self.choose_agent(),
            Char('t')
                if self.command.is_empty()
                    && !self.rows.is_empty()
                    && self
                        .rows
                        .iter()
                        .all(|row| row.task.work().join("Cargo.toml").is_file()) =>
            {
                self.mode = Mode::Test;
            }
            Char('t') if self.command.is_empty() => {
                self.notice = tr(
                    "No check set. Start with mOne tui -- YOUR_COMMAND",
                    "未指定测试命令。请用 mOne tui -- 你的测试命令 启动。",
                )
                .into()
            }
            Char('r' | 't') => {
                let name = self.selected().map(|r| r.name.clone()).unwrap_or_default();
                self.reload(code == Char('t'), &name)?;
            }
            Enter => {
                if self.selected().is_some_and(|row| !row.patch.is_empty()) {
                    self.logs = false;
                    self.mode = Mode::Confirm;
                } else {
                    self.notice = tr("No patch to apply.", "当前没有可写回的改动。").into();
                }
            }
            Char(c) if !c.is_ascii() => {
                self.notice = tr(
                    "IME active? Use F5 Save, F6 Load or click below.",
                    "输入法可能拦截字母。按 F5 存档、F6 读档，或点下方按钮。",
                )
                .into();
            }
            _ => (),
        }
        Ok(false)
    }

    fn mouse(&mut self, event: event::MouseEvent) -> Option<KeyEvent> {
        if self.too_small {
            return None;
        }
        if self.language.open() {
            return self
                .language
                .mouse(self.controls.hit(event)?)
                .map(input::key_event);
        }
        if matches!(
            event.kind,
            event::MouseEventKind::ScrollUp | event::MouseEventKind::ScrollDown
        ) && !matches!(
            self.mode,
            Mode::Browse
                | Mode::History { .. }
                | Mode::Agents { .. }
                | Mode::Chats { .. }
                | Mode::Smart(_)
                | Mode::Relay { .. }
        ) {
            return None;
        }
        match self.controls.hit(event)? {
            Target::Key(code) => return Some(input::key_event(code)),
            Target::Row(i) => match &mut self.mode {
                Mode::Browse if i < self.rows.len() => {
                    self.selected = i;
                    self.scroll = 0;
                    self.notice.clear();
                }
                Mode::History { entries, index } if i < entries.len() => *index = i,
                Mode::Agents { paths, index } if i <= paths.len() => *index = i,
                Mode::Chats { chats, index, .. } if i <= chats.len() => *index = i,
                _ => (),
            },
            Target::Logs(logs) if matches!(self.mode, Mode::Browse) => {
                self.logs = logs;
                self.scroll = 0;
            }
            _ => (),
        }
        None
    }

    fn interact(
        &mut self,
        terminal: &mut ratatui::DefaultTerminal,
        mut projects: Option<&mut projects::Projects>,
    ) -> Result<()> {
        loop {
            self.advance()?;
            if let Some(history) = projects.as_deref_mut() {
                let selected = self.selected().map_or("", |row| row.name.as_str());
                if history.remember(self.root, selected).is_err() {
                    self.notice = tr(
                        "Cannot save project history. Check settings folder access.",
                        "无法保存项目记录，请检查设置目录的写入权限。",
                    )
                    .into();
                }
            }
            terminal.draw(|frame| view::draw(frame, self))?;
            let pending = matches!(&self.mode, Mode::Smart(panel) if panel.waiting());
            if (self.busy() || pending) && !event::poll(Duration::from_millis(60))? {
                continue;
            }
            let event = match event::read()? {
                Event::Mouse(mouse) => match self.mouse(mouse) {
                    Some(key) => Event::Key(key),
                    None => continue,
                },
                other => other,
            };
            match event {
                Event::Key(key) => match self.key(key) {
                    Ok(true) => return Ok(()),
                    Ok(false) if self.launch.is_some() => return Ok(()),
                    Err(e) => {
                        self.notice = e.to_string();
                        self.mode = Mode::Browse;
                    }
                    _ => (),
                },
                Event::Paste(text) if !self.too_small && !self.language.open() => {
                    match &mut self.mode {
                        Mode::Save(value) => actions::append(value, &text, 48),
                        Mode::Compose { text: value, .. } => actions::append(value, &text, 512),
                        Mode::Custom(value) => actions::append(value, &text, 4096),
                        Mode::Smart(panel) => panel.paste(&text),
                        Mode::Name { input, .. } | Mode::Restore { input, .. } => {
                            actions::append_id(input, &text)
                        }
                        _ => (),
                    }
                }
                _ => (),
            }
        }
    }
}

impl Drop for App<'_> {
    fn drop(&mut self) {
        if let Some(child) = self.process.take() {
            child.stop();
        }
    }
}

fn session<T>(run: impl FnOnce(&mut ratatui::DefaultTerminal) -> Result<T>) -> Result<T> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(tr(
            "Open an interactive terminal to use 'mOne tui'.",
            "请在交互式终端中打开 mOne tui。",
        )
        .into());
    }
    let mut terminal = ratatui::try_init()?;
    // Direct launches and shortcuts both bypass the Windows batch launcher.
    let _ = crossterm::execute!(
        io::stdout(),
        crossterm::terminal::SetTitle(env!("CARGO_PKG_NAME"))
    );
    let _ = crossterm::execute!(io::stdout(), event::EnableBracketedPaste);
    let mouse = crossterm::execute!(io::stdout(), event::EnableMouseCapture).is_ok();
    let result = run(&mut terminal);
    if mouse {
        let _ = crossterm::execute!(io::stdout(), event::DisableMouseCapture);
    }
    let _ = crossterm::execute!(io::stdout(), event::DisableBracketedPaste);
    ratatui::restore();
    result
}

pub fn run(root: &Path, sample: bool, cmd: &[&str], policy: Policy) -> Result<()> {
    project(root, sample, cmd, None, &mut policy.into()).map(|_| ())
}

fn project(
    root: &Path,
    sample: bool,
    cmd: &[&str],
    history: Option<&mut projects::Projects>,
    access: &mut Access,
) -> Result<bool> {
    workspace_view(root, sample, cmd, history, access, false)
}

fn workspace_view(
    root: &Path,
    sample: bool,
    cmd: &[&str],
    history: Option<&mut projects::Projects>,
    access: &mut Access,
    agents: bool,
) -> Result<bool> {
    let example;
    let (root, cmd) = if sample {
        println!(
            "{}",
            tr(
                "Preparing a temporary Rust project…",
                "正在准备临时 Rust 项目…"
            )
        );
        example = demo::create()?;
        (example.as_path(), demo::command(&example, access.commands))
    } else {
        (root, cmd)
    };
    let mut app = App::new(root, sample, cmd, *access)?;
    app.from_home = history.is_some();
    // Only home opens a previous project. Never persist a demo, command or grant.
    let mut history = history.filter(|_| !sample);
    if let Some(projects) = history.as_deref() {
        app.resume(projects);
    }
    if agents && app.selected().is_some() {
        app.choose_agent();
    }
    loop {
        let result = session(|terminal| app.interact(terminal, history.as_deref_mut()));
        *access = app.access;
        result?;
        let Some(assistant) = app.launch.take() else {
            break;
        };
        // Return the real console to the assistant, then rebuild the view from disk.
        let name = app
            .selected()
            .ok_or(tr("No workspace", "请先选择一个工作区。"))?
            .name
            .clone();
        let result = actions::launch(root, &name, assistant, app.access);
        app.reload(false, &name)?;
        app.logs = false;
        app.notice = result.unwrap_or_else(|err| err.to_string());
    }
    if sample {
        println!("{} {}", tr("Demo folder:", "演示目录"), root.display());
    }
    Ok(app.back)
}
