mod check;
mod demo;
#[cfg(test)]
mod tests;
mod view;

use crate::{Result, Task, tr};
use check::{Check, Report};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::{
    io::{self, IsTerminal},
    path::Path,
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
    Name { fork: bool, input: String },
}

struct App<'a> {
    root: &'a Path,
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
}

impl<'a> App<'a> {
    fn new(root: &'a Path, sample: bool, command: &'a [&'a str]) -> Result<Self> {
        let mut app = Self {
            root,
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
            match Check::start(&row.task, &row.name, self.command) {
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
        if self.too_small {
            self.mode = Mode::Browse;
            return Ok(matches!(code, Char('q' | 'Q') | Esc));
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
                        let name = input.clone();
                        let fork = *fork;
                        self.mode = Mode::Browse;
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
            Mode::Browse => (),
        }
        self.notice.clear();
        let code = match code {
            Char(c) => Char(c.to_ascii_lowercase()),
            other => other,
        };
        match code {
            Char('q') | Esc => return Ok(true),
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
            Char('n' | 'f') if code == Char('n') || self.selected().is_some() => {
                self.mode = Mode::Name {
                    fork: code == Char('f'),
                    input: String::new(),
                };
            }
            Char('t') if self.command.is_empty() => {
                self.notice = tr(
                    "Start with: fon tui -- cargo test",
                    "请用 fon tui -- cargo test 启动并指定检查命令。",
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
            if let Event::Key(key) = event::read()? {
                match self.key(key) {
                    Ok(true) => return Ok(()),
                    Err(e) => self.notice = e.to_string(),
                    _ => (),
                }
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

pub fn run(root: &Path, sample: bool, cmd: &[&str]) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(tr(
            "Open an interactive terminal to use 'fon tui'.",
            "请在交互式终端中打开 fon tui。",
        )
        .into());
    }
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
        (example.as_path(), demo::command(&example))
    } else {
        (root, cmd)
    };
    let mut app = App::new(root, sample, cmd)?;
    let result = ratatui::try_init()
        .map_err(Into::into)
        .and_then(|mut terminal| app.interact(&mut terminal));
    ratatui::restore();
    if sample {
        println!("{} {}", tr("Demo folder:", "演示目录"), root.display());
    }
    result
}
