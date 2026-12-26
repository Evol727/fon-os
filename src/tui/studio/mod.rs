//! The short path through Studio. The advanced workspace manager still owns
//! manual forks, history, collaboration and interactive assistant sessions.
#[cfg(windows)]
pub(crate) mod desktop;
mod job;
mod screen;
#[cfg(test)]
mod tests;

use super::{
    Access, Controls, Target, actions, input, language, models, projects::Projects, session, smart,
};
use crate::{Result, Task, agent, codex::provider::Profile, save::Save, snapshot, tr, workspace};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, PartialEq)]
enum Agent {
    ChatGpt(PathBuf),
    Custom(PathBuf, Profile),
    Isolated(PathBuf),
    Inspect,
    Demo,
}
impl Agent {
    fn online(&self) -> bool {
        matches!(
            self,
            Self::ChatGpt(_) | Self::Custom(..) | Self::Isolated(_)
        )
    }

    fn profile(&self) -> Option<&Profile> {
        if let Self::Custom(_, profile) = self {
            Some(profile)
        } else {
            None
        }
    }

    fn available(access: Access, demo: bool) -> Vec<Self> {
        if demo {
            return vec![Self::Demo];
        }
        let mut choices = Vec::new();
        if access.can_request_network {
            if let Some(path) = agent::local_codex() {
                choices.push(Self::ChatGpt(path));
            }
            if let Some(path) = agent::isolated_codex() {
                choices.push(Self::Isolated(path));
            }
        }
        choices.push(Self::Inspect);
        choices
    }

