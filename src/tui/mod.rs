mod actions;
mod demo;
mod home;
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
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
pub use home::home;
use std::{
    io::{self, IsTerminal},
    path::{Path, PathBuf},
    time::Duration,
};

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
    Custom(String),
    Start(PathBuf),
}

struct App<'a> {
    root: &'a Path,
    policy: Policy,
    sample: bool,
    command: &'a [&'a str],
    rows: Vec<Attempt>,
    selected: usize,
    next: usize,
    checking: bool,
    process: Option<Check>,
    logs: bool,
    scroll: u16,
    limit: u16,
    too_small: bool,
    mode: Mode,
    notice: String,
    launch: Option<PathBuf>,
    from_home: bool,
    back: bool,
}

impl<'a> App<'a> {
    fn new(root: &'a Path, sample: bool, command: &'a [&'a str], policy: Policy) -> Result<Self> {
        let mut app = Self {
            root,
            policy,
            sample,
            command,
            rows: vec![],
            selected: 0,
            next: 0,
            checking: false,
            process: None,
            logs: false,
            scroll: 0,
            limit: 0,
            too_small: false,
            mode: Mode::Browse,
            notice: String::new(),
            launch: None,
            from_home: false,
            back: false,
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
            match Check::start(self.policy, &row.task, cmd) {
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
                        "Large patch. Review with fon diff in a terminal.",
                        "改动较大，请在终端通过 fon diff 单独查看。",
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

    fn confirm(&self) -> Result<()> {
        let row = self.selected().ok_or("No workspace")?;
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
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == Char('c') {
            return Ok(true);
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
        if code == F(2) {
            self.notice = crate::settings::toggle_language();
            return Ok(false);
        }
        if self.too_small {
            self.mode = Mode::Browse;
            return Ok(matches!(code, Char('q' | 'Q') | Esc));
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
                        Task::create(self.root, &name, parent)?;
                        self.reload(false, &name)?;
                    }
                    _ => (),
                }
                return Ok(false);
            }
            _ => (),
        }
        self.notice.clear();
        let code = match code {
            Char(c) => Char(c.to_ascii_lowercase()),
            other => other,
        };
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
                if self.policy == Policy::Host {
                    self.policy.enable()?;
                    if self.sample {
                        self.command = demo::command(self.root, self.policy);
                    }
                    let name = self.selected().map(|r| r.name.clone()).unwrap_or_default();
                    self.reload(false, &name)?;
                }
                self.notice = tr(
                    "Offline sandbox on until exit. T reruns checks.",
                    "已开启离线沙箱，退出前一直有效。按 T 重新检查。",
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
                        "No saves yet. Press S to save a workspace.",
                        "还没有存档。选中副本后按 S 存档。",
                    )
                    .into();
                } else {
                    self.mode = Mode::History { entries, index: 0 };
                }
            }
            Char('s' | 'a') if self.selected().is_none() => {
                self.notice = tr(
                    "Press N then Enter to create a workspace.",
                    "先按 N 再回车，创建第一个副本。",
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
                    "No check set. Start with fon tui -- YOUR_COMMAND",
                    "未指定测试命令。请用 fon tui -- 你的测试命令 启动。",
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
            _ => (),
        }
        Ok(false)
    }

    fn interact(&mut self, terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
        loop {
            self.advance()?;
            terminal.draw(|frame| view::draw(frame, self))?;
            if self.busy() && !event::poll(Duration::from_millis(60))? {
                continue;
            }
            match event::read()? {
                Event::Key(key) => match self.key(key) {
                    Ok(true) => return Ok(()),
                    Ok(false) if self.launch.is_some() => return Ok(()),
                    Err(e) => {
                        self.notice = e.to_string();
                        self.mode = Mode::Browse;
                    }
                    _ => (),
                },
                Event::Paste(text) if !self.too_small => match &mut self.mode {
                    Mode::Save(value) => actions::append(value, &text, 48),
                    Mode::Custom(value) => actions::append(value, &text, 4096),
                    Mode::Name { input, .. } | Mode::Restore { input, .. } => {
                        actions::append_id(input, &text)
                    }
                    _ => (),
                },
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
            "Open an interactive terminal to use 'fon tui'.",
            "请在交互式终端中打开 fon tui。",
        )
        .into());
    }
    let mut terminal = ratatui::try_init()?;
    let _ = crossterm::execute!(io::stdout(), event::EnableBracketedPaste);
    let result = run(&mut terminal);
    let _ = crossterm::execute!(io::stdout(), event::DisableBracketedPaste);
    ratatui::restore();
    result
}

pub fn run(root: &Path, sample: bool, cmd: &[&str], mut policy: Policy) -> Result<()> {
    project(root, sample, cmd, false, &mut policy).map(|_| ())
}

fn project(
    root: &Path,
    sample: bool,
    cmd: &[&str],
    from_home: bool,
    policy: &mut Policy,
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
        (example.as_path(), demo::command(&example, *policy))
    } else {
        (root, cmd)
    };
    let mut app = App::new(root, sample, cmd, *policy)?;
    app.from_home = from_home;
    loop {
        let result = session(|terminal| app.interact(terminal));
        *policy = app.policy;
        result?;
        let Some(path) = app.launch.take() else {
            break;
        };
        // Return the real console to the assistant, then rebuild the view from disk.
        let name = app.selected().ok_or("No workspace")?.name.clone();
        let result = actions::launch(root, &name, &path, app.policy);
        app.reload(false, &name)?;
        app.logs = false;
        app.notice = result.unwrap_or_else(|err| err.to_string());
    }
    if sample {
        println!("{} {}", tr("Demo folder:", "演示目录"), root.display());
    }
    Ok(app.back)
}
