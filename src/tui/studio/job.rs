//! Run one request in a prepared copy. No UI state or input is shared
//! with the child. Every new turn goes through a new authorization.
use super::{Agent, Desk};
use crate::{
    Result, Task, agent, codex,
    execution::{self, Check, Purpose},
    git,
    relay::Outbox,
    sandbox::Policy,
    save::Save,
    tr,
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) struct Job {
    pub since: Instant,
    pub events: Receiver<&'static str>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<std::result::Result<Outcome, String>>>,
}

pub(super) struct Outcome {
    pub summary: String,
    pub thread: Option<String>,
    pub check: String,
    pub passed: bool,
    pub log: String,
}

enum Work {
    Codex(Box<Command>, Option<codex::Chat>),
    Demo,
    Inspect,
}

struct Request {
    work: Work,
    name: String,
    root: PathBuf,
    prompt: String,
    task: Task,
    policy: Policy,
}

impl Job {
    pub fn start(desk: &Desk) -> Result<(Self, Save)> {
        let name = &desk.name;
        let root = desk.root;
        let task = desk.current()?;
        if git::clean_head(root)? != task.base || task.patch(None)? != desk.patch {
            return Err(tr(
                "Files changed. Reopen the project to review.",
                "文件有变化，请重开项目核对。",
            )
            .into());
        }
        let (work, save) = match &desk.agent {
            Agent::Codex(path) => {
                let chat = desk.chat().cloned();
                let tool = super::super::Assistant::OnlineCodex(path.clone(), chat.clone());
                let (_, args) = tool.settings(desk.access)?;
                let (save, _, mut cmd) = agent::prepare(root, name, path, args)?;
                #[cfg(windows)]
                agent::desktop_codex(&mut cmd);
                cmd.args(["exec", "--json"]);
                (Work::Codex(Box::new(cmd), chat), save)
            }
            Agent::Demo => (Work::Demo, Save::before_demo(root, name)?),
            Agent::Inspect => (Work::Inspect, Save::quick(root, name)?),
        };
        let req = Request {
            work,
            name: name.clone(),
            root: root.into(),
            prompt: desk.request_text(),
            task,
            policy: desk.access.commands,
        };
        let (tx, events) = mpsc::sync_channel(64);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = thread::Builder::new()
            .spawn(move || req.execute(&tx, &flag).map_err(|e| e.to_string()))?;
        Ok((
            Self {
                since: Instant::now(),
                events,
                stop,
                handle: Some(handle),
            },
            save,
        ))
    }

    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release)
    }
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    pub fn done(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| h.is_finished())
    }
    pub fn finish(mut self) -> Result<Outcome> {
        let result = self
            .handle
            .take()
            .expect("active job")
            .join()
            .map_err(|_| tr("Worker stopped", "任务异常停止"))?;
        if self.stopping() {
            return Err(tr(
                "Stopped. Review partial edits or discard this turn.",
                "已停止。可以检查已有改动，或放弃本轮。",
            )
            .into());
        }
        Ok(result?)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Request {
    fn execute(self, tx: &SyncSender<&'static str>, stop: &Arc<AtomicBool>) -> Result<Outcome> {
        let demo = matches!(self.work, Work::Demo);
        let (summary, thread) = match self.work {
            Work::Codex(mut cmd, chat) => {
                if let Some(chat) = chat {
                    let _ = tx.try_send(tr("Verifying conversation", "正在核对对话"));
                    chat.configure(&self.root, &self.task, &mut cmd)?;
                }
                let outbox = Outbox::new(&self.task, &self.task.dir, &mut cmd)?;
                let _ = tx.try_send(tr("Starting Codex", "正在启动 Codex"));
                let reply = codex::turn::run(*cmd, self.prompt, tx.clone(), stop)?;
                if !stop.load(Ordering::Acquire) {
                    if let Some(post) = outbox.take()? {
                        outbox.commit(post)?;
                    }
                }
                (reply.text, reply.thread)
            }
            Work::Demo => {
                let _ = tx.try_send(tr("Editing the demo rule", "正在修改演示规则"));
                let path = self.task.work().join("src/lib.rs");
                crate::directory(&self.task.work().join("src"))?;
                if !path.symlink_metadata()?.is_file() {
                    return Err("Invalid demo file".into());
                }
                let old = fs::read_to_string(&path)?;
                let new = old.replace("6000", "5000").replace(" > ", " >= ");
                let summary = if old == new {
                    if !old.contains("cents >= threshold") || old.contains("fn empty_order()") {
                        return Err(tr("Demo already complete.", "演示已完成。").into());
                    }
                    fs::write(
                        path,
                        format!(
                            "{old}\n#[test]\nfn empty_order() {{ assert!(!free_shipping(0)); }}\n"
                        ),
                    )?;
                    tr(
                        "Added a test for an empty order. The demo checks source text only.",
                        "已补充零元订单测试。演示只检查源码文本，没有运行 Rust 测试。",
                    )
                } else {
                    fs::write(path, new)?;
                    tr(
                        "Changed the threshold from 60 to 50, including orders of exactly 50.",
                        "已将包邮门槛从 60 元改为 50 元，刚好 50 元也包邮。",
                    )
                };
                (summary.into(), None)
            }
            Work::Inspect => (
                tr(
                    "Checked the current copy locally. No model was used.",
                    "仅检查当前副本，没有调用模型。",
                )
                .into(),
                None,
            ),
        };
        if stop.load(Ordering::Acquire) {
            return Err("Stopped".into());
        }
        let _ = tx.try_send(tr("Checking the copy offline", "正在离线检查副本"));
        let (check, passed, log) = verify(&self.task, &self.name, self.policy, demo, stop)
            .unwrap_or_else(|e| {
                (
                    tr("Check unavailable", "未能完成检查").into(),
                    false,
                    e.to_string(),
                )
            });
        Ok(Outcome {
            summary,
            thread,
            check,
            passed,
            log,
        })
    }
}

fn verify(
    task: &Task,
    name: &str,
    policy: Policy,
    demo: bool,
    stop: &AtomicBool,
) -> Result<(String, bool, String)> {
    let dir = task.work();
    let spec: &[&str] = if demo {
        super::super::demo::command(&dir, policy)
    } else if dir.join("Cargo.toml").is_file() && agent::resolve("cargo").is_some() {
        &["cargo", "test", "--offline", "--locked"]
    } else if dir.join("package.json").is_file()
        && dir.join("test").is_dir()
        && agent::resolve("node").is_some()
    {
        &["node", "--test"]
    } else if dir.join("tests").is_dir()
        && dir.join("pyproject.toml").is_file()
        && agent::resolve("python").is_some()
    {
        &["python", "-m", "unittest", "discover", "-s", "tests"]
    } else {
        let tree = git::snapshot(&dir, &task.base)?;
        let result = git::command(&dir)
            .args([
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--check",
                &task.base,
                &tree,
                "--",
            ])
            .output()?;
        if result.status.code().is_none_or(|c| c > 2) {
            return Err(tr("Git check failed", "Git 检查出错").into());
        }
        return Ok((
            tr(
                "Whitespace only · tests not run",
                "仅检查空白字符 · 未运行测试",
            )
            .into(),
            result.status.success(),
            String::from_utf8_lossy(&result.stdout)
                .chars()
                .take(4096)
                .collect(),
        ));
    };
    if !matches!(policy, Policy::Sandbox(_)) {
        return Err("Offline checks only".into());
    }
    let mut check = Check::start(
        policy,
        task,
        execution::program(task, name, spec),
        Purpose::Check { quiet: false },
    )?;
    while !check.finished()? {
        if stop.load(Ordering::Acquire) {
            check.stop();
            return Err("Stopped".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    let r = check.report(false)?;
    let label = if demo {
        tr("Demo source check", "演示源码检查").into()
    } else {
        spec.join(" ")
    };
    Ok((label, r.success, format!("{}\n{}", r.outcome, r.text)))
}
