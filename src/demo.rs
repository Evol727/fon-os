use super::{Result, Task, compare, git, tr};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) fn create_temp_project(name: &str) -> Result<PathBuf> {
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let base = std::env::temp_dir().join(format!("fon-{name}-{id}"));
    Ok(reserve_dir(&base)?)
}

// Concurrent demos can see the same clock tick. Only use a directory we created.
fn reserve_dir(base: &Path) -> io::Result<PathBuf> {
    let mut root = base.to_owned();
    let mut suffix = 0;
    loop {
        match fs::create_dir(&root) {
            Ok(()) => return Ok(root),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && suffix < 100 => {
                suffix += 1;
                root = base.with_extension(suffix.to_string());
            }
            Err(e) => return Err(e),
        }
    }
}

#[test]
fn simultaneous_demos_keep_separate_projects() {
    let parent = create_temp_project("test").unwrap();
    let base = parent.join("fon-shipping-123");
    let first = reserve_dir(&base).unwrap();
    let second = reserve_dir(&base).unwrap();
    assert_ne!(first, second);
    fs::remove_dir(first).unwrap();
    fs::remove_dir(second).unwrap();
    fs::remove_dir(parent).unwrap();
}

pub fn show(interactive: bool, policy: crate::sandbox::Policy) -> Result<()> {
    let root = create_temp_project("demo")?;
    println!(
        "Fon  /  {}\n{}\n",
        tr("Two attempts, one patch", "两种方案，选一份改动"),
        root.display()
    );
    git::output(git::command(&root).args(["init", "-q"]))?;
    let file = root.join("app.ini");
    let original = "name=demo\ndebug=true\n";
    fs::write(&file, original)?;
    git::output(git::command(&root).args(["add", "app.ini"]))?;
    git::output(git::command(&root).args([
        "-c",
        "user.name=Fon Demo",
        "-c",
        "user.email=demo@example.invalid",
        "commit",
        "--no-gpg-sign",
        "-qm",
        "Start",
    ]))?;

    println!(
        "{}",
        tr(
            "Goal: rename the app to Fon and turn debug mode off.\nPreset edits in a temporary Git project. No AI connection.",
            "任务：把应用改名为 Fon，同时关闭调试模式。\n这是临时 Git 项目中的预设改动，无需 AI 账号。"
        )
    );
    let a = Task::create(&root, "A", None)?;
    let edit = a.work().join("app.ini");
    fs::write(&edit, "name=Fon\ndebug=true\n")?;
    let b = Task::create(&root, "B", Some(&a))?;
    let fork = b.work().join("app.ini");
    let read = |path: &std::path::Path| -> Result<String> {
        Ok(fs::read_to_string(path)?.replace("\r\n", "\n"))
    };
    if read(&fork)? != read(&edit)? {
        return Err(tr("Fork verification failed.", "分叉后的文件与原副本不一致。").into());
    }
    fs::write(&fork, read(&fork)?.replace("debug=true", "debug=false"))?;

    println!(
        "{}",
        tr(
            "\n   Base    name=demo    debug=true\n   A       name=Fon     debug=true\n   B       name=Fon     debug=false\n",
            "\n   原版    应用名 demo    调试开启\n   A       应用名 Fon     调试开启\n   B       应用名 Fon     调试关闭\n"
        )
    );
    println!(
        "{}",
        tr(
            "Run the same check in both copies: is debug off?",
            "在两份副本里做同一个检查，看看调试模式是否已关闭。"
        )
    );
    let check: &[&str] = if cfg!(windows) && matches!(policy, crate::sandbox::Policy::Sandbox(_)) {
        &[
            "A",
            "B",
            "--",
            "findstr.exe",
            "/L",
            "debug=false",
            "app.ini",
        ]
    } else {
        &[
            "A",
            "B",
            "--",
            "git",
            "grep",
            "--no-index",
            "-q",
            "-F",
            "debug=false",
            "--",
            "app.ini",
        ]
    };
    let checks = compare::compare(&root, check, policy)?;
    if checks != [Some(1), Some(0)] {
        return Err(tr(
            "Unexpected check results. Demo stopped before apply.",
            "测试结果不符合预期，演示已在写回前停止。",
        )
        .into());
    }
    if read(&file)? != original || read(&edit)? != "name=Fon\ndebug=true\n" {
        return Err(tr(
            "Workspace verification failed.",
            "副本校验失败，原始文件或方案 A 发生变化。",
        )
        .into());
    }
    println!(
        "\n{}",
        tr(
            "A only changed the name. B kept the rename and also disabled debug.",
            "A 只改了名字，没通过检查。B 接着 A 的修改关闭了调试，通过了检查。"
        )
    );
    let selected = if interactive {
        println!(
            "{}",
            tr(
                "Choose A or B to apply to the demo. Press Enter to keep the original.",
                "输入 A 或 B 后回车，将它写回示例项目。直接回车保留原文。"
            )
        );
        let mut choice = String::new();
        std::io::stdin().read_line(&mut choice)?;
        match choice.trim().to_ascii_uppercase().as_str() {
            "A" => &a,
            "B" => &b,
            _ => {
                println!("{}", tr("Original unchanged.", "保留原文。"));
                return Ok(());
            }
        }
    } else {
        println!("{}", tr("Demo picks B.", "自动演示选择 B。"));
        &b
    };
    selected.apply(&root, true)?;
    selected.apply(&root, false)?;
    if read(&file)? != read(&selected.work().join("app.ini"))? {
        return Err(tr(
            "Apply verification failed.",
            "写回后文件内容与所选方案不一致。",
        )
        .into());
    }
    println!("\n{}\n{}", file.display(), read(&file)?);
    Ok(())
}
