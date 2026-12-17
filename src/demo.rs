use super::{Result, Task, compare, git, tr};
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn show(interactive: bool) -> Result<()> {
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let root = std::env::temp_dir().join(format!("fon-demo-{id}"));
    fs::create_dir(&root)?;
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
        return Err("Fork verification failed".into());
    }
    fs::write(&fork, read(&fork)?.replace("debug=true", "debug=false"))?;

    println!(
        "\n   {}    name=demo    debug=true\n   A       name=Fon     debug=true\n   B       name=Fon     debug=false\n",
        tr("Base", "原版")
    );
    println!(
        "{}",
        tr(
            "Run the same check in both copies: is debug off?",
            "在两份副本里做同一个检查，看看调试模式是否已关闭。"
        )
    );
    let checks = compare::compare(
        &root,
        &[
            "A",
            "B",
            "--",
            "git",
            "grep",
            "-q",
            "-F",
            "debug=false",
            "--",
            "app.ini",
        ],
    )?;
    if checks != [Some(1), Some(0)] {
        return Err(tr(
            "Unexpected check results. Demo stopped before apply.",
            "测试结果不符合预期，演示已在写回前停止。",
        )
        .into());
    }
    if read(&file)? != original || read(&edit)? != "name=Fon\ndebug=true\n" {
        return Err("Workspace verification failed".into());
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
        return Err("Apply verification failed".into());
    }
    println!("\n{}\n{}", file.display(), read(&file)?);
    Ok(())
}
