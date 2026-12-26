//! Shared Studio model picker. The task and its cursor stay behind this
//! dialog. Applying a profile only changes the next permission screen.
mod candidates;
#[cfg(test)]
mod tests;
use super::{
    actions::cycle,
    input::{self, Controls, Target},
    tr,
    view::{ACTIVE, BG, BLUE, DIM, GOLD, INK, MINT, PANEL, SURFACE, at, clip, fill, tail},
};
use crate::{
    Result,
    codex::provider::{Book, Lookup, Profile, Wire},
};
use candidates::Candidates;
use crossterm::event::KeyCode::{self, *};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::Stylize,
    text::Line,
};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Picker {
    dir: Option<PathBuf>,
    book: Book,
    index: Option<usize>,
    edit: Option<Editor>,
    deleting: bool,
    error: String,
}

const BASE: usize = 0;
const KEY: usize = 1;
const MODEL: usize = 2;

#[derive(Default)]
struct Editor {
    original: Option<usize>,
    duplicate: bool,
    temporary: bool,
    wire: Wire,
    values: [String; 3],
    field: usize,
    cursor: usize,
    discovery: Discovery,
    from_list: bool,
}

#[derive(Default)]
enum Discovery {
    #[default]
    Idle,
    Pending(Box<Lookup>),
    Choose(Candidates),
}

impl Editor {
    fn protocol(&self) -> Wire {
        Wire::split(&self.values[BASE]).1.unwrap_or(self.wire)
    }

    fn detect_on_enter(&self) -> bool {
        self.field == KEY && self.values[MODEL].is_empty()
    }

    fn select_model(&mut self, id: String) {
        self.values[MODEL] = id;
        self.focus(MODEL);
        self.discovery = Discovery::Idle;
        self.from_list = true;
    }

    fn poll(&mut self, error: &mut String) {
        let Discovery::Pending(request) = &mut self.discovery else {
            return;
        };
        match request.poll() {
            Ok(None) => (),
            Ok(Some(mut ids)) if ids.len() == 1 && self.values[MODEL].is_empty() => {
                self.select_model(ids.remove(0));
            }
            Ok(Some(ids)) => {
                self.discovery = Discovery::Choose(Candidates::new(ids, &self.values[MODEL]));
            }
            Err(err) => {
                self.discovery = Discovery::Idle;
                *error = err.to_string();
            }
        }
    }

    fn edited(&mut self) {
        if self.from_list {
            if self.field != MODEL {
                self.values[MODEL].clear();
            }
            self.from_list = false;
        }
    }

    fn select_protocol(&mut self, wire: Wire) {
        // Never show an explicit URL whose suffix contradicts the selection.
        let (base, detected) = Wire::split(&self.values[BASE]);
        if detected.is_some_and(|w| w != wire) {
            self.values[BASE] = base.to_owned();
            if self.field == BASE {
                self.cursor = self.cursor.min(self.values[BASE].len());
            }
        }
        self.wire = wire;
    }

    fn focus(&mut self, field: usize) {
        self.field = field;
        self.cursor = self.values[field].len();
    }

    fn key(&mut self, key: KeyCode, error: &mut String) {
        match key {
            Tab | Down | Enter => self.focus((self.field + 1) % 3),
            BackTab | Up => self.focus((self.field + 2) % 3),
            F(4) if cfg!(windows) => self.temporary = !self.temporary,
            F(6) => self.select_protocol(match self.protocol() {
                Wire::Responses => Wire::Chat,
                Wire::Chat => Wire::Messages,
                Wire::Messages => Wire::Responses,
            }),
            F(5) => {
                self.edited();
                self.values[self.field].clear();
                self.cursor = 0;
            }
            Char(c) if !c.is_ascii() || c.is_control() => (),
            _ => {
                let len = self.values[self.field].len();
                input::edit_text(&mut self.values[self.field], &mut self.cursor, key, error);
                if self.values[self.field].len() != len {
                    self.edited();
                }
            }
        }
    }

