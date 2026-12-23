use super::*;
use std::{env, fs, sync::mpsc};

const PROMPT: &str = "请修改 note.txt\n保留已有改动。";
const FIXTURE: &str = "FON_TEST_LOCAL_TURN";

// Run this test binary as the child on both platforms. No shell, login,
// project data or model connection is needed, including for failure cases.
#[test]
fn cli_fixture() {
    let Ok(mode) = env::var(FIXTURE) else { return };
    assert!(!Path::new(".git").exists() && !Path::new(".env").exists());
    assert!(!env::args().any(|s| s.contains("note.txt")));
    match mode.as_str() {
        "login" => return eprintln!("Logged in using ChatGPT"),
        "api" => return eprintln!("Logged in using an API key"),
        _ => {}
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    assert_eq!(input, PROMPT);
    assert_eq!(fs::read_to_string("note.txt").unwrap().trim(), "pending");
    fs::write("note.txt", "changed\n").unwrap();
    let event = |row: &str| println!("{row}");
    println!();
    event(r#"{"type":"turn.started"}"#);
    if mode == "slow" {
        io::stdout().flush().unwrap();
        thread::sleep(Duration::from_secs(30));
    }
    if mode == "failed" {
        return event(r#"{"type":"turn.failed"}"#);
    }
    if mode == "secret" {
        fs::write(".env", "forbidden").unwrap();
    }
    event(r#"{"type":"item.completed","item":{"type":"agent_message","text":"done"}}"#);
    event(r#"{"type":"turn.completed"}"#);
}

fn fixture(dir: &Path, mode: &str) -> Command {
    let mut c = Command::new(env::current_exe().unwrap());
    c.current_dir(dir).env(FIXTURE, mode).args([
        "--exact",
        "codex::local::tests::cli_fixture",
        "--nocapture",
    ]);
    c
}

#[test]
fn local_turn_uses_stdin_and_commits_only_after_completion() {
    for git in [false, true] {
        let root = crate::demo::create_temp_project("local-chatgpt").unwrap();
        if git {
            use crate::git;
            git::output(git::command(&root).args(["init", "-q"])).unwrap();
            git::output(git::command(&root).args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--no-gpg-sign",
                "--allow-empty",
                "-qm",
                "init",
            ]))
            .unwrap();
        }
        let start = crate::snapshot::Start::capture(&root).unwrap();
        let task = start.create(&root, "A").unwrap();
        assert_eq!(task.native(), !git);
        let file = task.work().join("note.txt");
        fs::write(&file, "pending\n").unwrap();
        let before = task.patch(None).unwrap();
        let stop = AtomicBool::new(false);
        for (auth, mode) in [
            ("api", "ok"),
            ("login", "failed"),
            ("login", "secret"),
            ("login", "slow"),
            ("login", "ok"),
        ] {
            let (tx, rx) = mpsc::sync_channel(20);
            let mut temp = None;
            let run = thread::scope(|s| {
                stop.store(false, Ordering::Release);
                if mode == "slow" {
                    let flag = &stop;
                    s.spawn(move || {
                        while let Ok(event) = rx.recv_timeout(Duration::from_secs(8)) {
                            if event == tr("Codex is working", "Codex 正在处理需求") {
                                flag.store(true, Ordering::Release);
                                return;
                            }
                        }
                        panic!("missing progress");
                    });
                }
                exchange(
                    &task,
                    PROMPT.into(),
                    Duration::from_secs(12),
                    &tx,
                    &stop,
                    |dir| {
                        assert!(!dir.starts_with(&root));
                        temp = Some(dir.to_owned());
                        (fixture(dir, auth), fixture(dir, mode))
                    },
                )
            });
            assert!(!temp.unwrap().exists());
            if auth == "login" && mode == "ok" {
                assert_eq!(run.unwrap(), "done");
                assert_eq!(fs::read_to_string(&file).unwrap().trim(), "changed");
            } else {
                assert!(run.is_err(), "{auth} {mode}");
                assert_eq!(task.patch(None).unwrap(), before);
            }
            assert!(!root.join("note.txt").exists());
        }
        let patch = task.patch(None).unwrap();
        task.apply_reviewed(&root, &patch).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("note.txt")).unwrap().trim(),
            "changed"
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn command_uses_explicit_permissions_and_no_api_environment() {
    let cmd = execution(Path::new("codex"), Path::new("copy"));
    let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(args.last(), Some(&"-"));
    assert!(
        args.windows(2)
            .any(|a| a == ["--sandbox", "workspace-write"])
    );
    for a in [
        "--ignore-user-config",
        "--skip-git-repo-check",
        "--ephemeral",
        "--json",
        "sandbox_workspace_write.network_access=false",
    ] {
        assert!(args.contains(&a));
    }
    for k in [
        "FON_OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_API_KEY",
        "OPENAI_BASE_URL",
    ] {
        assert!(cmd.get_envs().any(|(key, v)| key == k && v.is_none()));
    }
    assert!(!chatgpt_status(&b"Not logged in using ChatGPT\n"[..]).unwrap());
}
