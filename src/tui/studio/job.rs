//! Run one request in a prepared copy. No UI state or input is shared
//! with the child. Every new turn goes through a new authorization.
use super::super::smart::Finding;
use super::{Agent, Desk};
use crate::{
    Result, Task, agent, codex,
    execution::{self, Check, Purpose},
    git,
    sandbox::Policy,
    save::Save,
    tr,
};
use std::{
    fs,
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
    pub check: String,
    pub finding: Finding,
    pub log: String,
}

struct Request {
    work: Agent,
    name: String,
    prompt: String,
    task: Task,
    policy: Policy,
}

impl Job {
    pub fn start(desk: &Desk) -> Result<(Self, Save)> {
        let name = &desk.name;
        let root = &desk.root;
        let task = desk.current()?;
        crate::snapshot::verify(root, &task.base)?;
        if task.patch(None)? != desk.patch {
            return Err(tr(
                "Files changed. Reopen the project to review.",
                "文件有变化，请重开项目核对。",
            )
            .into());
        }
        let save = match &desk.agent {
            Agent::ChatGpt(path) | Agent::Custom(path, _) | Agent::Isolated(path) => {
                if !task.native() && !desk.patch.is_empty() {
                    crate::snapshot::check_edits(&task.work(), &desk.patch)?;
                }
                if !desk.access.can_request_network
                    || !matches!(desk.access.commands, Policy::Sandbox(_))
                {
                    return Err(tr("Offline lock enabled.", "已锁定离线。").into());
                }
                let local = !matches!(desk.agent, Agent::Isolated(_));
                let current = if local {
                    agent::local_codex()
                } else {
                    agent::isolated_codex()
                };
                if current.as_ref() != Some(path) {
                    return Err(tr(
                        "Codex path changed. Reopen the project.",
                        "Codex 路径已变化，请重开项目。",
                    )
                    .into());
                }
                if !local && !crate::connector::available() {
                    return Err(tr(
                        "Isolated Codex needs FON_OPENAI_API_KEY and curl. F7 selects a mode.",
                        "隔离版需要 FON_OPENAI_API_KEY 和 curl。可按 F7 另选模式。",
                    )
                    .into());
                }
                let label = match desk.agent {
                    Agent::Custom(..) => "codex-custom",
                    Agent::ChatGpt(_) => "codex-chatgpt",
                    _ => "codex",
                };
                Save::before_agent(root, name, label)?
            }
            Agent::Demo => Save::before_demo(root, name)?,
            Agent::Inspect => Save::quick(root, name)?,
        };
        let req = Request {
            work: desk.agent.clone(),
            name: name.clone(),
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
        let demo = matches!(self.work, Agent::Demo);
        let summary = match self.work {
            Agent::ChatGpt(ref cli) | Agent::Custom(ref cli, _) => {
                let Policy::Sandbox(timeout) = self.policy else {
                    return Err("Offline checks required".into());
                };
                codex::local::run(
                    &self.task,
                    cli,
                    self.work.profile(),
                    self.prompt,
                    timeout,
                    tx,
                    stop,
                )?
            }
            Agent::Isolated(cli) => {
                codex::bridge::run(&self.task, &cli, self.prompt, self.policy, tx, stop)?
            }
            Agent::Demo => {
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
                summary.into()
            }
            Agent::Inspect => tr(
                "Checked the current copy locally. No model was used.",
                "仅检查当前副本，没有调用模型。",
            )
            .into(),
        };
        if stop.load(Ordering::Acquire) {
            return Err("Stopped".into());
        }
        let _ = tx.try_send(tr("Checking the copy offline", "正在离线检查副本"));
        let (check, finding, log) = verify(&self.task, &self.name, self.policy, demo, stop)
            .unwrap_or_else(|e| {
                (
                    tr("Check unavailable", "未能完成检查").into(),
                    Finding::Blocked,
                    e.to_string(),
                )
            });
        Ok(Outcome {
            summary,
            check,
            finding,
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
) -> Result<(String, Finding, String)> {
    let dir = task.work();
    let spec: &[&str] = if demo {
        super::super::demo::command(&dir, policy)
    } else if dir.join("Cargo.toml").is_file() {
        &["cargo", "test", "--offline", "--locked"]
    } else if dir.join("package.json").is_file() && dir.join("test").is_dir() {
        &["node", "--test"]
    } else if dir.join("tests").is_dir() && dir.join("pyproject.toml").is_file() {
        &["python", "-m", "unittest", "discover", "-s", "tests"]
    } else {
        &[]
    };
    let missing = !demo && !spec.is_empty() && agent::resolve(spec[0]).is_none();
    if spec.is_empty() || missing {
        if task.native() {
            let patch = task.patch(None)?;
            let mut hunk = false;
            let bad = patch.split(|c| *c == b'\n').any(|l| {
                if l.starts_with(b"diff --git ") {
                    hunk = false;
                }
                if l.starts_with(b"@@ ") {
                    hunk = true;
                }
                let line = l.strip_suffix(b"\r").unwrap_or(l);
                hunk && line.starts_with(b"+") && (line.ends_with(b" ") || line.ends_with(b"\t"))
            });
            return Ok((
                tr("Whitespace only", "仅检查空白字符").into(),
                if bad {
                    Finding::Failed
                } else if missing {
                    Finding::MissingTool
                } else {
                    Finding::Whitespace
                },
                tr(
                    "Checked new lines for trailing whitespace. No project tests ran.",
                    "只检查了新增行的行尾空白，未运行项目测试。",
                )
                .into(),
            ));
        }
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
        let finding = if !result.status.success() {
            Finding::Failed
        } else if missing {
            Finding::MissingTool
        } else {
            Finding::Whitespace
        };
        let why = if missing {
            format!(
                "{} {} · {}",
                tr("Missing tool", "缺少工具"),
                spec[0],
                spec.join(" ")
            )
        } else {
            tr(
                "No supported test layout detected.",
                "未识别到支持的测试目录结构。",
            )
            .into()
        };
        let details: String = String::from_utf8_lossy(&result.stdout)
            .chars()
            .take(4096)
            .collect();
        return Ok((
            tr("Whitespace only", "仅检查空白字符").into(),
            finding,
            format!("{why}\ngit diff --check\n{details}"),
        ));
    }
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
    Ok((
        label,
        Finding::report(&r),
        format!("{}\n{}", r.outcome, r.text),
    ))
}
