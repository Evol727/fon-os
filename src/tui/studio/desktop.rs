//! Private line-delimited messages between the bundled Windows view and Studio.
//! The desktop shares the terminal's review, copy, cancel and apply boundaries.
use super::{Access, Agent, Desk, Page, Projects};
use crate::{
    Result, agent,
    codex::provider::{Book, Lookup, Profile, Wire},
    sandbox::Policy,
    settings, tr,
    tui::{
        demo,
        home::{
            self,
            lookup::{self, Catalog, Reason},
        },
    },
};
use crossterm::event::KeyCode::{Char, Enter, Esc, F};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::Command,
};

pub fn launch(policy: Policy, folder: Option<&str>) -> Result<bool> {
    let exe = env::current_exe()?
        .with_file_name("desktop")
        .join("mOne.Desktop.exe");
    if !exe.is_file() {
        return Ok(false);
    }
    let mut cmd = Command::new(exe);
    cmd.env_remove("MONE_START_FOLDER");
    if let Some(dir) = folder {
        cmd.env("MONE_START_FOLDER", env::current_dir()?.join(dir));
    }
    if let Policy::Sandbox(limit) = policy {
        cmd.env("FON_SANDBOX", "1")
            .env("FON_TIMEOUT_SECS", limit.as_secs().to_string());
    }
    cmd.spawn()?;
    Ok(true)
}

pub fn serve(root: &Path, access: Access) -> Result<()> {
    let mut app = Workspace::new(root, access);
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.len() > 256 * 1024 {
            break;
        }
        let msg: Value = serde_json::from_str(&line).map_err(|_| "Invalid desktop message")?;
        let result = app.handle(&msg);
        let reply = match result {
            Ok(data) => json!({"id":msg["id"],"data":data}),
            Err(err) => json!({"id":msg["id"],"error":err.to_string()}),
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

struct Workspace {
    cwd: PathBuf,
    access: Access,
    history: Projects,
    catalog: Option<Catalog>,
    dir: Option<PathBuf>,
    book: Book,
    cli: Option<PathBuf>,
    sandbox: Option<PathBuf>,
    mode: &'static str,
    lookup: Option<Lookup>,
    desk: Option<Desk>,
    revision: u64,
}

fn field<'a>(msg: &'a Value, key: &str) -> Result<&'a str> {
    msg[key].as_str().ok_or_else(|| "Missing field".into())
}

impl Workspace {
    fn new(root: &Path, access: Access) -> Self {
        let mut dir = settings::state_dir();
        let history = Projects::read(dir.clone());
        let book = dir
            .as_deref()
            .and_then(|d| Book::read(d).ok())
            .unwrap_or_else(|| {
                dir = None;
                Book::default()
            });
        let cli = agent::local_codex();
        let mode = if access.can_request_network && cli.is_some() {
            "codex"
        } else {
            "inspect"
        };
        Self {
            cwd: root.to_owned(),
            access,
            history,
            catalog: None,
            dir,
            book,
            cli,
            sandbox: agent::isolated_codex(),
            mode,
            lookup: None,
            desk: None,
            revision: 0,
        }
    }

    fn agent(&self) -> Result<Agent> {
        match self.mode {
            "codex" => {
                let cli = self.cli.clone().ok_or("Codex unavailable")?;
                Ok(match self.book.active() {
                    Some(p) => Agent::Custom(cli, p.clone()),
                    None => Agent::ChatGpt(cli),
                })
            }
            "isolated" => Ok(Agent::Isolated(
                self.sandbox.clone().ok_or("Isolated Codex unavailable")?,
            )),
            _ => Ok(Agent::Inspect),
        }
    }

    fn find(&mut self, text: &str) -> Value {
        let catalog = self.catalog.get_or_insert_with(|| {
            let home = env::var_os("USERPROFILE").map(PathBuf::from);
            Catalog::discover(&self.cwd, &self.history, home.as_deref())
        });
        let mut hits = catalog.rank(text);
        if !text.is_empty() && hits.first().is_some_and(|h| h.reason != Reason::Other) {
            hits.retain(|h| h.reason != Reason::Other);
        }
        let unique = hits.first().is_some_and(|a| {
            a.reason != Reason::Other && hits.get(1).is_none_or(|b| a.reason != b.reason)
        });
        let choices: Vec<_> = hits
            .iter()
            .enumerate()
            .map(|(i, h)| {
                json!({
                    "path":h.path,"label":home::project_label(&h.path),"best":i==0 && unique,
                    "nameOnly":lookup::name_only(text,&h.path,h.title.as_deref())
                })
            })
            .collect();
        json!(choices)
    }

