#![forbid(unsafe_code)]

mod agent;
mod codex;
mod compare;
mod connector;
mod demo;
mod execution;
mod git;
mod native;
mod protection;
mod relay;
mod sandbox;
mod save;
mod settings;
mod snapshot;
mod tui;
mod workspace;

use save::Save;
use settings::tr;
use std::{
    env,
    io::{IsTerminal, Write},
    path::Path,
    process::ExitCode,
};
use workspace::Task;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn help() {
    println!(
        "{}",
        tr(
            "mOne · Try changes in a copy of your project

  mOne home [FOLDER]               Open the project picker or a project
  mOne studio [FOLDER]             Describe a task, find a project, review results
  mOne studio --terminal [FOLDER]  Use the keyboard-friendly terminal interface
  mOne lang [en|zh]                Show or save the language. F2 opens the language picker.
  mOne save A TITLE                Save A's files, including Git-visible new files
  mOne saves                       List saves, newest first
  mOne load ID_OR_TITLE B          Restore to a NEW workspace B
  mOne agents                      Find installed coding assistants
  mOne send A B TEXT               Send a conclusion from A to B
  mOne share A KEY VALUE           Publish a project memory entry from A
  mOne context B [--after ID]      Show B's messages and current memory as JSON
  mOne agent A codex [-- ARGS...]  Save A, then start a trusted CLI in A
  mOne tui [-- COMMAND ...]        Review workspaces and optional check results
  mOne tui --demo                   Open the interactive shipping example
  mOne demo [--choose]             Try two edits in a temporary project
  mOne new A                       Copy a folder or a clean Git project
  mOne run A -- COMMAND [ARGS...]  Run a trusted program in A
  mOne fork A B                    Copy A including in-progress changes
  mOne list [--json]               List workspaces and base commits
  mOne path A                      Print A's absolute working directory
  mOne compare [--json] A B [C ...] [-- COMMAND ...]
                                   Compare size and optional check results
  mOne diff A [B]                  Show base → A or A → B
  mOne apply A [--check]           Apply without staging, or only check
  mOne discard A                   Move A into .fon/archive, keeping files

Prefix a command with --sandbox for offline, non-interactive execution:
  mOne --sandbox [--timeout SECONDS] run A -- PROGRAM [ARGS...]
Timeout per sandbox command: 300 s by default. FON_TIMEOUT_SECS accepts 1–86400.
--timeout also enables the sandbox. Timeout discards edits and returns 124.
Also works with agent, compare, home and tui. FON_SANDBOX=1 enables it too.
Without a sandbox, programs have host permissions. FON_LANG overrides saved language.",
            "mOne · 在项目副本里试验

  mOne home [目录]                 打开项目首页或指定的项目
  mOne studio [目录]               输入需求，匹配本机项目，查看成果
  mOne studio --terminal [目录]    在终端中打开工作台
  mOne lang [en|zh]                查看或设置语言。界面中按 F2 选择语言
  mOne save A 名称                 保存 A 的文件进度
  mOne saves                       查看存档，最新的在前
  mOne load 编号或名称 B           读档到新副本 B
  mOne agents                      查看可用的编程助手
  mOne send A B 内容               从 A 向 B 发送一条结论
  mOne share A 键 值               从 A 更新项目共享记忆
  mOne context B [--after 序号]     查看 B 的消息和当前共享记忆（JSON）
  mOne agent A codex [-- 参数...]  先存档，再在 A 中启动可信的助手
  mOne tui [-- 程序 参数...]        打开工作区面板，可附加测试命令
  mOne tui --demo                   打开包邮规则的交互演示
  mOne demo [--choose]             在临时项目体验，可自己选 A 或 B
  mOne new A                       从文件夹或干净的 Git 项目创建副本 A
  mOne run A -- 程序 [参数...]     在 A 里运行可信程序
  mOne fork A B                    把 A 当前的文件改动带到副本 B
  mOne list [--json]               列出副本、路径和起点
  mOne path A                      输出 A 的绝对路径
  mOne compare [--json] A B [C ...] [-- 程序 参数...]
                                   比较改动量，可附加同一条测试命令
  mOne diff A [B]                  看起点到 A，或者 A 到 B 的差异
  mOne apply A [--check]           写回原项目，加 --check 只检查
  mOne discard A                   移入 .fon/archive，保留文件

在子命令前加 --sandbox 即可使用离线、非交互式沙箱。
  mOne --sandbox [--timeout 秒数] run A -- 程序 [参数...]
沙箱每条命令默认限时 300 秒。FON_TIMEOUT_SECS 可设为 1 到 86400。
--timeout 也会开启沙箱。超时后放弃改动，返回 124。
也适用于 agent、compare、home 和 tui。设置 FON_SANDBOX=1 同样可以开启。
未开启时程序拥有宿主权限。FON_LANG 环境变量优先于已保存的语言。"
        )
    );
}

