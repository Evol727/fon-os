//! Search only the IDs returned by this lookup. No keystrokes leave the UI.
use super::*;

pub(super) struct Candidates {
    ids: Vec<String>,
    matches: Vec<usize>,
    query: String,
    selected: usize,
}

impl Candidates {
    pub fn new(ids: Vec<String>, current: &str) -> Self {
        let selected = ids.iter().position(|id| id == current).unwrap_or(0);
        Self {
            matches: (0..ids.len()).collect(),
            ids,
            query: String::new(),
            selected,
        }
    }

    fn filter(&mut self) {
        let query = self.query.to_ascii_lowercase();
        self.matches = self
            .ids
            .iter()
            .enumerate()
            .filter(|(_, id)| id.to_ascii_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
        self.selected = 0;
    }

    pub fn paste(&mut self, text: &str) {
        if self.query.len() + text.len() <= 160
            && text.bytes().all(|b| b.is_ascii_graphic())
            && !crate::protection::credential_literal(text)
        {
            self.query.push_str(text);
            self.filter();
        }
    }

    pub fn at(&self, index: usize) -> Option<String> {
        self.matches.get(index).map(|&i| self.ids[i].clone())
    }

    pub fn key(&mut self, key: KeyCode) -> Option<String> {
        match key {
            Enter => return self.at(self.selected),
            Char(c) if c.is_ascii_graphic() => self.paste(&c.to_string()),
            Backspace => {
                self.query.pop();
                self.filter();
            }
            F(5) => {
                self.query.clear();
                self.filter();
            }
            PageUp => self.selected = self.selected.saturating_sub(5),
            PageDown => {
                self.selected = (self.selected + 5).min(self.matches.len().saturating_sub(1))
            }
            _ => cycle(&mut self.selected, self.matches.len(), key),
        }
        None
    }

    pub fn draw(&self, f: &mut Frame, controls: &mut Controls, r: Rect, base: &str) {
        let row = |i| Rect::new(r.x, r.y + i, r.width, 1);
        let width = r.width as usize;
        at(f, r, 1, Line::from(clip(base, width)).fg(DIM));
        let bar = row(3);
        fill(f, bar, SURFACE);
        let search = if self.query.is_empty() {
            tr("Type to filter models", "输入关键词筛选模型")
                .to_string()
                .fg(DIM)
        } else {
            tail(&self.query, width - 22).fg(INK)
        };
        at(
            f,
            bar,
            0,
            Line::from(vec!["  /  ".fg(BLUE).bold(), search, "▏".fg(MINT)]),
        );
        let tally = format!("{} / {}  ", self.matches.len(), self.ids.len());
        at(f, bar, 0, Line::from(tally).fg(BLUE).right_aligned());

        let slots = (r.height - 10) as usize;
        let first = (self.selected + 1).saturating_sub(slots);
        for (i, &id) in self.matches.iter().enumerate().skip(first).take(slots) {
            let line = row(5 + (i - first) as u16);
            let active = self.selected == i;
            if active {
                fill(f, line, ACTIVE);
            }
            let marker = if active { "▌ › " } else { "    " };
            let name = clip(&self.ids[id], width - 5);
            at(
                f,
                line,
                0,
                Line::from(format!("{marker}{name}")).fg(if active { MINT } else { INK }),
            );
            controls.add(line, Target::Row(i));
        }
        if let Some(&id) = self.matches.get(self.selected) {
            let selected = &self.ids[id];
            if selected.len() > width - 5 {
                // Valid IDs are ASCII and at most 160 bytes. Even the minimum
                // 60-column window has room to inspect the entire selection.
                for (i, part) in selected.as_bytes().chunks(width).enumerate() {
                    at(
                        f,
                        r,
                        r.height - 5 + i as u16,
                        Line::from(String::from_utf8_lossy(part)).fg(BLUE),
                    );
                }
            } else {
                at(
                    f,
                    r,
                    r.height - 3,
                    Line::from(tr(
                        "Choose a model that supports tool calls.",
                        "请选择支持工具调用的模型，列表不会验证工具能力。",
                    ))
                    .fg(DIM),
                );
            }
        } else {
            at(
                f,
                r,
                5,
                Line::from(tr(
                    "No matches. F5 clears the filter.",
                    "没有匹配项，按 F5 清空筛选。",
                ))
                .fg(GOLD),
            );
        }
        controls.actions(
            f,
            row(r.height - 2),
            &[
                (Enter, tr("Enter Use ID", "回车 填入")),
                (F(5), tr("F5 Clear", "F5 清空筛选")),
                (Esc, tr("Esc Back", "Esc 返回")),
            ],
        );
        at(
            f,
            r,
            r.height - 1,
            Line::from(tr(
                "↑ ↓ Browse    PgUp PgDn    Home End",
                "↑ ↓ 选择    PgUp PgDn 翻页    Home End 首尾",
            ))
            .fg(DIM),
        );
    }
}
