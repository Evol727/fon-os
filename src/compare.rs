use crate::{Result, Task, git, tr};
use std::path::Path;
use std::process::{Command, Stdio};

pub fn program(task: &Task, name: &str, argv: &[&str]) -> Command {
    let mut cmd = git::in_dir(argv[0], &task.work());
    cmd.args(&argv[1..])
        .env("FON_TASK", name)
        .env("FON_BASE", &task.base);
    cmd
}

struct Row<'a> {
    name: &'a str,
    stats: git::Stats,
    status: Option<i32>,
}

pub fn compare(root: &Path, args: &[&str]) -> Result<Vec<Option<i32>>> {
    let (json, args) = match args {
        ["--json", rest @ ..] => (true, rest),
        _ => (false, args),
    };
    let split = args.iter().position(|&s| s == "--").unwrap_or(args.len());
    let names = &args[..split];
    let argv = args.get(split + 1..).unwrap_or_default();
    if names.len() < 2 || (split < args.len() && argv.is_empty()) {
        return Err("fon compare [--json] A B [C ...] [-- COMMAND ...]".into());
    }
    // Validate all candidates before launching the first check.
    let tasks = names
        .iter()
        .map(|name| Task::open(root, name))
        .collect::<Result<Vec<_>>>()?;
    let base = &tasks[0].base;
    if tasks.iter().any(|t| &t.base != base) {
        return Err(tr(
            "Choose workspaces with the same base commit.",
            "请选择起点相同的副本。",
        )
        .into());
    }
    let mut rows = Vec::new();
    for (&name, task) in names.iter().zip(&tasks) {
        let status = if argv.is_empty() {
            None
        } else {
            let mut cmd = program(task, name, argv);
            cmd.stdin(Stdio::null());
            if json {
                cmd.stdout(Stdio::null()).stderr(Stdio::null());
            } else {
                eprintln!("{} {name}", tr("Checking", "正在检查"));
            }
            let status = cmd
                .status()
                .map_err(|e| format!("{name} · {}: {e}", argv[0]))?;
            Some(status.code().unwrap_or(-1))
        };
        let stats = git::stats(&task.work(), base)?;
        rows.push(Row {
            name,
            stats,
            status,
        });
    }
    let checks = rows.iter().map(|row| row.status).collect();
    if json {
        print!(r#"{{"base":"{base}","results":["#);
        for (
            i,
            Row {
                name,
                stats,
                status,
            },
        ) in rows.iter().enumerate()
        {
            if i > 0 {
                print!(",");
            }
            // Names are validated ASCII identifiers and base is a hexadecimal hash.
            let exit = status.map_or_else(|| "null".to_string(), |code| code.to_string());
            print!(
                r#"{{"name":"{name}","files":{},"added":{},"removed":{},"exit_code":{exit}}}"#,
                stats.files, stats.added, stats.removed
            );
        }
        println!("]}}");
    } else {
        let width = names.iter().map(|n| n.len()).max().unwrap_or(0).max(10);
        println!(
            "\n{:<width$}  {:<10} {:>6} {:>8} {:>8}",
            "WORKSPACE", "CHECK", "FILES", "ADDED", "REMOVED"
        );
        for Row {
            name,
            stats,
            status,
        } in rows
        {
            let verdict = match status {
                None => "—".into(),
                Some(0) => "PASS".into(),
                Some(code) => format!("FAIL ({code})"),
            };
            println!(
                "{name:<width$}  {verdict:<10} {:>6} {:>8} {:>8}",
                stats.files, stats.added, stats.removed
            );
        }
    }
    Ok(checks)
}