fn directory(path: &Path) -> Result<()> {
    let m = path.symlink_metadata()?;
    if !m.file_type().is_dir() {
        return Err(format!(
            "{} {}",
            tr("Expected a directory, not a link:", "目录异常或为链接。"),
            path.display()
        )
        .into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(tr("Reparse points are unsupported.", "不支持重解析点目录。").into());
        }
    }
    Ok(())
}

fn list(root: &Path, json: bool) -> Result<()> {
    let tasks = Task::list(root)?;
    if json {
        print!("[");
        for (i, (name, t)) in tasks.iter().enumerate() {
            if i > 0 {
                print!(",");
            }
            // Only validated names and hexadecimal IDs are interpolated here.
            print!(
                r#"{{"name":"{name}","base":"{}","path":".fon/tasks/{name}/work"}}"#,
                t.base
            );
        }
        println!("]");
    } else {
        if tasks.is_empty() {
            println!(
                "{}",
                tr(
                    "No workspaces. Try 'mOne new A'.",
                    "还没有副本。用 mOne new A 创建。"
                )
            );
        }
        for (name, t) in tasks {
            println!("{name:16}  {}  {}", &t.base[..8], t.work().display());
        }
    }
    Ok(())
}

fn run() -> Result<u8> {
    let root = env::current_dir()?;
    let args = env::args_os()
        .skip(1)
        .map(|s| {
            s.into_string()
                .map_err(|_| tr("Expected UTF-8 arguments", "命令参数必须能用 UTF-8 表示"))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if let ["__codex-bridge"] = args.as_slice() {
        codex::bridge::guest()?;
        return Ok(0);
    }
    let (policy, args) = sandbox::Policy::parse(&args)?;
    #[cfg(windows)]
    match args {
        ["__desktop"] => {
            tui::desktop::serve(&root, tui::Access::studio(policy)?)?;
            return Ok(0);
        }
        [] | ["studio"] | ["studio", _]
            if args.get(1) != Some(&"--help")
                && args.get(1) != Some(&"--terminal")
                && (!args.is_empty() || std::io::stdin().is_terminal())
                && tui::desktop::launch(policy, args.get(1).copied())? =>
        {
            return Ok(0);
        }
        _ => (),
    }
    match args {
        [] if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() => {
            tui::home(&root, None, tui::Access::studio(policy)?)?
        }
        ["home"] => tui::home(&root, None, policy)?,
        ["home", folder] if *folder != "--help" => tui::home(&root, Some(folder), policy)?,
        ["studio"] | ["studio", "--terminal"] => {
            tui::home(&root, None, tui::Access::studio(policy)?)?
        }
        ["studio", "--terminal", folder] => {
            tui::home(&root, Some(folder), tui::Access::studio(policy)?)?
        }
        ["studio", folder] if *folder != "--help" => {
            tui::home(&root, Some(folder), tui::Access::studio(policy)?)?
        }
        [] | ["--help" | "-h" | "help"] | [_, "--help"] => help(),
        ["--version" | "-V"] => println!("mOne {}", env!("CARGO_PKG_VERSION")),
        ["lang"] => println!("{}", settings::current_language().code),
        ["lang", code] => {
            settings::set_language(code)?;
            println!(
                "{} {}",
                tr("Saved", "已保存"),
                settings::current_language().name
            );
        }
        ["save", name, title] => {
            let s = Save::create(&root, name, title)?;
            println!("{}  {}  {}", s.id, s.source, s.name);
        }
        ["saves"] => {
            let saves = Save::list(&root)?;
            if saves.is_empty() {
                println!(
                    "{}",
                    tr(
                        "No saves yet. Try 'mOne save A start'.",
                        "还没有存档。可以用 mOne save A 起点。"
                    )
                );
            }
            for s in saves {
                println!(
                    "{}  {}  {}  {}  {}  {}",
                    s.id,
                    s.source,
                    &s.base[..8],
                    s.when(),
                    s.age(),
                    s.description()
                );
            }
        }
        ["load", query, target] => {
            let save = Save::find(&root, query)?;
            let task = save.load(&root, target)?;
            println!("{} → {}  {}", save.name, target, task.work().display());
        }
        ["agents"] => agent::list(),
        ["send" | "share" | "context", ..] => relay::cli(&root, args)?,
        ["agent", name, tool] | ["agent", name, tool, "--", ..] => {
            let path = agent::resolve(tool).ok_or(tr(
                "Cannot find that CLI. Try 'mOne agents'.",
                "未找到该工具。请用 mOne agents 检查。",
            ))?;
            let (saved, task, cmd) =
                agent::prepare(&root, name, &path, args.get(4..).unwrap_or_default())?;
            eprintln!(
                "{} {} · {} · {}",
                tr("Saved", "已存档"),
                saved.id,
                path.display(),
                policy.label()
            );
            let status = execution::status(policy, &task, cmd, execution::Purpose::Task)?;
            return Ok(status
                .code()
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(1));
        }
        ["tui"] => tui::run(&root, false, &[], policy)?,
        ["tui", "--demo"] => tui::run(&root, true, &[], policy)?,
        ["tui", "--", cmd @ ..] if !cmd.is_empty() => tui::run(&root, false, cmd, policy)?,
        ["demo"] | ["demo", "--choose"] => demo::show(args.len() == 2, policy)?,
        ["new", name] => println!(
            "{} {name}  {}",
            tr("Created", "已创建"),
            Task::create(&root, name, None)?.work().display()
        ),
        ["fork", from, to] => {
            let parent = Task::open(&root, from)?;
            println!(
                "{from} → {to}  {}",
                Task::create(&root, to, Some(&parent))?.work().display()
            );
        }
        ["list"] | ["list", "--json"] => list(&root, args.len() == 2)?,
        ["path", name] => println!("{}", Task::open(&root, name)?.work().display()),
        ["compare", rest @ ..] => {
            let checks = compare::compare(&root, rest, policy)?;
            return Ok(u8::from(checks.into_iter().flatten().any(|code| code != 0)));
        }
        ["diff", name] | ["diff", name, _] => {
            let left = Task::open(&root, name)?;
            let right = args.get(2).map(|n| Task::open(&root, n)).transpose()?;
            let patch = left.patch(right.as_ref())?;
            if patch.is_empty() {
                eprintln!("{}", tr("No differences.", "没有差异。"));
            } else {
                std::io::stdout().lock().write_all(&patch)?;
            }
        }
        ["run", name, "--", argv @ ..] if !argv.is_empty() => {
            let task = Task::open(&root, name)?;
            eprintln!("{name} · {}", policy.label());
            let cmd = execution::program(&task, name, argv);
            let status = execution::status(policy, &task, cmd, execution::Purpose::Task)
                .map_err(|e| format!("{}: {e}", argv[0]))?;
            return Ok(status
                .code()
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(1));
        }
        ["apply", name] | ["apply", name, "--check"] => {
            let check = args.len() == 3;
            Task::open(&root, name)?.apply(&root, check)?;
            println!(
                "{}",
                if check {
                    tr(
                        "Patch applies. Original unchanged.",
                        "检查通过，原项目未修改。",
                    )
                } else {
                    tr(
                        "Applied. Review the files in your project.",
                        "已写回。请在原项目中查看文件。",
                    )
                }
            );
        }
        ["discard", name] => {
            let dest = Task::open(&root, name)?.archive(&root, name)?;
            println!("{} {}", tr("Archived in", "已归档到"), dest.display());
        }
        _ => {
            return Err(tr(
                "Invalid arguments. Run 'mOne --help'.",
                "命令格式不对，请运行 mOne --help。",
            )
            .into());
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("mOne · {err}");
            ExitCode::FAILURE
        }
    }
}
