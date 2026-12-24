use super::view::{BG, DIM, EDGE, INK, MINT, SURFACE, at};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::{Margin, Position, Rect},
    style::Stylize,
    text::Line,
    widgets::{Block, BorderType, Paragraph, Wrap},
};

// Both Studio editors use byte offsets on character boundaries. Refuse a
// whole oversized paste so the approved task never silently loses its tail.
pub(super) fn insert_text(value: &mut String, cursor: &mut usize, text: &str, notice: &mut String) {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();
    if clean.chars().count() + value.chars().count() > 8000 {
        *notice = super::tr(
            "Up to 8000 characters. Text not inserted.",
            "最多 8000 个字符，未插入超长内容。",
        )
        .into();
        return;
    }
    value.insert_str(*cursor, &clean);
    *cursor += clean.len();
}

pub(super) fn edit_text(value: &mut String, cursor: &mut usize, key: KeyCode, notice: &mut String) {
    use KeyCode::*;
    match key {
        Char(c) => insert_text(value, cursor, &c.to_string(), notice),
        Backspace | Left if *cursor > 0 => {
            let pos = value[..*cursor].char_indices().next_back().unwrap().0;
            if key == Backspace {
                value.drain(pos..*cursor);
            }
            *cursor = pos;
        }
        Delete if *cursor < value.len() => {
            value.remove(*cursor);
        }
        Right if *cursor < value.len() => {
            *cursor += value[*cursor..].chars().next().unwrap().len_utf8()
        }
        Home => *cursor = 0,
        End => *cursor = value.len(),
        _ => (),
    }
}

pub(super) fn field(f: &mut Frame, area: Rect, focused: bool) -> Rect {
    f.render_widget(
        Block::bordered()
            .border_type(BorderType::Rounded)
            .bg(SURFACE)
            .fg(if focused { EDGE } else { DIM }),
        area,
    );
    area.inner(Margin::new(2, 1))
}

/// Keep the caret visible when a long task wraps across multiple lines.
pub(super) fn editor(f: &mut Frame, area: Rect, text: &str, cursor: usize, placeholder: &str) {
    let (before, after) = text.split_at(cursor);
    let wrap = Wrap { trim: false };
    let viewport = Rect::new(area.x + 2, area.y, area.width - 2, area.height);
    let scroll = Paragraph::new(format!("{before}▏"))
        .wrap(wrap)
        .line_count(viewport.width)
        .saturating_sub(viewport.height as usize);
    let body = if text.is_empty() {
        Paragraph::new(Line::from(vec!["▏".fg(MINT), placeholder.fg(DIM)]))
    } else {
        Paragraph::new(format!("{before}▏{after}")).fg(INK)
    };
    at(f, area, 0, Line::from("›").fg(MINT).bold());
    f.render_widget(body.wrap(wrap).scroll((scroll as u16, 0)), viewport);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Key(KeyCode),
    Row(usize),
    Favorite(usize),
    Logs(bool),
}

/// Built from the rendered cells each frame. Dialogs replace the entire map.
#[derive(Default)]
pub(super) struct Controls {
    regions: Vec<(Rect, Target)>,
    pub detail: Option<Rect>,
}

impl Controls {
    #[cfg(test)]
    pub fn click(&self, target: Target) -> MouseEvent {
        let (rect, _) = self
            .regions
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap_or_else(|| panic!("missing rendered control {target:?}"));
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + rect.width / 2,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }
    }

    pub fn clear(&mut self) {
        self.regions.clear();
        self.detail = None;
    }

    pub fn add(&mut self, rect: Rect, target: Target) {
        self.regions.push((rect, target));
    }

    pub fn buttons(&mut self, f: &mut Frame, area: Rect, buttons: &[(KeyCode, &str)]) {
        self.shortcut_row(f, area, buttons, false)
    }

    pub fn actions(&mut self, f: &mut Frame, area: Rect, buttons: &[(KeyCode, &str)]) {
        self.shortcut_row(f, area, buttons, true)
    }

    fn shortcut_row(
        &mut self,
        f: &mut Frame,
        area: Rect,
        buttons: &[(KeyCode, &str)],
        primary: bool,
    ) {
        let mut x = area.x;
        for &(key, text) in buttons {
            let button = if primary && x == area.x {
                Line::from(format!(" {text} ")).fg(BG).bg(MINT).bold()
            } else if let Some((shortcut, label)) = text.split_once(' ') {
                Line::from(vec![
                    format!(" {shortcut} ").fg(MINT).bg(SURFACE).bold(),
                    format!("{label} ").fg(INK),
                ])
            } else {
                Line::from(format!(" {text} ")).fg(MINT).bg(SURFACE).bold()
            };
            let width = button.width() as u16;
            if x.saturating_add(width) > area.right() {
                break;
            }
            let rect = Rect::new(x, area.y, width, 1);
            f.render_widget(button, rect);
            self.add(rect, Target::Key(key));
            x += width + 1;
        }
    }

    pub fn hit(&self, mouse: MouseEvent) -> Option<Target> {
        use KeyCode::{Left, Right};
        use MouseEventKind::*;
        let point = Position::new(mouse.column, mouse.row);
        match mouse.kind {
            Down(MouseButton::Left) => self
                .regions
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(point))
                .map(|(_, target)| *target),
            ScrollUp | ScrollDown => {
                let up = mouse.kind == ScrollUp;
                let key = if self.detail.is_some_and(|r| r.contains(point)) {
                    if up { Left } else { Right }
                } else if up {
                    KeyCode::Up
                } else {
                    KeyCode::Down
                };
                Some(Target::Key(key))
            }
            _ => None,
        }
    }
}

// Only normalize shortcuts. Committed text in a title, path or name stays literal.
pub(super) fn shortcut(code: KeyCode) -> KeyCode {
    use KeyCode::*;
    match code {
        F(4) => Char('n'),
        F(5) => Char('s'),
        F(6) => Char('l'),
        F(7) => Char('a'),
        F(8) => Char('t'),
        Char(c @ ('Ａ'..='Ｚ' | 'ａ'..='ｚ')) => {
            Char(((c as u32 - 0xfee0) as u8 as char).to_ascii_lowercase())
        }
        Char(c) => Char(c.to_ascii_lowercase()),
        other => other,
    }
}

pub(super) fn key_event(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