    fn title(&self) -> &str {
        match self {
            Self::Custom(_, p) => &p.model,
            Self::ChatGpt(_) => tr("Codex · ChatGPT login", "Codex · ChatGPT 登录"),
            Self::Isolated(_) => tr("Codex · mOne sandbox (API)", "Codex · mOne 隔离运行 (API)"),
            Self::Inspect => tr("Offline checks", "本地检查"),
            Self::Demo => tr("Demo · local script", "演示 · 本地脚本"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Write,
    Agents,
    Chats,
    Consent,
    Running,
    Results,
    Diff,
    Log,
    Apply,
    Discard,
    Applied,
}

#[derive(PartialEq, Debug)]
enum Exit {
    Home,
    Advanced,
    Assistants,
    Quit,
}

struct Desk {
    root: PathBuf,
    project_label: String,
    name: String,
    base: String,
    local: bool,
    stamp: std::time::SystemTime,
    access: Access,
    agent: Agent,
    choices: Vec<Agent>,
    last_reply: String,
    include_reply: bool,
    index: usize,
    page: Page,
    prompt: String,
    cursor: usize,
    save: Option<Save>,
    job: Option<job::Job>,
    coach: Option<smart::Panel>,
    events: Vec<&'static str>,
    outcome: Option<job::Outcome>,
    changed_this_turn: bool,
    error: String,
    notice: String,
    patch: Vec<u8>,
    blocked: bool,
    scroll: u16,
    limit: u16,
    controls: Controls,
    language: language::Picker,
    models: models::Picker,
    confirmed_visible: bool,
}

fn next_name(rows: &[(String, Task)]) -> String {
    workspace::unused_name(rows.iter().map(|(name, _)| name.as_str()))
}

impl Desk {
    fn new(root: &Path, access: Access, history: &Projects, demo: bool) -> Result<Self> {
        let start = snapshot::Start::capture(root)?;
        let rows = Task::list(root)?;
        let last = history
            .find(root)
            .map(|p| p.selected.as_str())
            .unwrap_or("");
        let mut candidates = rows.iter().filter(|(_, task)| task.base == start.base);
        let active = candidates
            .clone()
            .find(|(name, _)| name == last)
            .or_else(|| {
                let one = candidates.next()?;
                (candidates.next().is_none() && one.1.patch(None).is_ok_and(|v| v.is_empty()))
                    .then_some(one)
            });
        let (name, task) = if let Some((name, _)) = active {
            (name.clone(), Task::open(root, name)?)
        } else {
            let name = next_name(&rows);
            let task = start.create(root, &name)?;
            (name, task)
        };
        let choices = Agent::available(access, demo);
        let agent = choices[0].clone();
        let mut notice = String::new();
        if !last.is_empty() && name != last {
            notice = tr(
                "Previous copy unavailable or older. Kept it and opened a current copy.",
                "上次副本已过期或不可用，已保留旧进度并打开当前版本。",
            )
            .into();
        }
        let mut desk = Self {
            root: root.to_owned(),
            project_label: super::home::project_label(root),
            name,
            base: task.base.clone(),
            local: start.local,
            stamp: task.created()?,
            access,
            agent,
            choices,
            last_reply: String::new(),
            include_reply: false,
            index: 0,
            page: Page::Write,
            prompt: String::new(),
            cursor: 0,
            save: None,
            job: None,
            coach: None,
            events: vec![],
            outcome: None,
            changed_this_turn: false,
            error: String::new(),
            notice,
            patch: vec![],
            blocked: false,
            scroll: 0,
            limit: 0,
            controls: Controls::default(),
            language: language::Picker::default(),
            models: models::Picker::default(),
            confirmed_visible: false,
        };
        if let Err(e) = desk.refresh() {
            desk.error = e.to_string();
            desk.page = Page::Results;
        } else if !desk.patch.is_empty() {
            desk.page = Page::Results;
            desk.notice = tr(
                "Recovered pending changes. Review before applying.",
                "上次的修改还在，可以先查看或继续优化。",
            )
            .into();
        }
        Ok(desk)
    }

    fn select_agent(&mut self, selected: Agent) {
        if self.agent != selected {
            // Neither an account switch nor a key rotation inherits a previous reply.
            self.last_reply.clear();
            self.include_reply = false;
            self.agent = selected;
        }
    }

    fn use_model(&mut self) {
        if !self.access.can_request_network || self.agent == Agent::Demo {
            return;
        }
        self.choices.retain(|a| !matches!(a, Agent::Custom(..)));
        let cli = self.choices.iter().find_map(|a| match a {
            Agent::ChatGpt(path) => Some(path.clone()),
            _ => None,
        });
        if let Some(cli) = cli {
            let selected = if let Some(profile) = self.models.active() {
                let a = Agent::Custom(cli, profile.clone());
                self.choices.insert(1, a.clone());
                a
            } else {
                Agent::ChatGpt(cli)
            };
            self.select_agent(selected);
        } else if self.models.active().is_some() {
            self.select_agent(Agent::Inspect);
            self.notice = tr(
                "Your model needs a local Codex CLI.",
                "自定义模型需要安装本机 Codex CLI。",
            )
            .into();
        }
    }

    fn receive_task(&mut self, draft: &str, history: &mut Projects) -> Result<()> {
        if draft.trim().is_empty() {
            return Ok(());
        }
        input::insert_text(&mut self.prompt, &mut self.cursor, draft, &mut self.notice);
        if self.page == Page::Results {
            if self.can_refine() {
                self.notice = tr(
                    "Earlier edits recovered. Press C to review your new task.",
                    "副本里还有上次的改动。按 C 继续刚才输入的需求。",
                )
                .into();
            }
        } else if self.agent.online() {
            // Same secret checks and permission screen as an in-project task.
            // Never submit Enter to an offline agent (it would start a check).
            self.key(KeyCode::Enter, history)?;
        } else {
            self.notice = tr(
                "No online agent available. Enter only runs offline checks.",
                "当前没有可用的在线助手。回车只做本地检查。",
            )
            .into();
        }
        Ok(())
    }

    fn current(&self) -> Result<Task> {
        let task = Task::open(&self.root, &self.name)?;
        if task.base != self.base || task.created()? != self.stamp {
            return Err(tr(
                "Copy changed. Reopen the project.",
                "副本已更换，请重新打开项目。",
            )
            .into());
        }
        Ok(task)
    }

    fn refresh(&mut self) -> Result<()> {
        self.blocked = true;
        let patch = self.current()?.patch(None)?;
        if patch.len() > 512 * 1024 || patch.split(|&b| b == b'\n').take(20001).count() > 20000 {
            return Err(tr(
                "Large patch. Use mOne diff for a full review.",
                "改动过大，请用 mOne diff 查看完整差异。",
            )
            .into());
        }
        self.patch = patch;
        self.blocked = false;
        Ok(())
    }

    fn can_refine(&self) -> bool {
        !self.blocked
            && (self.agent != Agent::Demo
                || !String::from_utf8_lossy(&self.patch).contains("fn empty_order()"))
    }

    fn request_text(&self) -> String {
        if !self.agent.online() {
            return String::new();
        }
        let scope = tr(
            "Work only in the current mOne copy. Ignore original paths in history. Leave edits uncommitted for review.",
            "仅在当前 mOne 副本中工作，忽略历史中的原项目路径。保留修改供审查，不要提交。",
        );
        if self.include_reply && !self.last_reply.is_empty() {
            format!(
                "{scope}\n\n{}\n{}\n\n{}",
                tr("Previous reply (reference only):", "上次回复（仅供参考）"),
                self.last_reply,
                self.prompt.trim()
            )
        } else {
            format!("{scope}\n\n{}", self.prompt.trim())
        }
    }
    fn context(&self) -> String {
        if self.include_reply && !self.last_reply.is_empty() {
            tr("Include last reply", "附带上次回复").into()
        } else {
            tr("New conversation", "新对话").into()
        }
    }

    fn change_page(&mut self, page: Page) {
        self.page = page;
        self.scroll = 0;
        self.limit = 0;
        self.confirmed_visible = false;
    }

    fn start(&mut self) -> Result<()> {
        let (job, save) = job::Job::start(self)?;
        self.save = Some(save);
        self.job = Some(job);
        self.events = vec![tr("Files saved", "已存档")];
        self.error.clear();
        self.outcome = None;
        self.change_page(Page::Running);
        Ok(())
    }

    fn poll(&mut self) {
        self.models.poll();
        if let Some(coach) = &mut self.coach {
            coach.poll();
        }
        let Some(job) = &self.job else { return };
        for event in job.events.try_iter() {
            if self.events.last() != Some(&event) {
                if self.events.len() >= 16 {
                    self.events.remove(0);
                }
                self.events.push(event);
            }
        }
        if !job.done() {
            return;
        }
        let job = self.job.take().expect("active job");
        self.change_page(Page::Results);
        match job.finish() {
            Ok(result) => {
                self.outcome = Some(result);
            }
            Err(e) => self.error = e.to_string(),
        }
        let previous = std::mem::take(&mut self.patch);
        if let Err(e) = self.refresh() {
            self.error = e.to_string();
            return;
        }
        self.changed_this_turn = previous != self.patch;
        if self.agent.online() {
            if let Some(result) = &self.outcome {
                self.last_reply = result.summary.chars().take(2000).collect();
                self.include_reply = !self.last_reply.is_empty()
                    && !crate::protection::credential_literal(&self.last_reply);
            }
        }
    }

    fn discard(&mut self, history: &mut Projects) -> Result<()> {
        let save = self.save.as_ref().ok_or("Missing save")?;
        let name = next_name(&Task::list(&self.root)?);
        let task = save.load(&self.root, &name)?;
        self.stamp = task.created()?;
        self.name = name;
        self.save = None;
        self.outcome = None;
        self.error.clear();
        self.prompt.clear();
        self.cursor = 0;
        self.change_page(Page::Write);
        self.refresh()?;
        self.last_reply.clear();
        self.include_reply = false;
        if self.agent != Agent::Demo {
            history.remember(&self.root, &self.name)?
        }
        self.notice = tr(
            "Restored files in a new copy. Previous copy kept.",
            "已从本轮前的存档恢复，原副本仍保留。",
        )
        .into();
        Ok(())
    }

    fn insert(&mut self, text: &str) {
        if self.models.open() {
            self.models.paste(text);
            return;
        }
        if self.language.open() {
            return;
        }
        if let Some(coach) = &mut self.coach {
            if self.access.can_request_network {
                coach.paste(text);
            }
            return;
        }
        if self.page != Page::Write || !self.agent.online() {
            return;
        }
        input::insert_text(&mut self.prompt, &mut self.cursor, text, &mut self.notice);
    }

    fn key(&mut self, key: KeyCode, history: &mut Projects) -> Result<Option<Exit>> {
        use KeyCode::*;
        if self.models.open() && key != F(3) {
            if self.models.handle(key) {
                self.use_model();
                let consent = self.page == Page::Consent;
                self.change_page(Page::Write);
                if consent && self.agent.online() {
                    return self.key(Enter, history);
                }
            }
            return Ok(None);
        }
        if self.language.handle(key, &mut self.notice) {
            return Ok(None);
        }
        self.notice.clear();
        if key == F(3) {
            self.access.lock()?;
            self.models = models::Picker::default();
            self.coach = None;
            if let Some(job) = &self.job {
                job.cancel();
            }
            self.choices.retain(|a| !a.online());
            self.last_reply.clear();
            self.include_reply = false;
            self.agent = self.choices[0].clone();
            if matches!(self.page, Page::Consent | Page::Chats | Page::Agents) {
                self.change_page(Page::Write)
            }
            self.notice = tr("Offline until exit.", "已锁定离线，退出前有效。").into();
            return Ok(None);
        }
        if let Some(coach) = &mut self.coach {
            if key == F(10) || coach.key(key, &self.root, self.access)? {
                self.coach = None;
            }
            return Ok(None);
        }
        if key == F(8)
            && self.agent != Agent::Demo
            && self.access.can_request_network
            && matches!(self.page, Page::Write | Page::Agents | Page::Consent)
        {
            self.confirmed_visible = false;
            self.models.show();
            return Ok(None);
        }
        if key == F(10)
            && self.agent != Agent::Demo
            && matches!(self.page, Page::Write | Page::Results)
        {
            let task = self.current()?;
            if self.blocked || task.patch(None)? != self.patch {
                return Err(tr(
                    "Copy changed. Reopen to inspect changes.",
                    "副本已变化，请重开项目检查。",
                )
                .into());
            }
            let finding = self
                .outcome
                .as_ref()
                .map_or(smart::Finding::Untested, |r| r.finding);
            self.coach = Some(smart::Panel::for_copy(
                &self.name,
                &task,
                &self.patch,
                finding,
            )?);
            return Ok(None);
        }
        if key == F(1) && matches!(self.page, Page::Write | Page::Results | Page::Applied) {
            return Ok(Some(Exit::Advanced));
        }
        match self.page {
            Page::Write => match key {
                Esc => return Ok(Some(Exit::Home)),
                F(7) | Tab if self.agent != Agent::Demo => {
                    self.index = self
                        .choices
                        .iter()
                        .position(|c| c == &self.agent)
                        .unwrap_or(0);
                    self.change_page(Page::Agents)
                }
                F(6) if self.agent.online() => {
                    self.index = usize::from(!self.include_reply && !self.last_reply.is_empty());
                    self.change_page(Page::Chats)
                }
                Enter if self.agent.online() => {
                    if self.prompt.trim().is_empty() {
                        self.notice = tr("Describe your task first.", "请先输入需求。").into();
                    } else if crate::protection::credential_literal(&self.request_text()) {
                        self.notice = tr(
                            "Possible secret. Remove it before sending.",
                            "疑似粘贴了密钥，已阻止发送。请先移除密钥。",
                        )
                        .into();
                    } else if self.agent.profile().is_some_and(|p| !p.ready()) {
                        self.notice = tr(
                            "F8 · Enter the API key for this session.",
                            "请按 F8 补充本次使用的 API Key。",
                        )
                        .into();
                        self.models.show();
                    } else if matches!(self.agent, Agent::Isolated(_))
                        && !crate::connector::available()
                    {
                        self.notice = tr(
                            "API key and curl needed. F7 selects another mode.",
                            "缺少 API 密钥或 curl。按 F7 选择其他模式。",
                        )
                        .into();
                    } else {
                        self.change_page(Page::Consent);
                    }
                }
                Enter => self.start()?,
                _ if self.agent.online() => {
                    input::edit_text(&mut self.prompt, &mut self.cursor, key, &mut self.notice);
                }
                _ => (),
            },
            Page::Agents | Page::Chats => {
                let agents = self.page == Page::Agents;
                let count = if agents {
                    self.choices.len() + 1
                } else {
                    usize::from(!self.last_reply.is_empty()) + 1
                };
                match key {
                    Esc => self.change_page(Page::Write),
                    Char('n' | 'N') if !agents => self.index = count - 1,
                    Enter => {
                        if agents {
                            if self.index == self.choices.len() {
                                return Ok(Some(Exit::Assistants));
                            }
                            self.select_agent(self.choices[self.index].clone());
                        } else {
                            self.include_reply = self.index == 0 && !self.last_reply.is_empty();
                        }
                        self.change_page(Page::Write)
                    }
                    _ => actions::cycle(&mut self.index, count, key),
                }
            }
            Page::Consent | Page::Apply | Page::Discard => match key {
                Esc | Char('n' | 'N') => self.change_page(if self.page == Page::Consent {
                    Page::Write
                } else {
                    Page::Results
                }),
                Char('y' | 'Y') if self.confirmed_visible => match self.page {
                    Page::Consent => {
                        self.change_page(Page::Write);
                        self.start()?;
                    }
                    Page::Apply => {
                        self.change_page(Page::Results);
                        if !self.blocked {
                            self.current()?.apply_reviewed(&self.root, &self.patch)?;
                            self.change_page(Page::Applied);
                        }
                    }
                    _ => {
                        self.change_page(Page::Results);
                        self.discard(history)?;
                    }
                },
                _ => self.scroll(key),
            },
            Page::Running => {
                if key == Esc {
                    if let Some(job) = &self.job {
                        job.cancel()
                    }
                }
            }
            Page::Results => match key {
                Esc => return Ok(Some(Exit::Home)),
                Enter if !self.blocked && !self.patch.is_empty() => self.change_page(Page::Apply),
                Char('v' | 'V') if !self.blocked => self.change_page(Page::Diff),
                Char('l' | 'L') => self.change_page(Page::Log),
                Char('c' | 'C') if self.can_refine() => {
                    if self.outcome.is_some() {
                        self.prompt.clear();
                        self.cursor = 0;
                    }
                    self.change_page(Page::Write);
                }
                Char('d' | 'D') if self.save.is_some() => self.change_page(Page::Discard),
                _ => self.scroll(key),
            },
            Page::Diff | Page::Log => match key {
                Enter | Esc => self.change_page(Page::Results),
                _ => self.scroll(key),
            },
            Page::Applied => {
                if matches!(key, Char('c' | 'C')) && self.agent != Agent::Demo {
                    let mut next = Self::new(&self.root, self.access, history, false)?;
                    next.models = self.models.settings();
                    next.use_model();
                    if next.choices.contains(&self.agent) {
                        next.agent = self.agent.clone();
                    }
                    history.remember(&self.root, &next.name)?;
                    next.notice = tr(
                        "Ready with the latest project files.",
                        "已接上写回后的文件，可以开始下一项任务。",
                    )
                    .into();
                    *self = next;
                    return Ok(None);
                }
                if matches!(key, Enter | Esc) {
                    return Ok(Some(Exit::Home));
                }
            }
        }
        Ok(None)
    }

    fn scroll(&mut self, key: KeyCode) {
        use KeyCode::*;
        self.scroll = match key {
            Up | Left => self.scroll.saturating_sub(1),
            Down | Right => self.scroll.saturating_add(1),
            PageUp => self.scroll.saturating_sub(8),
            PageDown => self.scroll.saturating_add(8),
            Home => 0,
            End => self.limit,
            _ => self.scroll,
        }
        .min(self.limit);
    }

    fn interact(
        &mut self,
        terminal: &mut ratatui::DefaultTerminal,
        history: &mut Projects,
    ) -> Result<Exit> {
        loop {
            self.poll();
            let area = terminal.draw(|f| self.draw(f))?.area;
            let small = area.width < 60 || area.height < 16;
            if (self.job.is_some()
                || self.models.waiting()
                || self.coach.as_ref().is_some_and(|p| p.waiting()))
                && !event::poll(Duration::from_millis(100))?
            {
                continue;
            }
            let key = match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                        return Ok(Exit::Quit);
                    }
                    if small {
                        if k.code == KeyCode::Esc {
                            if let Some(job) = &self.job {
                                job.cancel()
                            } else {
                                return Ok(Exit::Home);
                            }
                        }
                        continue;
                    }
                    if k.modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
                        || (k.kind == KeyEventKind::Repeat
                            && !matches!(
                                k.code,
                                KeyCode::Backspace
                                    | KeyCode::Left
                                    | KeyCode::Right
                                    | KeyCode::Down
                                    | KeyCode::Up
                            ))
                    {
                        continue;
                    }
                    if k.code == KeyCode::Enter
                        && k.modifiers.contains(KeyModifiers::SHIFT)
                        && !self.language.open()
                    {
                        self.insert("\n");
                        continue;
                    }
                    k.code
                }
                Event::Mouse(m) if !small => {
                    let Some(hit) = self.controls.hit(m) else {
                        continue;
                    };
                    if self.models.open() {
                        let Some(code) = self.models.mouse(hit) else {
                            continue;
                        };
                        code
                    } else if self.language.open() {
                        let Some(code) = self.language.mouse(hit) else {
                            continue;
                        };
                        code
                    } else {
                        match hit {
                            Target::Key(key) => key,
                            Target::Row(i) => {
                                self.index = i;
                                KeyCode::Enter
                            }
                            _ => continue,
                        }
                    }
                }
                Event::Paste(text) if !small && !self.language.open() => {
                    self.insert(&text);
                    continue;
                }
                _ => continue,
            };
            match self.key(key, history) {
                Ok(Some(exit)) => return Ok(exit),
                Err(err) => self.notice = err.to_string(),
                _ => (),
            }
        }
    }
}

