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
                        Ok(Commands {
                            login: Some(fixture(dir, auth)),
                            exec: fixture(dir, mode),
                            route: None,
                        })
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
    let cmd = execution(Path::new("codex"), Path::new("copy"), None, false).unwrap();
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
        "web_search=\"disabled\"",
        "memories.use_memories=false",
        "memories.generate_memories=false",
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

#[test]
fn custom_provider_only_passes_a_scoped_key_to_the_cli() {
    let p = Profile::new(
        "vendor/model-x",
        "https://api.example.org/v1/responses",
        "test-token",
        None,
    )
    .unwrap();
    let cmd = execution(Path::new("codex"), Path::new("copy"), Some(&p), false).unwrap();
    let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
    for setting in [
        "--ignore-user-config",
        "workspace-write",
        "sandbox_workspace_write.network_access=false",
        "model=\"vendor/model-x\"",
        "model_provider=\"mone_custom\"",
        "cli_auth_credentials_store=\"ephemeral\"",
        "model_providers.mone_custom.base_url=\"https://api.example.org/v1\"",
        "model_providers.mone_custom.env_key=\"MONE_CODEX_API_KEY\"",
        "shell_environment_policy.exclude=[\"MONE_CODEX_API_KEY\"]",
    ] {
        assert!(args.contains(&setting), "{setting}");
    }
    assert!(!args.iter().any(|s| s.contains("test-token")));
    assert!(
        cmd.get_envs()
            .any(|(k, v)| k == PROVIDER_KEY && v == Some("test-token".as_ref()))
    );
    let local = Profile::new("local:latest", "http://127.0.0.1:1234/v1", "", None).unwrap();
    let cmd = execution(Path::new("codex"), Path::new("copy"), Some(&local), false).unwrap();
    assert!(
        !cmd.get_args()
            .any(|s| s.to_string_lossy().contains("env_key"))
    );
    assert!(
        cmd.get_envs()
            .any(|(k, v)| k == PROVIDER_KEY && v.is_none())
    );
}

#[test]
#[ignore = "requires native Codex CLI and OS sandbox; loopback stub, no account or external model"]
fn custom_codex_fixture() {
    for key in ["local-stub-key", ""] {
        exercise_provider(key, Wire::Responses);
    }
}

#[test]
#[ignore = "requires native Codex, curl and OS sandbox; loopback Chat Completions fixture"]
fn chat_codex_fixture() {
    exercise_provider("local-stub-key", Wire::Chat);
}

#[test]
#[ignore = "requires native Codex, curl and OS sandbox; loopback Anthropic Messages fixture"]
fn messages_codex_fixture() {
    exercise_provider("local-stub-key", Wire::Messages);
}

fn exercise_provider(key: &str, wire: Wire) {
    use crate::codex::bridge::tests::events;
    use serde_json::{Value, json};
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };
    let cli = crate::agent::local_codex().unwrap();
    let root = crate::demo::create_temp_project("custom-codex").unwrap();
    fs::write(root.join("note.txt"), "original\n").unwrap();
    let task = Task::create(&root, "A", None).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/custom/v1", server.local_addr().unwrap());
    let profile = Profile::new_with_wire("custom-test-42", &url, key, None, wire).unwrap();
    #[cfg(windows)]
    let profile = {
        let mut p = profile;
        p.remember(true).unwrap();
        p
    };
    let (tx, rx) = mpsc::sync_channel(50);
    let stop = AtomicBool::new(false);
    // Windows provisions the elevated sandbox per Codex home. Use its
    // existing sandbox with ephemeral auth, as in Studio. A fake Windows
    // home would trigger interactive OS setup in the middle of this test.
    #[cfg(not(windows))]
    let home = {
        let path = root.join("test-codex-home");
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("auth.json"),
            r#"{"OPENAI_API_KEY":"unrelated-login-sentinel"}"#,
        )
        .unwrap();
        path
    };
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            exchange(
                &task,
                "fixture-request".into(),
                Duration::from_secs(60),
                &tx,
                &stop,
                |dir| {
                    let mut commands = prepare(&cli, dir, Some(&profile))?;
                    if wire != Wire::Responses {
                        assert!(commands.route.is_some());
                        assert!(
                            !commands
                                .exec
                                .get_envs()
                                .any(|(_, v)| v == Some(key.as_ref()))
                        );
                        assert!(
                            !commands
                                .exec
                                .get_args()
                                .any(|a| a.to_string_lossy().contains(key))
                        );
                    }
                    #[cfg(not(windows))]
                    commands.exec.env("CODEX_HOME", &home);
                    commands.exec.env("NO_PROXY", "127.0.0.1");
                    Ok(commands)
                },
            )
            .map_err(|e| e.to_string())
        });
        let mut calls = 0;
        while !worker.is_finished() {
            let Ok((socket, _)) = server.accept() else {
                thread::sleep(Duration::from_millis(30));
                continue;
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(socket);
            let mut headers = String::new();
            while reader.read_line(&mut headers).unwrap() > 2 {}
            assert!(headers.starts_with(&format!("POST /custom/v1{} ", wire.path())));
            let lower = headers.to_ascii_lowercase();
            assert!(!lower.contains("unrelated-login-sentinel"));
            let auth = lower
                .lines()
                .find_map(|h| h.strip_prefix("authorization: "));
            if wire == Wire::Messages {
                assert!(auth.is_none());
                assert!(lower.contains("x-api-key: local-stub-key\r\n"));
                assert!(lower.contains("anthropic-version: 2023-06-01\r\n"));
            } else {
                assert_eq!(auth, (!key.is_empty()).then_some("bearer local-stub-key"));
                assert!(!lower.contains("x-api-key:"));
            }
            let n = lower
                .lines()
                .find_map(|h| h.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut bytes = vec![0; n];
            reader.read_exact(&mut bytes).unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["model"], "custom-test-42");
            assert!(body.to_string().contains("fixture-request"));
            assert!(!body.to_string().contains("local-stub-key"));
            calls += 1;
            let data = if calls == 1 {
                #[cfg(windows)]
                let cmd = "if ($env:MONE_CODEX_API_KEY) { exit 1 }; Set-Content -LiteralPath note.txt -Value changed; Write-Output 'tool-ok'";
                #[cfg(not(windows))]
                let cmd = r#"test -z "$MONE_CODEX_API_KEY" && printf 'changed\n' > note.txt && printf 'tool-ok'"#;
                let args = json!({"cmd":cmd,"login":false}).to_string();
                match wire {
                    Wire::Responses => events(
                        json!({"type":"function_call","id":"fc_1","call_id":"call_one","status":"completed","name":"exec_command","arguments":args}),
                        calls,
                    ),
                    _ => adapted_fixture(wire, &body, Some(args)),
                }
            } else {
                if wire == Wire::Responses {
                    let result = body["input"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|v| v["type"] == "function_call_output")
                        .unwrap();
                    assert!(
                        result["output"].as_str().unwrap().contains("tool-ok"),
                        "{result}"
                    );
                    events(
                        json!({"type":"message","id":"msg_1","role":"assistant","status":"completed","content":[{"type":"output_text","text":"model-ok","annotations":[]}]}),
                        calls,
                    )
                } else {
                    adapted_fixture(wire, &body, None)
                }
            };
            let mut socket = reader.into_inner();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).unwrap();
            socket.write_all(&data).unwrap();
        }
        let result = worker.join().unwrap();
        assert_eq!(
            calls,
            2,
            "{result:?}, events {:?}",
            rx.try_iter().collect::<Vec<_>>()
        );
        assert_eq!(result.unwrap(), "model-ok");
    });
    assert_eq!(
        fs::read_to_string(task.work().join("note.txt"))
            .unwrap()
            .trim(),
        "changed"
    );
    assert_eq!(
        fs::read_to_string(root.join("note.txt")).unwrap().trim(),
        "original"
    );
    fs::remove_dir_all(root).unwrap();
}

