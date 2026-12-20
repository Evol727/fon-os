use super::view::{ACTIVE, INK, MINT};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Stylize,
    text::Line,
};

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
        let mut x = area.x;
        for &(key, text) in buttons {
            let button = Line::from(format!(" {text} ")).fg(INK).bg(ACTIVE);
            let width = button.width() as u16;
            if x.saturating_add(width) > area.right() {
                break;
            }
            let rect = Rect::new(x, area.y, width, 1);
            f.render_widget(
                if x == area.x {
                    button.fg(MINT).bold()
                } else {
                    button
                },
                rect,
            );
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
