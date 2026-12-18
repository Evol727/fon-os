use super::{App, KeyCode, Mode, Result, Save, tr};
use crate::agent;
use std::path::{Path, PathBuf};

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
    path: &Path,
    policy: super::Policy,
) -> Result<String> {
    let (save, task, cmd) = agent::prepare(root, name, path, &[])?;
    println!(
        "{} {}   /   {name}   /   {}",
        tr("Saved", "已自动存档"),
        save.id,
        path.display()
    );
    let status = crate::execution::status(policy, &task, cmd, false)?;
    if matches!(status, crate::execution::Outcome::TimedOut(_)) {
        return Ok(format!("{status}  #{}", save.id));
    }
    let msg = if status.success() {
        tr(
            "Assistant finished. Review edits or press L to recover.",
            "助手已退出。请检查改动，按 L 可恢复。",
        )
    } else {
        tr(
            "Assistant stopped with an error. L opens saves.",
            "助手异常退出，按 L 查看存档。",
        )
    };
    Ok(format!("{msg}  #{}", save.id))
}

impl App<'_> {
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
                    let source = source.ok_or("No workspace")?;
                    let name = if input.trim().is_empty() {
                        tr("Quick save", "快速存档")
                    } else {
                        input.trim()
                    };
                    let save = Save::create(self.root, &source, name)?;
                    self.notice = format!(
                        "{}  {}   ·   L  {}",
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
                    self.mode = Mode::Start(path);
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
                    self.mode = Mode::Start(path);
                }
                _ => (),
            },
            Mode::Start(path) => {
                if matches!(key, Char('y' | 'Y')) {
                    self.launch = Some(path.clone());
                }
                self.mode = Mode::Browse;
            }
            _ => (),
        }
        Ok(())
    }
}
