use super::{App, KeyCode, Mode, Result, Save, tr};
use crate::agent;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) enum Assistant {
    Standard(PathBuf),
    OnlineCodex(PathBuf),
}

impl Assistant {
    pub fn path(&self) -> &Path {
        match self {
            Self::Standard(path) | Self::OnlineCodex(path) => path,
        }
    }

    pub(super) fn settings(
        &self,
        access: super::Access,
    ) -> Result<(super::Policy, &'static [&'static str])> {
        match self {
            Self::Standard(_) => Ok((access.commands, &[])),
            Self::OnlineCodex(path) => {
                if !access.offer_codex || agent::resolve("codex").as_ref() != Some(path) {
                    return Err(tr(
                        "Codex unavailable or changed. Review the program again.",
                        "联网 Codex 不可用或路径已变化，请重新核对。",
                    )
                    .into());
                }
                Ok((
                    super::Policy::Host,
                    &[
                        "--sandbox",
                        "workspace-write",
                        "--ask-for-approval",
                        "on-request",
                    ],
                ))
            }
        }
    }
}

pub(super) fn append(value: &mut String, text: &str, max: usize) {
    let room = max.saturating_sub(value.chars().count());
    value.extend(text.chars().filter(|c| !c.is_control()).take(room));
}

pub(super) fn append_id(value: &mut String, text: &str) {
    let room = 48usize.saturating_sub(value.len());
    value.extend(
        text.chars()
            .filter(|&c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(room),
    );
}

pub(super) fn cycle(index: &mut usize, count: usize, key: KeyCode) {
    if count > 0 {
        *index = match key {
            KeyCode::Up => (*index + count - 1) % count,
            KeyCode::Down => (*index + 1) % count,
            KeyCode::Home => 0,
            KeyCode::End => count - 1,
            _ => *index,
        };
    }
}

pub(super) fn launch(
    root: &Path,
    name: &str,
    assistant: Assistant,
    access: super::Access,
) -> Result<String> {
    let (policy, args) = assistant.settings(access)?;
    let path = assistant.path();
    let (save, task, cmd) = agent::prepare(root, name, path, args)?;
    #[cfg(windows)]
    let cmd = {
        let mut cmd = cmd;
        if matches!(assistant, Assistant::OnlineCodex(_)) {
            agent::desktop_codex(&mut cmd);
        }
        cmd
    };
    println!(
        "{} {}   /   {name}   /   {}",
        tr("Saved", "已自动存档"),
        save.id,
        path.display()
    );
    let status = crate::execution::status(policy, &task, cmd, crate::execution::Purpose::Task)?;
    if matches!(status, crate::execution::Outcome::TimedOut(_)) {
        return Ok(format!("{status}  #{}", save.id));
    }
    let msg = if status.success() {
        tr(
            "Assistant closed. Review edits or load with F6.",
            "助手已退出。请检查改动，按 F6 可读档。",
        )
    } else {
        tr(
            "Assistant stopped with an error. F6 opens saves.",
            "助手异常退出，按 F6 查看存档。",
        )
    };
    Ok(format!("{msg}  #{}", save.id))
}

impl App<'_> {
    pub(super) fn open_relay(&mut self) -> Result<()> {
        let row = self
            .selected()
            .ok_or(tr("No workspace", "请先选择副本。"))?;
        let entries = crate::relay::Endpoint::open(&row.task)?.entries()?;
        self.mode = Mode::Relay {
            entries,
            offset: 0,
            limit: 0,
        };
        Ok(())
    }

    pub(super) fn next_name(&self) -> String {
        for i in 0..=self.rows.len() {
            let hint = if i < 26 {
                ((b'A' + i as u8) as char).to_string()
            } else {
                format!("work-{}", i + 1)
            };
            if !self.rows.iter().any(|r| r.name.eq_ignore_ascii_case(&hint)) {
                return hint;
            }
        }
        unreachable!("more candidates than workspaces")
    }

    pub(super) fn choose_agent(&mut self) {
        let paths: Vec<Option<PathBuf>> = agent::TOOLS
            .iter()
            .map(|(_, bin)| agent::resolve(bin))
            .collect();
        let index = paths
            .iter()
            .position(Option::is_some)
            .unwrap_or(paths.len());
        self.mode = Mode::Agents { paths, index };
    }

    pub(super) fn action_key(&mut self, key: KeyCode) -> Result<()> {
        use KeyCode::*;
        if key == Esc {
            self.mode = Mode::Browse;
            return Ok(());
        }
        let default_name = self.next_name();
        let source = self.selected().map(|row| row.name.clone());
        match &mut self.mode {
            Mode::Relay { offset, limit, .. } => match key {
                F(9) => self.open_relay()?,
                Up | PageUp => *offset = offset.saturating_sub(if key == Up { 1 } else { 6 }),
                Down | PageDown => {
                    *offset = offset
                        .saturating_add(if key == Down { 1 } else { 6 })
                        .min(*limit)
                }
                Home => *offset = 0,
                End => *offset = *limit,
                Enter => {
                    let targets = self
                        .rows
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != self.selected)
                        .map(|(_, r)| r.name.clone())
                        .collect();
                    self.mode = Mode::Compose {
                        targets,
                        index: 0,
                        text: String::new(),
                    };
                }
                _ => (),
            },
            Mode::Compose {
                targets,
                index,
                text,
            } => match key {
                Tab => *index = (*index + 1) % (targets.len() + 1),
                BackTab => *index = (*index + targets.len()) % (targets.len() + 1),
                Char(c) => append(text, &c.to_string(), 512),
                Backspace => {
                    text.pop();
                }
                Enter => {
                    let row = &self.rows[self.selected];
                    let endpoint = crate::relay::Endpoint::open(&row.task)?;
                    if *index == 0 {
                        endpoint.write("share", &format!("note-{}", row.name), text)?;
                    } else {
                        endpoint.write("send", &targets[*index - 1], text)?;
                    }
                    self.mode = Mode::Browse;
                    self.notice = tr(
                        "Conclusion sent. F9 opens collaboration.",
                        "结论已发送。按 F9 查看协作。",
                    )
                    .into();
                }
                _ => (),
            },
            Mode::Test => {
                self.mode = Mode::Browse;
                if matches!(key, Char('y' | 'Y')) {
                    self.command = &["cargo", "test"];
                    self.reload(true, source.as_deref().unwrap_or(""))?;
                }
            }
            Mode::Save(input) => match key {
                Char(c) => append(input, &c.to_string(), 48),
                Backspace => {
                    input.pop();
                }
                Enter => {
                    let source = source.ok_or(tr("No workspace", "请先选择一个工作区。"))?;
                    let name = if input.trim().is_empty() {
                        tr("Quick save", "快速存档")
                    } else {
                        input.trim()
                    };
                    let save = Save::create(self.root, &source, name)?;
                    self.notice = format!(
                        "{}  {}   ·   F6  {}",
                        tr("Saved", "已存档"),
                        save.name,
                        tr("History", "读档")
                    );
                    self.mode = Mode::Browse;
                }
                _ => (),
            },
            Mode::History { entries, index } => match key {
                Enter => {
                    self.mode = Mode::Restore {
                        entry: entries[*index].clone(),
                        input: String::new(),
                    }
                }
                _ => cycle(index, entries.len(), key),
            },
            Mode::Restore { entry, input } => match key {
                Char(c) => append_id(input, &c.to_string()),
                Backspace => {
                    input.pop();
                }
                Enter => {
                    let target = if input.is_empty() {
                        default_name
                    } else {
                        input.clone()
                    };
                    entry.load(self.root, &target)?;
                    self.mode = Mode::Browse;
                    self.reload(false, &target)?;
                    self.logs = false;
                    self.notice = format!(
                        "{} {target}  ·  {}",
                        tr("Restored to", "已读档到"),
                        tr("Other files untouched", "原项目和其他副本未变")
                    );
                }
                _ => (),
            },
            Mode::Agents { paths, index } => match key {
                Enter if *index == paths.len() => self.mode = Mode::Custom(String::new()),
                Enter => {
                    let path = paths[*index].clone().ok_or(tr(
                        "CLI unavailable. Install it or choose a custom path.",
                        "未找到工具。请先安装，或选择自定义路径。",
                    ))?;
                    self.mode = Mode::Start(
                        if self.access.offer_codex && agent::TOOLS[*index].1 == "codex" {
                            Assistant::OnlineCodex(path)
                        } else {
                            Assistant::Standard(path)
                        },
                    );
                }
                _ => cycle(index, paths.len() + 1, key),
            },
            Mode::Custom(input) => match key {
                Char(c) => append(input, &c.to_string(), 4096),
                Backspace => {
                    input.pop();
                }
                Enter => {
                    let path = agent::resolve(input.trim().trim_matches('"')).ok_or(tr(
                        "Program not found. Use its full path or PATH name.",
                        "未找到程序，请用完整路径或 PATH 中的命令名。",
                    ))?;
                    self.mode = Mode::Start(Assistant::Standard(path));
                }
                _ => (),
            },
            Mode::Start(assistant) => {
                if matches!(key, Char('y' | 'Y')) {
                    self.launch = Some(assistant.clone());
                }
                self.mode = Mode::Browse;
            }
            _ => (),
        }
        Ok(())
    }
}
