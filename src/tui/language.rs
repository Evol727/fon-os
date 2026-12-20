//! Shared modal for Home and the workspace. The original page and its draft
//! stay in place, and only an explicit confirmation updates the preference.
use super::{
    actions::cycle,
    input::{Controls, Target},
    tr,
    view::{ACTIVE, BLUE, DIM, INK, MINT, PANEL, at, fill},
};
use crate::settings::{self, LANGUAGES};
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::Stylize,
    text::Line,
    widgets::{Block, BorderType},
};

#[derive(Default)]
pub(super) struct Picker {
    selected: Option<usize>,
}

impl Picker {
    pub fn open(&self) -> bool {
        self.selected.is_some()
    }

    pub fn handle(&mut self, key: KeyCode, notice: &mut String) -> bool {
        if !self.open() {
            if key != KeyCode::F(2) {
                return false;
            }
            self.selected = Some(settings::current_language_index());
        } else if let Some(language) = self.select(key) {
            *notice = settings::choose_language(language);
        }
        true
    }

    fn select(&mut self, key: KeyCode) -> Option<&'static settings::Language> {
        use KeyCode::*;
        match key {
            Esc => self.selected = None,
            Enter => return self.selected.take().map(|i| &LANGUAGES[i]),
            _ => cycle(self.selected.as_mut()?, LANGUAGES.len(), key),
        }
        None
    }

    pub fn mouse(&mut self, target: Target) -> Option<KeyCode> {
        match target {
            Target::Key(key) => Some(key),
            Target::Row(i) if i < LANGUAGES.len() => {
                self.selected = Some(i);
                None
            }
            _ => None,
        }
    }

    pub fn draw(&self, f: &mut Frame, controls: &mut Controls) {
        let Some(selected) = self.selected else {
            return;
        };
        controls.clear();
        let area = f.area();
        let slots = LANGUAGES.len().min(area.height.saturating_sub(7) as usize);
        let first = (selected + 1).saturating_sub(slots);
        let height = slots as u16 + 7;
        let width = area.width.min(48);
        let panel = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .title(tr(" Select language ", " 选择界面语言 "))
            .fg(MINT)
            .bg(PANEL);
        f.render_widget(block, panel);
        let inside = panel.inner(Margin::new(3, 2));
        for (i, language) in LANGUAGES.iter().enumerate().skip(first).take(slots) {
            let row = Rect::new(inside.x, inside.y + (i - first) as u16, inside.width, 1);
            controls.add(row, Target::Row(i));
            let focused = i == selected;
            if focused {
                fill(f, row, ACTIVE);
            }
            let name = format!("{}  {}", if focused { "▌" } else { " " }, language.name);
            at(
                f,
                row,
                0,
                Line::from(name).fg(if focused { MINT } else { INK }).bold(),
            );
            if i == settings::current_language_index() {
                at(
                    f,
                    row,
                    0,
                    Line::from(tr("✓ Current ", "✓ 当前 "))
                        .fg(BLUE)
                        .right_aligned(),
                );
            }
        }
        at(
            f,
            inside,
            inside.height - 3,
            Line::from(tr("↑ ↓  Choose a language", "↑ ↓  选择语言")).fg(DIM),
        );
        controls.buttons(
            f,
            Rect::new(inside.x, inside.bottom() - 1, inside.width, 1),
            &[
                (KeyCode::Enter, tr("Enter Confirm", "回车 确认")),
                (KeyCode::Esc, tr("Esc Cancel", "Esc 取消")),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;

    #[test]
    fn language_picker_requires_explicit_confirmation() {
        let mut picker = Picker::default();
        let mut notice = String::from("draft");
        let current = settings::current_language_index();
        let other = (current + 1) % LANGUAGES.len();
        assert!(picker.handle(F(2), &mut notice));
        assert_eq!(picker.selected, Some(current));
        assert!(picker.select(Down).is_none());
        assert!(picker.handle(F(2), &mut notice));
        assert_eq!(picker.selected, Some(other));
        assert!(picker.select(Esc).is_none());
        assert!(!picker.open());
        assert_eq!(notice, "draft");
        assert!(picker.handle(F(2), &mut notice));
        assert_eq!(picker.selected, Some(current));
        assert_eq!(picker.mouse(Target::Row(other)), None);
        let confirm = picker.mouse(Target::Key(Enter)).unwrap();
        assert_eq!(picker.select(confirm).unwrap().code, LANGUAGES[other].code);
        assert!(!picker.open());
    }
}
