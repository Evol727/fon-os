use super::*;
use ratatui::{Terminal, backend::TestBackend};
use std::{fs, thread, time::Instant};

fn press(app: &mut App, code: KeyCode) -> Result<bool> {
    app.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn settle(app: &mut App) {
    let start = Instant::now();
    while app.busy() {
        assert!(start.elapsed() < Duration::from_secs(60));
        app.advance().unwrap();
        thread::sleep(Duration::from_millis(10));
    }
}

fn render(app: &mut App, w: u16, h: u16) -> TestBackend {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|frame| view::draw(frame, app)).unwrap();
    terminal.backend().clone()
}

fn click(app: &mut App, target: Target) {
    let event = app.controls.click(target);
    if let Some(key) = app.mouse(event) {
        assert!(!app.key(key).unwrap());
    }
}

#[test]
fn timeline_finds_the_last_pre_edit_save_of_the_selected_copy_and_resumes_safely() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let access = Access::studio(Policy::Host).unwrap();
    let mut app = App::new(&root, false, &[], access).unwrap();
    settle(&mut app);
    let path = "src/lib.rs";
    let current =
        |copy: &str| fs::read(Task::open(&root, copy).unwrap().work().join(path)).unwrap();
    let original = fs::read(root.join(path)).unwrap();
    // Git can use different worktree line endings on restore. Compare the
    // reviewed patch, and check the untouched files byte for byte below.
    let before = app.selected().unwrap().patch.clone();
    assert!(!before.is_empty());
    let saved = Save::before_agent(&root, "A", "local-assistant").unwrap();
    let after = b"// local assistant edit\n";
    fs::write(app.selected().unwrap().task.work().join(path), after).unwrap();
    Save::before_agent(&root, "B", "newer").unwrap();
    Save::create(&root, "A", "Before local-assistant").unwrap();
    press(&mut app, F(6)).unwrap();
    for (w, h) in [(60, 16), (80, 24), (96, 28)] {
        press(&mut app, Home).unwrap();
        let screen = format!("{}", render(&mut app, w, h));
        assert!(
            screen.contains(tr("Tab Before AI", "Tab 回到 AI 动手前")),
            "{screen}"
        );
        click(&mut app, Target::Key(Tab));
        let screen = format!("{}", render(&mut app, w, h));
        assert!(
            screen.contains(&saved.id.to_string()) && screen.contains("local-assistant"),
            "{screen}"
        );
    }
    press(&mut app, Enter).unwrap();
    let screen = format!("{}", render(&mut app, 60, 16));
    assert!(
        screen.contains(tr("stay intact", "保留")) && screen.contains("[C]"),
        "{screen}"
    );
    press(&mut app, Enter).unwrap();
    settle(&mut app);
    assert_eq!(app.selected().unwrap().patch, before);
    assert_eq!(current("A"), after);
    assert_eq!(fs::read(root.join(path)).unwrap(), original);
    assert_eq!(app.selected().unwrap().name, "C");
    let state = Some(root.join(".fon/test-state"));
    let mut history = projects::Projects::read(state.clone());
    history
        .remember(&root, &app.selected().unwrap().name)
        .unwrap();
    let history = projects::Projects::read(state);
    let mut reopened = App::new(&root, false, &[], access).unwrap();
    reopened.resume(&history);
    settle(&mut reopened);
    assert_eq!(reopened.selected().unwrap().name, "C");
    assert!(!reopened.checking && reopened.command.is_empty() && reopened.launch.is_none());
    assert!(matches!(reopened.mode, Mode::Browse));
    Task::open(&root, "C").unwrap().archive(&root, "C").unwrap();
    reopened.reload(false, "").unwrap();
    reopened.resume(&history);
    assert!(reopened.notice.contains("F6"));
    assert!(reopened.launch.is_none());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn text_fields_keep_ime_text_and_do_not_use_browse_shortcuts() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, false, &[], Access::studio(Policy::Host).unwrap()).unwrap();
    settle(&mut app);
    for mode in [
        Mode::Custom(String::new()),
        Mode::Save(String::new()),
        Mode::Compose {
            targets: vec![],
            index: 0,
            text: String::new(),
        },
    ] {
        app.mode = mode;
        let literal = "中文AaＳｎqQfFlsLtyY";
        for c in literal.chars() {
            assert!(!press(&mut app, Char(c)).unwrap());
        }
        for key in [F(3), F(4), F(5), F(6), F(7), F(8), F(9)] {
            press(&mut app, key).unwrap();
        }
        assert!(app.access.can_request_network && app.launch.is_none());
        match &app.mode {
            Mode::Custom(s) | Mode::Save(s) | Mode::Compose { text: s, .. } => {
                assert_eq!(s, literal)
            }
            _ => panic!("a shortcut escaped the editor"),
        }
        press(&mut app, Esc).unwrap();
    }
    press(&mut app, F(4)).unwrap();
    for c in "qNFtlyY".chars() {
        assert!(!press(&mut app, Char(c)).unwrap());
    }
    assert!(matches!(app.mode,Mode::Name {ref input, ..} if input == "qNFtlyY"));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn collaboration_routes_notes_and_messages_by_workspace() {
    use KeyCode::*;
    use Target::Key;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, true, &[], Policy::Host).unwrap();
    settle(&mut app);
    render(&mut app, 60, 16);
    click(&mut app, Key(F(9)));
    let inbox = format!("{}", render(&mut app, 100, 28));
    for label in [
        "limit_cents",
        "5000",
        "A  → B",
        tr("still costs extra", "仍然要付运费"),
    ] {
        assert!(inbox.contains(label), "{inbox}");
    }
    click(&mut app, Key(Enter));
    render(&mut app, 60, 16);
    click(&mut app, Key(Tab));
    for c in "已修正边界".chars() {
        press(&mut app, Char(c)).unwrap();
    }
    render(&mut app, 60, 16);
    click(&mut app, Key(Enter));
    press(&mut app, Up).unwrap();
    press(&mut app, F(9)).unwrap();
    let screen = format!("{}", render(&mut app, 100, 28));
    assert!(
        screen.contains("已修正边界") && screen.contains("B  → A"),
        "{screen}"
    );
    assert!(!screen.contains(tr("still costs extra", "仍然要付运费")));
    press(&mut app, Enter).unwrap();
    for c in "reviewed".chars() {
        press(&mut app, Char(c)).unwrap();
    }
    press(&mut app, Enter).unwrap();
    press(&mut app, Down).unwrap();
    press(&mut app, F(9)).unwrap();
    let screen = format!("{}", render(&mut app, 100, 28));
    assert!(
        screen.contains("note-A") && screen.contains("reviewed"),
        "{screen}"
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn smart_sandbox_previews_only_the_summary_and_blocks_unreviewed_sends() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let access = Access::studio(Policy::Host).unwrap();
    let mut app = App::new(&root, true, &[], access).unwrap();
    settle(&mut app);
    app.rows[app.selected].status = Status::Done(Report {
        success: false,
        outcome: execution::Outcome::TimedOut(Duration::from_secs(4)),
        elapsed: Duration::from_secs(4),
        text: "NEVER_SEND_LOG".into(),
    });
    for (width, height) in [(60, 16), (80, 24), (115, 32)] {
        render(&mut app, width, height);
        click(&mut app, Target::Key(F(10)));
        let screen = format!("{}", render(&mut app, width, height));
        assert!(screen.contains(tr("Timed out", "运行超时")), "{screen}");
        for c in "检查 test".chars() {
            press(&mut app, Char(c)).unwrap();
        }
        let preview = app.controls.click(Target::Key(Enter));
        press(&mut app, Enter).unwrap();
        // A key arriving before even one rendered approval cannot send.
        press(&mut app, Char('Y')).unwrap();
        let screen = format!("{}", render(&mut app, width, height));
        for expected in [
            "api.openai.com",
            "30 s",
            "检查 test",
            crate::connector::MODEL,
        ] {
            assert!(screen.contains(expected), "{screen}");
        }
        for hidden in ["NEVER_SEND_LOG", "src/lib.rs", "threshold", "shipping-rs"] {
            assert!(!screen.contains(hidden), "{screen}");
        }
        assert_ne!(app.controls.hit(preview), Some(Target::Key(Char('y'))));
        press(&mut app, F(3)).unwrap();
        assert!(matches!(app.mode, Mode::Browse));
        assert!(!app.access.can_request_network);
        press(&mut app, F(10)).unwrap();
        press(&mut app, Enter).unwrap();
        let screen = format!("{}", render(&mut app, width, height));
        assert!(
            screen.contains(tr("Offline lock", "已锁定离线")) && !screen.contains("api.openai.com")
        );
        press(&mut app, Esc).unwrap();
        app.access = access;
    }
    for text in ["sk-synthetic".to_owned(), "问".repeat(160)] {
        press(&mut app, F(10)).unwrap();
        if let Mode::Smart(panel) = &mut app.mode {
            panel.paste(&text);
        }
        press(&mut app, Enter).unwrap();
        let screen = format!("{}", render(&mut app, 60, 16));
        assert!(
            screen.contains(tr("Possible credential", "疑似包含凭据"))
                || screen.contains(tr("Enlarge", "请放大窗口")),
            "{screen}"
        );
        press(&mut app, Esc).unwrap();
        press(&mut app, Esc).unwrap();
    }
    assert!(app.launch.is_none() && matches!(app.mode, Mode::Browse));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn chat_picker_keeps_consent_separate_from_selection() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, false, &[], Access::studio(Policy::Host).unwrap()).unwrap();
    settle(&mut app);
    let home = root.join(".fon/test-home");
    let day = home.join("sessions/2026/12/19");
    fs::create_dir_all(&day).unwrap();
    let id = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
    let header = serde_json::json!({"type":"session_meta","payload":{
        "id":id, "timestamp":"2026-12-19T00:00:00Z", "source":"cli","cwd":root
    }});
    fs::write(
        day.join(format!("rollout-2026-12-19T00-00-00-{id}.jsonl")),
        header.to_string(),
    )
    .unwrap();
    let chats = crate::codex::discover_in(&home, &root, &app.selected().unwrap().task);
    assert_eq!(chats.len(), 1);
    let open = |app: &mut App| {
        app.mode = Mode::Chats {
            path: root.join("codex.exe"),
            chats: chats.clone(),
            index: 0,
        };
    };
    for (w, h) in [(60, 16), (80, 24), (100, 28)] {
        open(&mut app);
        let screen = format!("{}", render(&mut app, w, h));
        for value in [
            tr("Fork project", "接入原项目"),
            tr("New chat", "新建空白对话"),
            "#eeeeeeee",
        ] {
            assert!(screen.contains(value), "{screen}");
        }
        click(&mut app, Target::Key(Char('n')));
        assert!(matches!(app.mode, Mode::Chats { index: 1, .. }));
        click(&mut app, Target::Row(0));
        let review = app.controls.click(Target::Key(Enter));
        click(&mut app, Target::Key(Enter));
        let screen = format!("{}", render(&mut app, w, h));
        assert!(screen.contains("#eeeeeeee"), "{screen}");
        assert_ne!(app.controls.hit(review), Some(Target::Key(Char('y'))));
        assert!(app.launch.is_none());
        press(&mut app, Esc).unwrap();
        assert!(app.launch.is_none());
    }
    open(&mut app);
    press(&mut app, Enter).unwrap();
    render(&mut app, 80, 24);
    press(&mut app, Char('y')).unwrap();
    assert!(matches!(app.launch.take(),Some(Assistant::OnlineCodex(_,Some(chat))) if chat.id==id));
    open(&mut app);
    press(&mut app, F(3)).unwrap();
    assert!(!app.access.can_request_network);
    assert!(matches!(app.mode, Mode::Browse));
    press(&mut app, Char('y')).unwrap();
    assert!(app.launch.is_none());
    assert_eq!(Save::list(&root).unwrap().len(), 1);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn studio_authorizes_only_the_selected_codex_launch() {
    use KeyCode::*;
    use Target::Key;
    let strict = Policy::Sandbox(Duration::from_secs(17));
    let forced = Access::studio(strict).unwrap();
    assert!(!forced.can_request_network);
    assert_eq!(forced.commands, strict);
    let access = Access::studio(Policy::Host).unwrap();
    assert!(matches!(access.commands, Policy::Sandbox(_)));
    let root = demo::create().unwrap();
    let mut app = App::new(&root, false, &[], access).unwrap();
    settle(&mut app);
    // Inject an inert path for UI tests. No installed CLI or account is required.
    let path = root.join("codex.exe");
    let choose = |app: &mut App| {
        app.mode = Mode::Agents {
            paths: crate::agent::TOOLS
                .iter()
                .map(|_| Some(path.clone()))
                .collect(),
            index: 0,
        };
        press(app, Enter).unwrap();
        if matches!(app.mode, Mode::Chats { .. }) {
            press(app, Enter).unwrap();
        }
    };
    choose(&mut app);
    assert!(matches!(
        app.mode,
        Mode::Start(Assistant::OnlineCodex(_, None))
    ));
    let prompt = format!("{}", render(&mut app, 80, 24));
    assert!(
        prompt.contains(tr("Y Allow once", "Y 仅允许本次")),
        "{prompt}"
    );
    assert!(app.launch.is_none());
    click(&mut app, Key(Esc));
    assert!(app.launch.is_none());
    choose(&mut app);
    render(&mut app, 80, 24);
    click(&mut app, Key(Char('y')));
    let approved = app.launch.take().unwrap();
    assert!(approved.settings(forced).is_err());
    assert!(approved.settings(access).is_err()); // not the installed CLI
    assert_eq!(
        Assistant::Standard(path.clone())
            .settings(access)
            .unwrap()
            .0,
        access.commands
    );
    choose(&mut app);
    assert!(app.launch.is_none());
    press(&mut app, F(3)).unwrap();
    assert!(!app.access.can_request_network);
    assert!(matches!(app.mode, Mode::Browse));
    press(&mut app, Char('y')).unwrap();
    assert!(app.launch.is_none());
    choose(&mut app);
    assert!(matches!(app.mode, Mode::Start(Assistant::Standard(_))));
    app.mode = Mode::Start(Assistant::Standard(PathBuf::from("p".repeat(900))));
    render(&mut app, 60, 16);
    assert!(app.review_clipped);
    press(&mut app, Char('y')).unwrap();
    assert!(app.launch.is_none());
    let history = Save::list(&root).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].reason, crate::save::Reason::Demo);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn input_methods_and_pointer_work_without_caps_lock() {
    use KeyCode::*;
    use Target::{Key, Logs, Row};
    let root = demo::create().unwrap();
    let mut app = App::new(&root, true, &[], Policy::Host).unwrap();
    settle(&mut app);
    for key in [Char('s'), Char('S'), Char('ｓ'), Char('Ｓ'), F(5)] {
        press(&mut app, key).unwrap();
        assert!(matches!(app.mode, Mode::Save(_)));
        press(&mut app, Esc).unwrap();
    }
    let mut release = input::key_event(Char('s'));
    release.kind = KeyEventKind::Release;
    app.key(release).unwrap();
    app.key(KeyEvent::new(F(4), KeyModifiers::ALT)).unwrap();
    assert!(matches!(app.mode, Mode::Browse));
    for (w, h) in [(60, 16), (80, 24), (104, 28)] {
        let screen = format!("{}", render(&mut app, w, h));
        for label in ["F4", "F5", "F6", "F7", "F8", tr("Enter Apply", "回车 写回")] {
            assert!(screen.contains(label), "{screen}");
        }
        click(&mut app, Row(0));
        assert_eq!(app.selected, 0);
        let mut wheel = app.controls.click(Row(0));
        wheel.kind = event::MouseEventKind::ScrollDown;
        let key = app.mouse(wheel).unwrap();
        app.key(key).unwrap();
        assert_eq!(app.selected, 1);
        click(&mut app, Logs(true));
        assert!(app.logs);
        click(&mut app, Logs(false));
        assert!(!app.logs);
        let behind = app.controls.click(Key(F(5)));
        click(&mut app, Key(F(7)));
        render(&mut app, w, h);
        assert!(app.mouse(behind).is_none());
        click(&mut app, Row(4));
        click(&mut app, Key(Enter));
        assert!(matches!(app.mode, Mode::Custom(_)));
        for c in "git".chars() {
            press(&mut app, Char(c)).unwrap();
        }
        render(&mut app, w, h);
        let review = app.controls.click(Key(Enter));
        click(&mut app, Key(Enter));
        render(&mut app, w, h);
        assert_ne!(app.controls.hit(review), Some(Key(Char('y'))));
        click(&mut app, Key(Esc));
        assert!(app.launch.is_none());
        render(&mut app, w, h);
        click(&mut app, Key(Enter));
        assert!(matches!(app.mode, Mode::Confirm));
        render(&mut app, w, h);
        click(&mut app, Key(Esc));
    }
    render(&mut app, 80, 24);
    click(&mut app, Key(F(5)));
    let title = "输入法 slＳ";
    for c in title.chars() {
        press(&mut app, Char(c)).unwrap();
    }
    press(&mut app, F(6)).unwrap();
    assert!(matches!(&app.mode,Mode::Save(s) if s==title));
    render(&mut app, 80, 24);
    click(&mut app, Key(Enter));
    assert_eq!(Save::list(&root).unwrap()[0].name, title);
    render(&mut app, 80, 24);
    click(&mut app, Key(F(6)));
    render(&mut app, 80, 24);
    click(&mut app, Row(0));
    click(&mut app, Key(Enter));
    render(&mut app, 80, 24);
    click(&mut app, Key(Enter));
    settle(&mut app);
    assert_eq!(app.selected().unwrap().name, "C");
    assert_eq!(app.rows.len(), 3);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn navigate_checks_and_protect_reviewed_patch() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, true, demo::SOURCE_CHECK, Policy::Host).unwrap();
    settle(&mut app);
    assert!(matches!(&app.rows[0].status, Status::Done(s) if !s.success));
    assert!(matches!(&app.rows[1].status, Status::Done(s) if s.success));
    assert_eq!(app.selected().unwrap().name, "B");
    let screen = format!("{}", render(&mut app, 100, 29));
    assert!(
        screen.contains(tr("Exactly 50.00 qualifies", "刚好 50 元也能包邮")),
        "{screen}"
    );
    assert!(!screen.contains("pub fn free_shipping"));
    press(&mut app, Char('v')).unwrap();
    assert!(format!("{}", render(&mut app, 100, 29)).contains("cents >= threshold"));
    press(&mut app, Char('v')).unwrap();
    press(&mut app, Up).unwrap();
    assert_eq!(app.selected().unwrap().name, "A");
    assert!(
        format!("{}", render(&mut app, 80, 24)).contains(tr("still costs extra", "仍要付运费"))
    );
    press(&mut app, Tab).unwrap();
    assert!(app.logs);
    assert!(format!("{}", render(&mut app, 80, 24)).contains(tr("Strictly greater", "未包含等于")));
    press(&mut app, Down).unwrap();
    press(&mut app, Enter).unwrap();
    assert!(matches!(app.mode, Mode::Confirm));
    press(&mut app, Esc).unwrap();
    let current = || fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(current().contains("6000"));
    press(&mut app, Enter).unwrap();
    let path = app.selected().unwrap().task.work().join("src/lib.rs");
    fs::write(path, "// another edit\n").unwrap();
    assert!(press(&mut app, Char('y')).is_err());
    assert!(current().contains("6000"));
    press(&mut app, Char('r')).unwrap();
    settle(&mut app);
    assert!(matches!(&app.rows[1].status, Status::Ready));
    assert!(format!("{}", render(&mut app, 100, 29)).contains("another edit"));
    press(&mut app, Enter).unwrap();
    press(&mut app, Char('Y')).unwrap();
    assert_eq!(current().trim(), "// another edit");
    assert!(press(&mut app, Char('q')).unwrap());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn language_picker_preserves_drafts_and_blocks_assistant_approval() {
    use KeyCode::*;
    let dir = std::env::temp_dir().join(format!("mOne-language-{}", std::process::id()));
    let mut app = App::new(&dir, false, &[], Policy::Host).unwrap();
    app.mode = Mode::Save("草稿 Qy".into());
    for (w, h) in [(60, 16), (104, 28)] {
        let editor = format!("{}", render(&mut app, w, h));
        assert!(
            editor.contains(crate::settings::current_language().name),
            "{editor}"
        );
        click(&mut app, Target::Key(F(2)));
        assert!(app.language.open());
        press(&mut app, Down).unwrap();
        press(&mut app, Char('q')).unwrap();
        render(&mut app, w, h);
        click(&mut app, Target::Key(Esc));
        assert!(!app.language.open());
        assert!(matches!(&app.mode, Mode::Save(text) if text == "草稿 Qy"));
    }
    app.mode = Mode::Start(Assistant::Standard(dir.join("inert")));
    render(&mut app, 104, 28);
    press(&mut app, F(2)).unwrap();
    render(&mut app, 104, 28);
    press(&mut app, Char('y')).unwrap();
    assert!(app.language.open() && app.launch.is_none());
    render(&mut app, 20, 8);
    press(&mut app, Enter).unwrap();
    assert!(app.language.open());
    assert!(!press(&mut app, Esc).unwrap());
    assert!(!app.language.open() && app.launch.is_none());
    assert!(matches!(app.mode, Mode::Start(_)));
}