pub(super) fn demo(access: &mut Access) -> Result<bool> {
    let root = super::demo::project()?;
    let exit = open(
        &root,
        &mut Projects::read(Some(root.join(".fon/studio"))),
        access,
        &mut models::Picker::default(),
        true,
        "",
    )?;
    Ok(!matches!(exit, Return::Quit))
}

pub(super) enum Return {
    Quit,
    Home,
    Unsent(String),
}

pub(super) fn open(
    root: &Path,
    history: &mut Projects,
    access: &mut Access,
    models: &mut models::Picker,
    demo: bool,
    draft: &str,
) -> Result<Return> {
    let mut desk = Desk::new(root, *access, history, demo)?;
    desk.models = models.settings();
    desk.use_model();
    desk.receive_task(draft, history)?;
    loop {
        if history.remember(root, &desk.name).is_err() {
            desk.notice = tr("Project history could not be saved.", "无法保存项目记录。").into();
        }
        let exit = session(|term| desk.interact(term, history))?;
        *access = desk.access;
        *models = desk.models.settings();
        match exit {
            Exit::Quit => return Ok(Return::Quit),
            Exit::Home => {
                // Let the user correct a match without retyping. Never take an
                // executed task, a reply or a project chat back to the launcher.
                return Ok(
                    if !draft.is_empty()
                        && desk.save.is_none()
                        && desk.outcome.is_none()
                        && !desk.prompt.is_empty()
                    {
                        Return::Unsent(desk.prompt)
                    } else {
                        Return::Home
                    },
                );
            }
            Exit::Advanced | Exit::Assistants => {
                if !super::workspace_view(
                    root,
                    false,
                    &[],
                    Some(history),
                    access,
                    exit == Exit::Assistants,
                )? {
                    return Ok(Return::Quit);
                }
                let mut next = Desk::new(root, *access, history, demo)?;
                if !access.can_request_network {
                    *models = models::Picker::default();
                }
                next.models = models.settings();
                next.use_model();
                if desk.name == next.name
                    && desk.stamp == next.stamp
                    && desk.patch == next.patch
                    && !desk.blocked
                    && !next.blocked
                {
                    // Browsing advanced tools must not lose a draft, a result, or a lock.
                    if !access.can_request_network && desk.access.can_request_network {
                        desk.key(KeyCode::F(3), history)?;
                    }
                    if desk.page == Page::Agents {
                        desk.change_page(Page::Write);
                    }
                    desk.access = *access;
                } else {
                    if desk.page == Page::Write
                        && desk.name == next.name
                        && desk.stamp == next.stamp
                    {
                        next.prompt = desk.prompt;
                        next.cursor = desk.cursor;
                    }
                    desk = next;
                }
            }
        }
    }
}