    fn state(&self) -> Value {
        let projects: Vec<_> = self
            .history
            .items
            .iter()
            .map(|p| {
                json!({
                    "label":p.label,"path":p.path,"favorite":p.favorite,"copy":p.selected
                })
            })
            .collect();
        // Never serialize the Book or pass keys / sealed bytes to the window.
        let models: Vec<_> = self
            .book
            .profiles
            .iter()
            .map(|p| {
                json!({
                    "model":p.model,"base":p.base,"wire":p.wire,"ready":p.ready(),
                    "hasKey":p.has_key(),"temporary":p.session_only()
                })
            })
            .collect();
        let task = self.desk.as_ref().map(|d| {
            let cli = match &d.agent {
                Agent::ChatGpt(path) | Agent::Custom(path, _) | Agent::Isolated(path) => Some(path),
                _ => None,
            };
            let profile=d.agent.profile();
            let outcome=d.outcome.as_ref();
            json!({
                "page":format!("{:?}",d.page),"root":d.root,"label":d.project_label,"copy":d.name,
                "agent":d.agent.title(),"demo":d.agent==Agent::Demo,"notice":d.notice,"error":d.error,
                "request":if d.page==Page::Consent {d.request_text()} else {String::new()},
                "cli":cli,"wire":profile.map(|p|p.wire.label()),"endpoint":profile.map(|p|p.endpoint()),
                "events":d.events,"summary":outcome.map(|o|&o.summary),
                "check":outcome.map(|o|&o.check),"finding":outcome.map(|o|o.finding.label()),
                "passed":outcome.is_some_and(|o|o.finding==super::smart::Finding::Passed),
                "log":outcome.map(|o|&o.log),"blocked":d.blocked,
                "patch":if d.blocked {String::new()} else {String::from_utf8_lossy(&d.patch).into_owned()},
                "canRestore":d.save.is_some(),"canRefine":d.can_refine(),
                "hasReply":!d.last_reply.is_empty(),"includeReply":d.include_reply,
                "stopping":d.job.as_ref().is_some_and(|j|j.stopping())
            })
        });
        json!({"version":env!("CARGO_PKG_VERSION"),"lang":settings::current_language().code,
            "online":self.access.can_request_network,"cli":self.cli,"sandbox":self.sandbox,
            "isolatedReady":crate::connector::available(),"mode":self.mode,"models":models,
            "config":self.dir.is_some(),"selected":self.book.selected,"projects":projects,
            "revision":self.revision,"task":task})
    }

    fn index(&self, msg: &Value) -> Result<Option<usize>> {
        if msg["index"].is_null() {
            return Ok(None);
        }
        let i = msg["index"].as_u64().ok_or("Missing profile")? as usize;
        self.book.profiles.get(i).ok_or("Unknown profile")?;
        Ok(Some(i))
    }

    fn configure(&mut self, cmd: &str, msg: &Value) -> Result<Value> {
        if !self.access.can_request_network {
            return Err(tr("Offline lock enabled.", "已锁定离线。").into());
        }
        let index = self.index(msg)?;
        let old = index.map(|i| &self.book.profiles[i]);
        let mut next = self.book.clone();
        match cmd {
            "save" | "lookup" => {
                let base = field(msg, "base")?;
                let key = field(msg, "key")?;
                let wire: Wire =
                    serde_json::from_value(msg["wire"].clone()).map_err(|_| "Unknown protocol")?;
                if cmd == "lookup" {
                    self.lookup = Some(Lookup::start(base, key, old, wire)?);
                    return Ok(json!({}));
                }
                let mut p = Profile::new_with_wire(field(msg, "model")?, base, key, old, wire)?;
                p.remember(msg["remember"] == true)?;
                if let Some(i) = index.filter(|_| msg["duplicate"] != true) {
                    next.profiles[i] = p;
                    next.selected = Some(i);
                } else {
                    next.selected = Some(next.profiles.len());
                    next.profiles.push(p);
                }
            }
            "select" => {
                if old.is_some_and(|p| !p.ready()) {
                    return Err(tr("Enter API key.", "请先填写密钥。").into());
                }
                next.selected = index;
            }
            "delete" => {
                let i = index.ok_or("Select a profile")?;
                next.profiles.remove(i);
                next.selected = next
                    .selected
                    .filter(|s| *s != i)
                    .map(|s| if s > i { s - 1 } else { s });
            }
            _ => return Err("Unknown command".into()),
        }
        next.save(
            self.dir
                .as_deref()
                .ok_or(tr("Settings unavailable.", "无法保存设置，原文件已保留。"))?,
        )?;
        self.book = next;
        if cmd != "delete" && self.cli.is_some() {
            self.mode = "codex"
        }
        self.sync_agent()?;
        Ok(self.state())
    }

