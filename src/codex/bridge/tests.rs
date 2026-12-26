use super::*;

#[test]
fn model_policy_rebuilds_untrusted_requests() {
    let mut raw = json!({"model":connector::MODEL,"stream":true,"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"hi"}]}],
      "tools":[{"type":"web_search"},{"type":"mcp","server_url":"https://example.invalid"},{"type":"function","name":"shell"}],
      "store":true,"previous_response_id":"outside","background":true,"url":"elsewhere","headers":{"X":"Y"}});
    let clean = request(raw.to_string().as_bytes()).unwrap();
    assert_eq!(clean["store"], false);
    assert_eq!(clean["tools"].as_array().unwrap().len(), 1);
    for k in ["previous_response_id", "background", "url", "headers"] {
        assert!(clean.get(k).is_none())
    }
    raw["model"] = "other".into();
    assert!(request(raw.to_string().as_bytes()).is_err());
    raw["model"] = connector::MODEL.into();
    raw["input"][0]["content"][0] =
        json!({"type":"input_file","file_url":"https://example.invalid/"});
    assert!(request(raw.to_string().as_bytes()).is_err());
    raw["input"][0]["content"][0] =
        json!({"type":"input_text","text":"sk-exampleABCDEFGH12345678"});
    assert!(request(raw.to_string().as_bytes()).is_err());
    assert!(packet(&u32::MAX.to_be_bytes()[..]).is_err());
}

pub(in crate::codex) fn events(item: Value, id: usize) -> Vec<u8> {
    let mut response = json!({"id":format!("resp_{id}"),"object":"response","created_at":1680000000,"status":"in_progress","model":connector::MODEL,"output":[]});
    let mut pending = item.clone();
    pending["status"] = "in_progress".into();
    if pending["type"] == "message" {
        pending["content"] = json!([]);
    }
    let mut rows = vec![
        json!({"type":"response.created","response":response}),
        json!({"type":"response.output_item.added","output_index":0,"item":pending}),
        json!({"type":"response.output_item.done","output_index":0,"item":item}),
    ];
    response["output"] = json!([item]);
    response["status"] = "completed".into();
    response["usage"] = json!({"input_tokens":1,"output_tokens":2,"total_tokens":3});
    rows.push(json!({"type":"response.completed","response":response}));
    let mut bytes = vec![];
    for (i, mut row) in rows.into_iter().enumerate() {
        row["sequence_number"] = i.into();
        writeln!(
            bytes,
            "event: {}\ndata: {row}\n",
            row["type"].as_str().unwrap()
        )
        .unwrap();
    }
    bytes
}

#[test]
#[ignore = "requires OS sandbox, a built mOne binary and real native Codex CLI. No API key or network"]
fn isolated_codex_fixture() {
    exercise(false);
    exercise(true);
}

fn exercise(with_git: bool) {
    let exe = std::env::var("FON_TEST_BIN").unwrap();
    let cli = std::env::var("FON_TEST_CODEX").unwrap();
    let root = crate::demo::create_temp_project("isolated-codex").unwrap();
    fs::write(root.join("note.txt"), "original\n").unwrap();
    fs::write(root.join(".env"), "private-sentinel").unwrap();
    if with_git {
        use crate::git;
        fs::write(root.join(".gitignore"), ".env\n").unwrap();
        fs::write(root.join(".gitattributes"), "*.txt text eol=lf\n").unwrap();
        git::output(git::command(&root).args(["init", "-q"])).unwrap();
        git::output(git::command(&root).args(["add", "."])).unwrap();
        git::output(git::command(&root).args([
            "-c",
            "user.name=mOne",
            "-c",
            "user.email=fixture@mOne.invalid",
            "commit",
            "--no-gpg-sign",
            "-qm",
            "fixture",
        ]))
        .unwrap();
    }
    let task = Task::create(&root, "A", None).unwrap();
    assert_eq!(task.native(), !with_git);
    let (exe, cli) = (Path::new(&exe), Path::new(&cli));
    for cancel in [true, false] {
        let start = Instant::now();
        let stopped = AtomicBool::new(false);
        let mut calls = 0;
        let result = exchange(
            &task,
            exe,
            cli,
            "mOne-fixture-prompt".into(),
            &|| {
                if stopped.load(Ordering::Acquire) {
                    return Err("fixture cancelled".into());
                }
                if start.elapsed() > Duration::from_secs(60) {
                    return Err("Test timeout".into());
                }
                Ok(())
            },
            |body| {
                calls += 1;
                assert!(body.to_string().contains("mOne-fixture-prompt"));
                assert!(!body.to_string().contains("private-sentinel"));
                if calls == 1 {
                    // Codex itself may mount an empty read-only .git placeholder.
                    let cmd = r#"test ! -e .env && test ! -e .git/config && test ! -e /mnt/c && test -z "$FON_OPENAI_API_KEY" && test -z "$OPENAI_API_KEY" && test -z "$WSL_INTEROP" && test -r /proc/net/route && test "$(wc -l < /proc/net/route)" -eq 1 && printf 'isolated edit\n' > note.txt && printf 'check-ok'"#;
                    return Ok(events(
                        json!({"type":"function_call","id":"fc_1","call_id":"call_one","status":"completed","name":"exec_command","arguments":json!({"cmd":cmd,"login":false}).to_string()}),
                        calls,
                    ));
                }
                let output = body["input"].as_array().unwrap().last().unwrap()["output"]
                    .as_str()
                    .unwrap();
                assert!(output.contains("check-ok"), "{output}");
                if cancel {
                    stopped.store(true, Ordering::Release);
                }
                Ok(events(
                    json!({"type":"message","id":"msg_1","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Local model OK","annotations":[]}]}),
                    calls,
                ))
            },
        );
        assert_eq!(
            fs::read_to_string(root.join("note.txt")).unwrap(),
            "original\n"
        );
        if cancel {
            assert_eq!(result.unwrap_err().to_string(), "fixture cancelled");
            assert!(task.patch(None).unwrap().is_empty());
        } else {
            assert_eq!(result.unwrap(), "Local model OK");
            let patch = task.patch(None).unwrap();
            assert_eq!(
                fs::read_to_string(task.work().join("note.txt")).unwrap(),
                "isolated edit\n"
            );
            task.apply_reviewed(&root, &patch).unwrap();
            assert_eq!(
                fs::read_to_string(root.join("note.txt")).unwrap(),
                "isolated edit\n"
            );
        }
        assert_eq!(calls, 2);
    }
    fs::remove_dir_all(root).unwrap();
}