fn adapted_fixture(wire: Wire, request: &serde_json::Value, args: Option<String>) -> Vec<u8> {
    use serde_json::json;
    assert!(request.get("input").is_none());
    assert_eq!(request["stream"], true);
    let messages = request["messages"].as_array().unwrap();
    let tools = request["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .filter_map(|t| {
            t["name"]
                .as_str()
                .or_else(|| t["function"]["name"].as_str())
        })
        .collect();
    assert!(names.contains(&"exec_command"), "{names:?}");
    if args.is_none() {
        assert!(messages.iter().any(|m| m.to_string().contains("tool-ok")));
    }
    let frames = match wire {
        Wire::Chat => {
            if let Some(args) = args {
                let (a, b) = args.split_at(6);
                vec![
                    json!({"choices":[{"delta":{"role":"assistant","reasoning_content":"test-reasoning","tool_calls":[{"index":0,"id":"call_one","type":"function","function":{"name":"exec_command","arguments":a}}]}}]}),
                    json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":b}}]},"finish_reason":"tool_calls"}]}),
                ]
            } else {
                assert!(
                    messages
                        .iter()
                        .any(|m| m["role"] == "tool" && m["tool_call_id"] == "call_one")
                );
                assert!(messages.iter().any(
                    |m| m["role"] == "assistant" && m["reasoning_content"] == "test-reasoning"
                ));
                vec![
                    json!({"choices":[{"delta":{"content":"model-"} }]}),
                    json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":2}}),
                ]
            }
        }
        Wire::Messages => {
            let (start, delta, finish) = if let Some(args) = args {
                (
                    json!({"type":"tool_use","id":"call_one","name":"exec_command","input":{}}),
                    json!({"type":"input_json_delta","partial_json":args}),
                    "tool_use",
                )
            } else {
                assert!(
                    messages
                        .iter()
                        .filter_map(|m| m["content"].as_array())
                        .flatten()
                        .any(|v| v["type"] == "tool_result" && v["tool_use_id"] == "call_one")
                );
                (
                    json!({"type":"text","text":""}),
                    json!({"type":"text_delta","text":"model-ok"}),
                    "end_turn",
                )
            };
            vec![
                json!({"type":"message_start","message":{"id":"msg_test","role":"assistant","content":[],"usage":{"input_tokens":12}}}),
                json!({"type":"content_block_start","index":0,"content_block":start}),
                json!({"type":"content_block_delta","index":0,"delta":delta}),
                json!({"type":"content_block_stop","index":0}),
                json!({"type":"message_delta","delta":{"stop_reason":finish},"usage":{"output_tokens":2}}),
                json!({"type":"message_stop"}),
            ]
        }
        Wire::Responses => unreachable!(),
    };
    let mut bytes = Vec::new();
    for frame in frames {
        writeln!(bytes, "data: {frame}\n").unwrap();
    }
    if wire == Wire::Chat {
        bytes.extend_from_slice(b"data: [DONE]\n\n");
    }
    bytes
}