    fn sync_agent(&mut self) -> Result<()> {
        let agent = self.agent()?;
        if let Some(d) = self.desk.as_mut().filter(|d| d.agent != Agent::Demo) {
            d.select_agent(agent);
        }
        Ok(())
    }

    fn open(&mut self, root: PathBuf, demo: bool) -> Result<()> {
        if !root.is_absolute() || !home::can_open(&root, true) {
            return Err(tr("Select a project root.", "请打开项目根目录。").into());
        }
        let mut d = Desk::new(&root, self.access, &self.history, demo)?;
        if !demo {
            d.select_agent(self.agent()?);
            self.history.remember(&root, &d.name)?;
            self.catalog = None;
        }
        self.desk = Some(d);
        Ok(())
    }

    fn handle(&mut self, msg: &Value) -> Result<Value> {
        let cmd = field(msg, "cmd")?;
        if cmd == "init" {
            let mut state = self.state();
            state["initial"] = json!(env::var("MONE_START_FOLDER").ok());
            return Ok(state);
        }
        if cmd == "find" {
            return Ok(self.find(field(msg, "text")?));
        }
        if cmd == "lookupCancel" {
            self.lookup = None;
            return Ok(Value::Null);
        }
        if cmd == "lookupPoll" {
            let mut request = self.lookup.take().ok_or("Lookup cancelled")?;
            return match request.poll()? {
                Some(ids) => Ok(json!(ids)),
                None => {
                    self.lookup = Some(request);
                    Ok(Value::Null)
                }
            };
        }
        if cmd == "poll" {
            if let Some(d) = &mut self.desk {
                d.poll();
            }
            return Ok(self.state());
        }
        if cmd == "lock" {
            self.lookup = None;
            self.access.lock()?;
            self.mode = "inspect";
            if let Some(d) = &mut self.desk {
                d.key(F(3), &mut self.history)?;
            }
            self.revision += 1;
            return Ok(self.state());
        }
        if self.desk.as_ref().is_some_and(|d| d.job.is_some()) {
            if cmd != "stop" {
                return Err(tr("Task running.", "任务进行中。").into());
            }
            self.desk.as_mut().unwrap().key(Esc, &mut self.history)?;
            return Ok(self.state());
        }
        let review = self
            .desk
            .as_ref()
            .is_some_and(|d| matches!(d.page, Page::Apply | Page::Consent | Page::Discard));
        if review {
            if msg["revision"] != self.revision || !matches!(cmd, "approve" | "cancel") {
                return Err(tr("Review the current task first.", "请先核对当前操作。").into());
            }
            let d = self.desk.as_mut().unwrap();
            d.confirmed_visible = cmd == "approve";
            d.key(
                if cmd == "approve" { Char('y') } else { Esc },
                &mut self.history,
            )?;
            self.revision += 1;
            return Ok(self.state());
        }
        self.revision += 1;
        self.lookup = None;
        match cmd {
            "lookup" | "select" | "save" | "delete" => return self.configure(cmd, msg),
            "mode" => {
                self.mode = match field(msg, "mode")? {
                    "codex" if self.access.can_request_network && self.cli.is_some() => "codex",
                    "isolated" if self.access.can_request_network && self.sandbox.is_some() => {
                        "isolated"
                    }
                    "inspect" => "inspect",
                    _ => return Err(tr("Mode unavailable.", "当前模式不可用。").into()),
                };
                self.sync_agent()?;
            }
            "lang" => settings::set_language(field(msg, "lang")?)?,
            "favorite" => {
                let path = Path::new(field(msg, "path")?);
                let p = self
                    .history
                    .items
                    .iter_mut()
                    .find(|p| p.path == path)
                    .ok_or("Unknown project")?;
                p.favorite = !p.favorite;
                self.history.write()?;
            }
            "home" => self.desk = None,
            "demo" => self.open(demo::project()?, true)?,
            "open" => self.open(PathBuf::from(field(msg, "path")?), false)?,
            "review" => {
                let prompt = field(msg, "prompt")?;
                if prompt.chars().count() > 8000 {
                    return Err(tr("Task too long.", "需求最多 8000 个字符。").into());
                }
                let d = self.desk.as_mut().ok_or("Select a project")?;
                if d.page != Page::Write {
                    return Err("Review pending edits".into());
                }
                d.prompt = prompt.into();
                d.cursor = d.prompt.len();
                d.include_reply = msg["context"] == true && !d.last_reply.is_empty();
                if d.agent.online() && d.agent.profile().is_some_and(|p| !p.ready()) {
                    return Err(tr(
                        "Enter the API key for this session.",
                        "请先在模型设置中补充本次密钥。",
                    )
                    .into());
                }
                d.key(Enter, &mut self.history)?;
            }
            "refine" | "apply" | "restore" => {
                let d = self.desk.as_mut().ok_or("Select a project")?;
                if d.page != Page::Results && !(cmd == "refine" && d.page == Page::Applied) {
                    return Err("Review the result first".into());
                }
                let key = match cmd {
                    "apply" => Enter,
                    "restore" => Char('d'),
                    _ => Char('c'),
                };
                d.key(key, &mut self.history)?;
                if cmd == "refine" {
                    self.sync_agent()?;
                }
            }
            _ => return Err("Invalid action".into()),
        }
        Ok(self.state())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::create_temp_project;
    use std::fs;

    fn workspace(root: &Path) -> Workspace {
        let dir = root.join("settings");
        Workspace {
            cwd: root.to_owned(),
            access: Access::studio(Policy::Host).unwrap(),
            history: Projects::read(Some(dir.clone())),
            catalog: None,
            dir: Some(dir),
            book: Book::default(),
            cli: Some(root.join("dummy.exe")),
            sandbox: None,
            mode: "codex",
            lookup: None,
            desk: None,
            revision: 0,
        }
    }

    #[test]
    fn choices_keep_keys_private_and_require_current_approval() {
        let root = create_temp_project("desktop-view").unwrap();
        let mut ui = workspace(&root);
        let folder = root.join("project");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("notice.txt"), "data").unwrap();
        let saved = ui
            .handle(
                &json!({"cmd":"save","base":"https://api.example.com/v1/chat/completions",
            "wire":"responses","model":"custom-1","key":"fake-private-value","remember":false}),
            )
            .unwrap();
        assert!(!saved.to_string().contains("fake-private-value"));
        assert_eq!(saved["models"][0]["wire"], "chat");
        ui.handle(&json!({"cmd":"open","path":folder})).unwrap();
        let ask = ui
            .handle(&json!({"cmd":"review","prompt":"check the project"}))
            .unwrap();
        assert_eq!(ask["task"]["page"], "Consent");
        assert_eq!(
            ask["task"]["endpoint"],
            "https://api.example.com/v1/chat/completions"
        );
        assert!(!ask.to_string().contains("fake-private-value"));
        assert!(ui.handle(&json!({"cmd":"select","index":null})).is_err());
        assert!(ui.handle(&json!({"cmd":"approve","revision":0})).is_err());
        ui.handle(&json!({"cmd":"cancel","revision":ask["revision"]}))
            .unwrap();
        assert!(
            ui.handle(&json!({"cmd":"approve","revision":ask["revision"]}))
                .is_err()
        );
        assert!(ui.desk.as_ref().unwrap().job.is_none());
        ui.handle(&json!({"cmd":"lock"})).unwrap();
        assert!(ui.handle(&json!({"cmd":"lookup","index":0})).is_err());
        assert!(ui.handle(&json!({"cmd":"mode","mode":"codex"})).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn write_back_requires_a_separate_review_and_preserves_newer_edits() {
        let root = create_temp_project("desktop-review").unwrap();
        let folder = root.join("project");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("note"), "original").unwrap();
        let mut ui = workspace(&root);
        ui.open(folder.clone(), false).unwrap();
        let work = ui.desk.as_ref().unwrap().current().unwrap().work();
        fs::write(work.join("note"), "first").unwrap();
        ui.open(folder.clone(), false).unwrap();
        let ask = ui.handle(&json!({"cmd":"apply"})).unwrap();
        assert_eq!(ask["task"]["page"], "Apply");
        assert!(ask["task"]["patch"].as_str().unwrap().contains("first"));
        fs::write(work.join("note"), "second").unwrap();
        assert!(
            ui.handle(&json!({"cmd":"approve","revision":ask["revision"]}))
                .is_err()
        );
        assert_eq!(fs::read_to_string(folder.join("note")).unwrap(), "original");
        ui.open(folder.clone(), false).unwrap();
        let ask = ui.handle(&json!({"cmd":"apply"})).unwrap();
        ui.handle(&json!({"cmd":"approve","revision":ask["revision"]}))
            .unwrap();
        assert_eq!(fs::read_to_string(folder.join("note")).unwrap(), "second");
        fs::remove_dir_all(root).unwrap();
    }
}
