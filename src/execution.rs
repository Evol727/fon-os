use crate::{
    Result, Task, git,
    sandbox::{Policy, Run},
    tr,
};
use std::{
    io::{self, Read},
    process::{Child, Command, ExitStatus, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub fn program(task: &Task, name: &str, argv: &[&str]) -> Command {
    let mut cmd = git::in_dir(argv[0], &task.work());
    cmd.args(&argv[1..])
        .env_remove("FON_CONTEXT")
        .env_remove("FON_OUTBOX")
        .env_remove("FON_CLI")
        .env("FON_TASK", name)
        .env("FON_BASE", &task.base);
    cmd
}

#[derive(Clone, Copy)]
pub enum Outcome {
    Exited(ExitStatus),
    TimedOut(Duration),
}

impl Outcome {
    pub fn code(self) -> Option<i32> {
        match self {
            Self::Exited(status) => status.code(),
            Self::TimedOut(_) => Some(124),
        }
    }

    pub fn success(self) -> bool {
        matches!(self, Self::Exited(status) if status.success())
    }
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exited(status) if crate::settings::is_chinese() => match status.code() {
                Some(code) => write!(f, "退出码 {code}"),
                None => write!(f, "进程被系统中止"),
            },
            Self::Exited(status) => write!(f, "{status}"),
            Self::TimedOut(limit) => write!(
                f,
                "{} ({}{}) · {}",
                tr("Sandbox timed out", "沙箱运行超时"),
                limit.as_secs(),
                tr("s", " 秒"),
                tr("Changes discarded.", "已放弃本次改动。")
            ),
        }
    }
}

// Never deliver project messages to automatic tests or comparison commands.
pub enum Purpose {
    Task,
    Check { quiet: bool },
}

pub fn status(policy: Policy, task: &Task, mut cmd: Command, purpose: Purpose) -> Result<Outcome> {
    let quiet = matches!(purpose, Purpose::Check { quiet: true });
    if policy == Policy::Host {
        if quiet {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
        let outbox = matches!(purpose, Purpose::Task)
            .then(|| crate::relay::Outbox::new(task, &task.dir, &mut cmd))
            .transpose()?;
        let outcome = Outcome::Exited(cmd.status()?);
        if let Some(outbox) = outbox.filter(|_| outcome.success()) {
            if let Some(post) = outbox.take()? {
                outbox.commit(post)?;
            }
        }
        return Ok(outcome);
    }
    let mut check = Check::start(policy, task, cmd, purpose)?;
    while !check.finished()? {
        thread::sleep(Duration::from_millis(10));
    }
    let (status, stdout, stderr) = check.collect(true)?;
    if !quiet {
        let safe = |s: String| {
            s.chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .collect::<String>()
        };
        print!("{}", safe(stdout));
        eprint!("{}", safe(stderr));
        if matches!(status, Outcome::TimedOut(_)) {
            eprintln!("{status}");
        }
    }
    Ok(status)
}

enum Process {
    Host(Child),
    Sandbox(Run, Duration),
}

pub struct Check {
    child: Process,
    status: Option<Outcome>,
    stdout: JoinHandle<io::Result<String>>,
    stderr: JoinHandle<io::Result<String>>,
    start: Instant,
}

pub struct Report {
    pub success: bool,
    pub outcome: Outcome,
    pub elapsed: Duration,
    pub text: String,
}

// Keep bounded output, but drain the pipes so a verbose check can still exit.
fn capture(mut stream: impl Read + Send + 'static) -> JoinHandle<io::Result<String>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        stream.by_ref().take(65536).read_to_end(&mut bytes)?;
        let rest = io::copy(&mut stream, &mut io::sink())?;
        let mut log = String::from_utf8_lossy(&bytes).into_owned();
        if rest > 0 {
            log.push_str(tr("\n[... output truncated ...]", "\n[输出过长，已截断]"));
        }
        Ok(log)
    })
}

impl Check {
    pub fn start(policy: Policy, task: &Task, mut cmd: Command, purpose: Purpose) -> Result<Self> {
        let (child, stdout, stderr) = match policy {
            Policy::Sandbox(limit) => {
                let (child, out, err) = Run::start(task, &cmd, matches!(purpose, Purpose::Task))?;
                (Process::Sandbox(child, limit), capture(out), capture(err))
            }
            Policy::Host => {
                let mut child = cmd
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .env("NO_COLOR", "1")
                    .spawn()
                    .map_err(|e| {
                        format!(
                            "{} {} · {e}",
                            tr("Cannot start", "无法启动"),
                            cmd.get_program().to_string_lossy()
                        )
                    })?;
                let stdout = capture(
                    child
                        .stdout
                        .take()
                        .ok_or(tr("No stdout", "无法读取标准输出"))?,
                );
                let stderr = capture(
                    child
                        .stderr
                        .take()
                        .ok_or(tr("No stderr", "无法读取错误输出"))?,
                );
                (Process::Host(child), stdout, stderr)
            }
        };
        Ok(Self {
            stdout,
            stderr,
            child,
            status: None,
            start: Instant::now(),
        })
    }

    pub fn finished(&mut self) -> io::Result<bool> {
        if self.status.is_none() {
            self.status = match &mut self.child {
                Process::Host(child) => child.try_wait()?.map(Outcome::Exited),
                Process::Sandbox(child, limit) => {
                    if self.start.elapsed() >= *limit {
                        // Never import after a deadline, even when the child
                        // races termination and reports a successful exit.
                        child.terminate()?;
                        Some(Outcome::TimedOut(*limit))
                    } else {
                        child.try_wait()?.map(Outcome::Exited)
                    }
                }
            };
        }
        Ok(self.status.is_some() && self.stdout.is_finished() && self.stderr.is_finished())
    }

    fn collect(self, import: bool) -> Result<(Outcome, String, String)> {
        let status = self
            .status
            .ok_or(tr("Process still running", "程序仍在运行"))?;
        let stdout = self
            .stdout
            .join()
            .map_err(|_| tr("stdout reader failed", "读取标准输出失败"))??;
        let stderr = self
            .stderr
            .join()
            .map_err(|_| tr("stderr reader failed", "读取错误输出失败"))??;
        if import && status.success() {
            if let Process::Sandbox(run, _) = self.child {
                run.import()?;
            }
        }
        Ok((status, stdout, stderr))
    }

    pub fn finish(self) -> Result<Report> {
        self.report(true)
    }

    // Automated checks are observers. Never merge their build artifacts
    // or any edits made by a test into the copy under review.
    pub fn report(self, import: bool) -> Result<Report> {
        let elapsed = self.start.elapsed();
        let (status, stdout, stderr) = self.collect(import)?;
        let text = format!("{}\n{}", stdout.trim_end(), stderr.trim_end())
            .trim()
            .to_owned();
        Ok(Report {
            success: status.success(),
            outcome: status,
            elapsed,
            text,
        })
    }

    pub fn stop(mut self) {
        if let Process::Host(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
