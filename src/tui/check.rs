use crate::{Result, Task, compare, tr};
use std::{
    io::{self, Read},
    process::{Child, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub struct Check {
    child: Child,
    stdout: JoinHandle<io::Result<String>>,
    stderr: JoinHandle<io::Result<String>>,
    start: Instant,
}

pub struct Report {
    pub success: bool,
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
            log.push_str("\n[... output truncated ...]");
        }
        Ok(log)
    })
}

impl Check {
    pub fn start(task: &Task, name: &str, command: &[&str]) -> Result<Self> {
        let mut child = compare::program(task, name, command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("NO_COLOR", "1")
            .spawn()
            .map_err(|e| format!("{} · {e}", command[0]))?;
        Ok(Self {
            stdout: capture(child.stdout.take().ok_or("No stdout")?),
            stderr: capture(child.stderr.take().ok_or("No stderr")?),
            child,
            start: Instant::now(),
        })
    }

    pub fn finished(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_some()
            && self.stdout.is_finished()
            && self.stderr.is_finished())
    }

    pub fn finish(mut self) -> Result<Report> {
        let status = self.child.wait()?;
        let stdout = self.stdout.join().map_err(|_| "stdout reader failed")??;
        let stderr = self.stderr.join().map_err(|_| "stderr reader failed")??;
        let mut text = format!("{}\n{}", stdout.trim_end(), stderr.trim_end())
            .trim()
            .to_owned();
        if text.is_empty() {
            text = tr("No output.", "命令没有输出。").into();
        }
        Ok(Report {
            success: status.success(),
            elapsed: self.start.elapsed(),
            text: format!("{status}\n\n{text}"),
        })
    }

    pub fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