#[test]
fn empty_and_small_frames_block_invisible_actions() {
    use KeyCode::*;
    let dir = std::env::temp_dir().join(format!("mOne-empty-ui-{}", std::process::id()));
    let mut app = App::new(&dir, false, &[], Policy::Host).unwrap();
    for size in [(1, 1), (59, 15), (60, 16), (80, 24), (132, 38)] {
        let terminal = render(&mut app, size.0, size.1);
        if size.0 >= 60 {
            assert!(format!("{terminal}").contains("F2"));
        }
    }
    press(&mut app, Char('n')).unwrap();
    assert!(matches!(app.mode, Mode::Name { .. }));
    press(&mut app, Esc).unwrap();
    press(&mut app, F(3)).unwrap();
    press(&mut app, F(3)).unwrap();
    assert!(matches!(app.access.commands, Policy::Sandbox(_)));
    assert!(format!("{}", render(&mut app, 80, 20)).contains(tr("Sandbox", "安全沙箱")));
    press(&mut app, Char('n')).unwrap();
    render(&mut app, 20, 10);
    press(&mut app, Enter).unwrap();
    assert!(matches!(app.mode, Mode::Browse));
    assert!(press(&mut app, Char('q')).unwrap());
}

#[test]
fn fork_shortcut_and_invalid_check_do_not_destroy_the_diff() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, false, &["mOne-no-such-check-123456"], Policy::Host).unwrap();
    settle(&mut app);
    assert!(matches!(app.rows[0].status, Status::Error(_)));
    assert!(!app.rows[0].patch.is_empty());
    press(&mut app, Char('F')).unwrap();
    press(&mut app, Char('C')).unwrap();
    press(&mut app, Enter).unwrap();
    settle(&mut app);
    assert_eq!(app.selected().unwrap().name, "C");
    assert_eq!(app.rows[0].patch, app.rows[2].patch);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn save_load_and_agent_keys_preserve_the_active_workspace() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, true, &[], Policy::Host).unwrap();
    settle(&mut app);
    let original = app.selected().unwrap().patch.clone();
    press(&mut app, Char('S')).unwrap();
    for c in "第一关".chars() {
        press(&mut app, Char(c)).unwrap();
    }
    press(&mut app, Enter).unwrap();
    let path = app.selected().unwrap().task.work().join("src/lib.rs");
    fs::write(&path, "// later edit").unwrap();
    press(&mut app, Char('l')).unwrap();
    assert!(matches!(app.mode, Mode::History { .. }));
    assert!(format!("{}", render(&mut app, 60, 16)).contains("第一关"));
    press(&mut app, Enter).unwrap();
    assert!(matches!(app.mode, Mode::Restore { .. }));
    press(&mut app, Enter).unwrap();
    settle(&mut app);
    assert_eq!(app.selected().unwrap().name, "C");
    assert_eq!(app.selected().unwrap().patch, original);
    assert_eq!(fs::read_to_string(&path).unwrap(), "// later edit");
    press(&mut app, Char('a')).unwrap();
    assert!(format!("{}", render(&mut app, 80, 22)).contains("Codex"));
    press(&mut app, End).unwrap();
    press(&mut app, Enter).unwrap();
    for c in "git".chars() {
        press(&mut app, Char(c)).unwrap();
    }
    press(&mut app, Enter).unwrap();
    assert!(matches!(app.mode, Mode::Start(_)));
    press(&mut app, Esc).unwrap();
    assert!(app.launch.is_none());
    assert_eq!(Save::list(&root).unwrap().len(), 2);
    press(&mut app, Char('t')).unwrap();
    assert!(matches!(app.mode, Mode::Test));
    press(&mut app, Esc).unwrap();
    assert!(app.command.is_empty());
    press(&mut app, Char('t')).unwrap();
    press(&mut app, Char('y')).unwrap();
    assert_eq!(app.command, ["cargo", "test"]);
    assert!(app.busy());
    fs::remove_dir_all(&root).unwrap();
}