    fn draw_protocol(&self, f: &mut Frame, controls: &mut Controls, area: Rect) {
        let selected = self.protocol();
        let label = tr(" F6 Switch ", " F6 切换 ");
        let toggle = Rect::new(area.x, area.y, Line::from(label).width() as u16, 1);
        at(f, toggle, 0, Line::from(label).fg(BLUE).bg(SURFACE).bold());
        controls.add(toggle, Target::Key(F(6)));
        let mut x = toggle.right() + 1;
        for (i, wire) in Wire::ALL.iter().copied().enumerate() {
            let name = if wire == Wire::Messages && area.width < 64 {
                "Messages"
            } else {
                wire.label()
            };
            let item = Rect::new(x, area.y, name.len() as u16 + 2, 1);
            let label = Line::from(format!(" {name} "));
            let label = if selected == wire {
                label.fg(BG).bg(MINT).bold()
            } else {
                label.fg(INK).bg(SURFACE)
            };
            at(f, item, 0, label);
            controls.add(item, Target::Row(self.values.len() + i));
            x = item.right() + 1;
        }
    }
}

impl Picker {
    // Only saved settings (including session-only credentials) follow the
    // user across projects. Never copy a pending lookup or an unsaved edit.
    pub fn settings(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            book: self.book.clone(),
            ..Self::default()
        }
    }

    pub fn waiting(&self) -> bool {
        self.edit
            .as_ref()
            .is_some_and(|e| matches!(e.discovery, Discovery::Pending(_)))
    }

    pub fn poll(&mut self) {
        if let Some(e) = &mut self.edit {
            e.poll(&mut self.error);
        }
    }

    pub fn load(dir: Option<PathBuf>) -> Self {
        let Some(path) = dir.as_deref() else {
            return Self::default();
        };
        match Book::read(path) {
            Ok(book) => Self {
                dir,
                book,
                ..Self::default()
            },
            Err(_) => Self::default(), // never overwrite unreadable preferences
        }
    }

    pub fn active(&self) -> Option<&Profile> {
        self.book.active()
    }
    pub fn open(&self) -> bool {
        self.index.is_some()
    }
    pub fn show(&mut self) {
        self.index = Some(self.book.selected.map_or(0, |i| i + 1));
        self.error.clear();
    }

    fn edit(&mut self, original: Option<usize>) {
        let mut editor = Editor {
            original,
            ..Editor::default()
        };
        if let Some(i) = original {
            let p = &self.book.profiles[i];
            editor.temporary = p.session_only();
            editor.wire = p.wire;
            editor.values[MODEL] = p.model.clone();
            editor.values[BASE] = p.base.clone();
            editor.focus(if p.ready() { MODEL } else { KEY });
        }
        self.edit = Some(editor);
    }

    pub fn paste(&mut self, text: &str) {
        let Some(e) = &mut self.edit else { return };
        self.error.clear();
        let text = text.trim();
        match &mut e.discovery {
            Discovery::Pending(_) => return,
            Discovery::Choose(list) => return list.paste(text),
            _ => (),
        }
        if !text.bytes().all(|b| b.is_ascii_graphic())
            || (e.field != KEY && crate::protection::credential_literal(text))
        {
            self.error = tr(
                "Check the field. Paste one value without spaces.",
                "请检查输入框，单次只粘贴一项，不含空格。",
            )
            .into();
            return;
        }
        input::insert_text(&mut e.values[e.field], &mut e.cursor, text, &mut self.error);
        if self.error.is_empty() && !text.is_empty() {
            e.edited();
        }
    }

    pub fn mouse(&mut self, target: Target) -> Option<KeyCode> {
        match target {
            Target::Key(code) => Some(code),
            Target::Row(i) if !self.deleting => {
                if let Some(e) = &mut self.edit {
                    match &mut e.discovery {
                        Discovery::Pending(_) => return None,
                        Discovery::Choose(list) => {
                            if let Some(id) = list.at(i) {
                                e.select_model(id);
                            }
                            return None;
                        }
                        _ => (),
                    }
                    if i < e.values.len() {
                        e.focus(i);
                    } else if let Some(&wire) = Wire::ALL.get(i - e.values.len()) {
                        self.error.clear();
                        e.select_protocol(wire);
                    }
                } else {
                    self.index = Some(i);
                }
                None
            }
            _ => None,
        }
    }

    // True only when the caller needs to use a newly confirmed selection.
    pub fn handle(&mut self, key: KeyCode) -> bool {
        self.error.clear();
        match self.change(key) {
            Ok(changed) => changed,
            Err(err) => {
                self.error = err.to_string();
                false
            }
        }
    }

    fn change(&mut self, key: KeyCode) -> Result<bool> {
        let Some(index) = self.index else {
            return Ok(false);
        };
        let count = self.book.profiles.len();
        let row = index.checked_sub(1).filter(|i| *i < count);
        let mut next;
        if self.deleting {
            self.deleting = false;
            if !matches!(key, Char('y' | 'Y')) {
                return Ok(false);
            }
            let i = row.ok_or("No profile")?;
            next = self.book.clone();
            next.profiles.remove(i);
            next.selected = next
                .selected
                .filter(|s| *s != i)
                .map(|s| if s > i { s - 1 } else { s });
        } else if let Some(e) = &mut self.edit {
            match &mut e.discovery {
                Discovery::Pending(_) | Discovery::Choose(_) if key == Esc => {
                    e.discovery = Discovery::Idle;
                    return Ok(false);
                }
                Discovery::Pending(_) => return Ok(false),
                Discovery::Choose(list) => {
                    if let Some(id) = list.key(key) {
                        e.select_model(id);
                    }
                    return Ok(false);
                }
                _ => (),
            }
            let old = e.original.map(|i| &self.book.profiles[i]);
            if key == F(7) || (key == Enter && e.detect_on_enter()) {
                let request = Lookup::start(&e.values[BASE], &e.values[KEY], old, e.wire)?;
                e.discovery = Discovery::Pending(Box::new(request));
                return Ok(false);
            }
            match key {
                Esc => {
                    self.edit = None;
                    return Ok(false);
                }
                Enter if e.field == MODEL || e.field == KEY => (),
                F(9) => (),
                _ => {
                    e.key(key, &mut self.error);
                    return Ok(false);
                }
            }
            let [base, key, model] = &e.values;
            if model.is_empty() {
                return Err(tr(
                    "Press F7 to find models or enter an ID.",
                    "请按 F7 检测模型，或手动输入模型 ID。",
                )
                .into());
            }
            next = self.book.clone();
            let p = Profile::new_with_wire(model, base, key, old, e.wire)?;
            #[cfg(windows)]
            let p = {
                let mut p = p;
                p.remember(!e.temporary)?;
                p
            };
            if let Some(i) = e.original.filter(|_| !e.duplicate) {
                next.profiles[i] = p;
                next.selected = Some(i);
            } else {
                next.selected = Some(count);
                next.profiles.push(p);
            }
        } else {
            match key {
                Esc | F(8) => {
                    self.index = None;
                    return Ok(false);
                }
                Char('n' | 'N') => {
                    self.edit(None);
                    return Ok(false);
                }
                Enter if index == count + 1 => {
                    self.edit(None);
                    return Ok(false);
                }
                Char('e' | 'E') if row.is_some() => {
                    self.edit(row);
                    return Ok(false);
                }
                Char('d' | 'D') if row.is_some() => {
                    self.edit(row);
                    if let Some(e) = &mut self.edit {
                        e.duplicate = true;
                        e.values[MODEL].clear();
                        e.focus(MODEL);
                    }
                    return Ok(false);
                }
                Delete if row.is_some() => {
                    self.deleting = true;
                    return Ok(false);
                }
                Enter => {
                    next = self.book.clone();
                    next.selected = row;
                    if next.active().is_some_and(|p| !p.ready()) {
                        self.edit(row);
                        return Ok(false);
                    }
                }
                _ => {
                    cycle(self.index.as_mut().unwrap(), count + 2, key);
                    return Ok(false);
                }
            }
        }
        if let Some(dir) = self.dir.as_deref() {
            next.save(dir)?;
        } else if next.selected.is_some() || !next.profiles.is_empty() {
            return Err(tr(
                "Settings unavailable. Existing file kept.",
                "无法读取设置目录，原有文件已保留。",
            )
            .into());
        }
        self.book = next;
        self.edit = None;
        self.index = None;
        Ok(true)
    }

    pub fn draw(&self, f: &mut Frame, controls: &mut Controls) {
        let Some(index) = self.index else { return };
        controls.clear();
        let area = f.area();
        let width = area.width.min(88);
        let height = area.height.min(if self.edit.is_some() {
            21
        } else {
            (15 + 2 * self.book.profiles.len() as u16).clamp(17, 29)
        });
        let panel = Rect::new(
            (area.width - width) / 2,
            (area.height - height) / 2,
            width,
            height,
        );
        fill(f, area, BG);
        fill(f, panel, PANEL);
        let r = panel.inner(Margin::new(3, 1));
        let row = |i| Rect::new(r.x, r.y + i, r.width, 1);
        let title = match &self.edit {
            Some(e) if matches!(e.discovery, Discovery::Choose(_)) => {
                tr("Choose a model", "选择模型")
            }
            Some(e) if matches!(e.discovery, Discovery::Pending(_)) => {
                tr("Finding models…", "正在检测模型…")
            }
            Some(e) if e.duplicate => tr("Add model on this API", "同一 API 添加模型"),
            Some(e) if e.original.is_some() => tr("Edit model", "编辑模型"),
            Some(_) => tr("Connect a model", "接入模型"),
            None => tr("Models & API", "模型与 API"),
        };
        at(
            f,
            r,
            0,
            Line::from(vec![
                " mOne ".fg(BG).bg(MINT).bold(),
                format!("   {title}").fg(INK).bold(),
            ]),
        );
        let mode = match self.edit.as_ref().map(Editor::protocol) {
            Some(Wire::Responses) => tr("Codex · Direct", "Codex · 直连"),
            Some(_) => tr("Codex · Local bridge", "Codex · 本机转换"),
            None => tr("Local Codex", "本机 Codex"),
        };
        at(
            f,
            Rect::new(r.right() - 20, r.y, 20, 1),
            0,
            Line::from(mode).fg(BLUE).right_aligned(),
        );
        let mut primary = vec![];
        let mut secondary = vec![];
        if let Some(e) = &self.edit {
            let (base, _) = Wire::split(&e.values[BASE]);
            match &e.discovery {
                Discovery::Choose(list) => return list.draw(f, controls, r, base),
                Discovery::Pending(_) => {
                    at(
                        f,
                        r,
                        1,
                        Line::from(tr(
                            "Fetching IDs only. No code or task is sent.",
                            "只查询模型列表，不发送代码或任务内容。",
                        ))
                        .fg(DIM),
                    );
                    let url = format!("GET {base}/models");
                    for (i, part) in url.as_bytes().chunks(r.width as usize).enumerate() {
                        at(
                            f,
                            r,
                            2 + i as u16,
                            Line::from(String::from_utf8_lossy(part)).fg(BLUE),
                        );
                    }
                    controls.actions(
                        f,
                        row(r.height - 1),
                        &[
                            (Esc, tr("Esc Cancel", "Esc 取消检测")),
                            (F(3), tr("F3 Offline", "F3 锁定离线")),
                        ],
                    );
                    return;
                }
                _ => (),
            }
            at(
                f,
                r,
                1,
                Line::from(tr(
                    "Paste a full endpoint or select the API format.",
                    "粘贴完整接口地址可识别协议，也可以手动切换。",
                ))
                .fg(DIM),
            );
            let protocol_y = if r.height >= 16 { 3 } else { 2 };
            e.draw_protocol(f, controls, row(protocol_y));
            let old = e.original.map(|i| &self.book.profiles[i]);
            let key_hint = if old.is_some_and(|p| p.has_key() && p.base == base) {
                tr("Blank keeps current key", "留空沿用当前密钥")
            } else {
                tr(
                    "Key only · optional for loopback",
                    "只填密钥 · 本机免鉴权服务可留空",
                )
            };
            let fields = [
                ("Base URL", "https://api.example.com/v1"),
                ("API Key", key_hint),
                (
                    tr("Model ID", "模型 ID"),
                    tr(
                        "F7 Find models or type an ID",
                        "F7 自动检测，或手动输入模型 ID",
                    ),
                ),
            ];
            let gap = if r.height >= 18 { 3 } else { 2 };
            for (i, (label, hint)) in fields.iter().enumerate() {
                let line = row(protocol_y + 2 + gap * i as u16);
                let active = e.field == i;
                let color = if active { MINT } else { DIM };
                fill(f, line, if active { ACTIVE } else { SURFACE });
                at(
                    f,
                    line,
                    0,
                    Line::from(format!(" {}  {label}", if active { "›" } else { " " }))
                        .fg(color)
                        .bold(),
                );
                let value = if i == KEY {
                    "•".repeat(e.values[i].len())
                } else {
                    e.values[i].clone()
                };
                let w = line.width as usize - 16;
                let shown = if value.is_empty() {
                    Line::from(clip(hint, w)).fg(DIM)
                } else if active {
                    let caret = if i == KEY {
                        e.cursor * "•".len()
                    } else {
                        e.cursor
                    };
                    let (left, right) = value.split_at(caret);
                    Line::from(vec![
                        tail(left, w - 1).fg(INK),
                        "▏".fg(MINT),
                        clip(right, w).fg(INK),
                    ])
                } else {
                    Line::from(clip(&value, w)).fg(INK)
                };
                at(
                    f,
                    Rect::new(line.x + 15, line.y, line.width - 16, 1),
                    0,
                    shown,
                );
                controls.add(line, Target::Row(i));
            }
            if gap == 3 {
                let path = e.protocol().path();
                let host = if base.is_empty() {
                    "https://api.example.com/v1"
                } else {
                    base
                };
                let url = format!("{}{}", clip(host, r.width as usize - 4 - path.len()), path);
                at(f, r, 6, Line::from(vec!["  → ".fg(BLUE), url.fg(DIM)]));
                at(
                    f,
                    r,
                    9,
                    Line::from(tr(
                        "  Key only, without the Bearer prefix.",
                        "  只填密钥，无需加 Bearer 前缀。",
                    ))
                    .fg(DIM),
                );
                at(
                    f,
                    r,
                    12,
                    if e.from_list {
                        Line::from(tr(
                            "  Model found. F9 saves your choice.",
                            "  已填入检测到的模型，按 F9 保存。",
                        ))
                        .fg(MINT)
                    } else {
                        Line::from(tr(
                            "  Choose a model with tool calling.",
                            "  请选择支持工具调用的模型。",
                        ))
                        .fg(DIM)
                    },
                );
            }
            let protection = if cfg!(windows) && !e.temporary {
                tr(
                    "Windows encrypts the key · re-enter for a new URL",
                    "Windows 账户加密保存密钥 · 更换地址需重新输入",
                )
            } else {
                tr(
                    "Keys last until exit · URL and model are saved",
                    "密钥仅本次有效 · 退出后保留地址和模型",
                )
            };
            at(f, r, r.height - 5, Line::from(protection).fg(BLUE));
            at(
                f,
                r,
                r.height - 4,
                Line::from(tr(
                    "Find sends your key to this API's /models only.",
                    "检测会携带密钥查询该地址的 /models，保存不联网。",
                ))
                .fg(DIM),
            );
            let detect = if e.detect_on_enter() {
                (F(7), tr("Enter/F7 Find", "回车/F7 检测模型"))
            } else {
                (F(7), tr("F7 Find models", "F7 检测模型"))
            };
            let save = (F(9), tr("F9 Save & use", "F9 保存并使用"));
            if e.values[MODEL].is_empty() {
                primary.extend([detect, save]);
            } else {
                primary.extend([save, detect]);
            }
            primary.push((Esc, tr("Esc Cancel", "Esc 取消")));
            secondary.extend([
                (Tab, tr("Tab Next", "Tab 下一项")),
                (F(5), tr("F5 Clear", "F5 清空此项")),
            ]);
            if cfg!(windows) {
                secondary.push((
                    F(4),
                    if e.temporary {
                        tr("F4 Remember key", "F4 加密记住密钥")
                    } else {
                        tr("F4 Session only", "F4 密钥仅本次")
                    },
                ));
            }
        } else {
            at(
                f,
                r,
                1,
                Line::from(tr(
                    "Choose the model Codex uses for new tasks.",
                    "选择后用于新任务，仍由 Codex 读写文件和调用工具。",
                ))
                .fg(DIM),
            );
            let slots = ((r.height - 7) / 2) as usize;
            let first = (index + 1).saturating_sub(slots);
            for i in (first..self.book.profiles.len() + 2).take(slots) {
                let line = row(3 + 2 * (i - first) as u16);
                let selected = i == index;
                let current = i == self.book.selected.map_or(0, |j| j + 1);
                if selected {
                    fill(f, line, ACTIVE);
                }
                let (name, detail, protocol) = match i {
                    0 => ("ChatGPT", tr("Codex sign-in", "Codex 本机登录"), None),
                    i if i > self.book.profiles.len() => (
                        tr("＋ Connect a model", "＋ 接入模型"),
                        tr("New API", "新增 API"),
                        None,
                    ),
                    _ => {
                        let p = &self.book.profiles[i - 1];
                        (p.model.as_str(), p.base.as_str(), Some(p.wire))
                    }
                };
                let mut left = r.width / 2;
                let mut right = left;
                if let Some(wire) = protocol {
                    let narrow = r.width < 72;
                    let label = match wire {
                        Wire::Chat if narrow => "Chat",
                        Wire::Messages if narrow => "Messages",
                        _ => wire.label(),
                    };
                    let middle = if narrow { 11 } else { 20 };
                    left = (r.width - middle) / 2;
                    right = r.width - middle - left;
                    at(
                        f,
                        Rect::new(line.x + left, line.y, middle, 1),
                        0,
                        Line::from(label).fg(if selected { BLUE } else { DIM }),
                    );
                }
                at(
                    f,
                    line,
                    0,
                    Line::from(vec![
                        if selected {
                            "▌ ".fg(MINT)
                        } else {
                            "  ".into()
                        },
                        if current {
                            "● ".fg(MINT)
                        } else {
                            "  ".into()
                        },
                        clip(name, left as usize - 5)
                            .fg(if selected { MINT } else { INK })
                            .bold(),
                    ]),
                );
                at(
                    f,
                    Rect::new(line.right() - right, line.y, right, 1),
                    0,
                    Line::from(format!("{} ", clip(detail, right as usize - 2)))
                        .fg(if selected { INK } else { DIM })
                        .right_aligned(),
                );
                controls.add(line, Target::Row(i));
            }
            let custom = index > 0 && index <= self.book.profiles.len();
            if self.deleting {
                at(
                    f,
                    r,
                    r.height - 4,
                    Line::from(tr(
                        "Delete this profile and its saved key?",
                        "删除选中的模型配置和已保存的密钥？",
                    ))
                    .fg(GOLD),
                );
                primary.extend([
                    (Char('y'), tr("Y Delete", "Y 确认删除")),
                    (Esc, tr("Esc Cancel", "Esc 取消")),
                ]);
            } else {
                primary.extend([
                    (Enter, tr("Enter Select", "回车 选择")),
                    (Char('n'), tr("N Add", "N 新增")),
                    (Esc, tr("Esc Back", "Esc 返回")),
                ]);
                if custom {
                    secondary.extend([
                        (Char('e'), tr("E Edit API", "E 编辑 API")),
                        (Char('d'), tr("D Same API", "D 同 API 新增")),
                        (Delete, tr("Del Delete", "Del 删除")),
                    ]);
                }
                let missing = custom && !self.book.profiles[index - 1].ready();
                let hint = if missing {
                    tr(
                        "Enter to add a key for this session",
                        "按回车为本次会话补充密钥",
                    )
                } else {
                    tr(
                        "● Current   ↑ ↓ Browse   Confirm before sending",
                        "● 当前模型    ↑ ↓ 选择    每次发送前仍需确认",
                    )
                };
                at(
                    f,
                    r,
                    r.height - 4,
                    Line::from(hint).fg(if missing { GOLD } else { DIM }),
                );
            }
        }
        if !self.error.is_empty() {
            at(
                f,
                r,
                r.height - 3,
                Line::from(clip(&self.error, r.width as usize)).fg(GOLD),
            );
        } else if self.dir.is_none() {
            at(
                f,
                r,
                r.height - 3,
                Line::from(tr(
                    "Cannot read model settings.",
                    "无法读取模型配置，无法保存。",
                ))
                .fg(GOLD),
            );
        }
        controls.actions(f, row(r.height - 2), &primary);
        controls.buttons(f, row(r.height - 1), &secondary);
    }
}
