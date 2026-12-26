use super::super::{Policy, demo};
use super::*;
use crate::git;
use crossterm::event::KeyCode::*;
use ratatui::{Terminal, backend::TestBackend};
use std::fs;

fn render(desk: &mut Desk, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| desk.draw(f)).unwrap();
    format!("{}", term.backend())
}

fn studio() -> Access {
    Access::studio(Policy::Host).unwrap()
}

#[test]
fn protocol_picker_routes_editor_controls_and_reviews_the_exact_endpoint() {
    use crate::codex::provider::Wire;
    let root = crate::demo::create_temp_project("protocol-picker").unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.models = models::Picker::load(Some(root.join(".fon/test-settings")));
    d.choices = vec![Agent::ChatGpt(root.join("mock-cli")), Agent::Inspect];
    d.agent = d.choices[0].clone();
    d.receive_task("keep this draft", &mut history).unwrap();
    d.key(F(8), &mut history).unwrap();
    d.key(Char('n'), &mut history).unwrap();
    d.insert("http://127.0.0.1:9400/v1/chat/completions/");
    d.key(BackTab, &mut history).unwrap();
    d.insert("test-model");
    for (w, h) in [(60, 16), (72, 18), (96, 24)] {
        let screen = render(&mut d, w, h);
        for label in [
            "Responses",
            "Chat Completions",
            "Messages",
            "F6",
            "Base URL",
            "API Key",
            "F7",
            "F9",
        ] {
            assert!(screen.contains(label), "{label} missing from {screen}");
        }
        for t in [
            Target::Key(F(6)),
            Target::Key(F(7)),
            Target::Row(3),
            Target::Row(4),
            Target::Row(5),
        ] {
            assert_eq!(d.controls.hit(d.controls.click(t)), Some(t));
        }
    }
    d.key(F(9), &mut history).unwrap();
    assert_eq!(d.agent.profile().unwrap().wire, Wire::Chat);
    assert_eq!(d.page, Page::Consent);
    let screen = render(&mut d, 132, 38);
    assert!(screen.contains("http://127.0.0.1:9400/v1/chat/completions"));
    assert!(screen.contains("Chat Completions") && !screen.contains("/responses"));
    assert!(screen.contains(tr("mOne converts requests locally", "mOne 在本机转换协议")));
    d.last_reply = "sensitive previous reply".into();
    d.include_reply = true;
    d.key(F(8), &mut history).unwrap();
    d.key(Char('e'), &mut history).unwrap();
    d.key(F(6), &mut history).unwrap();
    d.key(F(9), &mut history).unwrap();
    assert_eq!(d.agent.profile().unwrap().wire, Wire::Messages);
    assert!(d.last_reply.is_empty() && !d.include_reply && !d.confirmed_visible);
    let screen = render(&mut d, 132, 38);
    assert!(screen.contains("http://127.0.0.1:9400/v1/messages"));
    assert!(screen.contains("Anthropic Messages"));
    assert!(!screen.contains("/chat/completions") && screen.contains("keep this draft"));
    d.key(F(8), &mut history).unwrap();
    d.key(Char('d'), &mut history).unwrap();
    d.insert("second");
    d.key(Tab, &mut history).unwrap();
    d.insert("/messages");
    render(&mut d, 60, 16);
    let hit = d.controls.hit(d.controls.click(Target::Row(4))).unwrap();
    assert!(d.models.mouse(hit).is_none());
    d.key(End, &mut history).unwrap();
    d.key(F(9), &mut history).unwrap();
    let profile = d.agent.profile().unwrap();
    assert_eq!(profile.wire, Wire::Chat);
    assert_eq!(profile.model, "second");
    assert_eq!(profile.base, "http://127.0.0.1:9400/v1");
    assert!(d.job.is_none() && d.save.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn switching_providers_on_consent_rechecks_the_task_and_clears_history() {
    let root = crate::demo::create_temp_project("model-consent").unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.models = models::Picker::load(Some(root.join(".fon/test-settings")));
    d.choices = vec![Agent::ChatGpt(root.join("mock-cli")), Agent::Inspect];
    d.agent = d.choices[0].clone();
    d.last_reply = "previous-chat".into();
    d.include_reply = true;
    d.receive_task("keep this draft", &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    let _ = render(&mut d, 124, 34);
    let open = d.controls.click(Target::Key(F(8)));
    assert_eq!(d.controls.hit(open), Some(Target::Key(F(8))));
    d.key(F(8), &mut history).unwrap();
    d.key(Char('n'), &mut history).unwrap();
    d.insert("https://example.org/v1");
    d.key(Tab, &mut history).unwrap();
    d.insert("fake-key-001");
    d.key(Tab, &mut history).unwrap();
    d.insert("vendor/model-a");
    #[cfg(windows)]
    d.key(F(4), &mut history).unwrap();
    for (w, h) in [(60, 16), (140, 41)] {
        let screen = render(&mut d, w, h);
        assert!(
            screen.contains("Base URL")
                && screen.contains("API Key")
                && !screen.contains("fake-key")
        );
        assert!(!d.confirmed_visible);
    }
    d.key(F(9), &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    assert!(matches!(d.agent, Agent::Custom(..)));
    assert!(!d.include_reply && d.last_reply.is_empty());
    assert_eq!(d.prompt, "keep this draft");
    d.key(Char('y'), &mut history).unwrap();
    assert!(d.job.is_none() && d.save.is_none());
    let review = render(&mut d, 124, 34);
    for s in [
        "vendor/model-a",
        "https://example.org/v1/responses",
        "keep this draft",
    ] {
        assert!(review.contains(s), "{review}");
    }
    assert!(!review.contains("previous-chat") && !review.contains("fake-key"));
    d.key(F(8), &mut history).unwrap();
    d.key(Char('d'), &mut history).unwrap();
    d.insert("vendor/model-b");
    d.key(F(9), &mut history).unwrap();
    assert_eq!(d.agent.profile().unwrap().model, "vendor/model-b");
    d.key(F(8), &mut history).unwrap();
    d.key(Up, &mut history).unwrap();
    d.key(Enter, &mut history).unwrap();
    assert_eq!(d.agent.profile().unwrap().model, "vendor/model-a");
    d.key(F(8), &mut history).unwrap();
    d.key(Home, &mut history).unwrap();
    d.key(Enter, &mut history).unwrap();
    assert!(matches!(d.agent, Agent::ChatGpt(_)));
    d.key(F(8), &mut history).unwrap();
    d.key(Char('n'), &mut history).unwrap();
    d.key(F(3), &mut history).unwrap();
    assert!(!d.models.open() && !d.access.can_request_network);
    d.key(F(8), &mut history).unwrap();
    assert!(!d.models.open() && d.agent == Agent::Inspect && d.job.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn consent_sections_and_actions_stay_in_sync_after_resize() {
    let root = crate::demo::create_temp_project("consent-layout").unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.agent = Agent::ChatGpt(PathBuf::from("test-cli.exe"));
    d.receive_task("新需求，保留原来的按键", &mut history)
        .unwrap();
    let screen = render(&mut d, 128, 36);
    assert!(screen.contains(tr("Access and cost", "访问权限与用量")));
    assert!(screen.contains(tr("Request to send", "本轮发送内容")));
    assert!(d.confirmed_visible);
    let small = render(&mut d, 60, 16);
    assert!(!d.confirmed_visible && small.contains("PgDn"));
    assert!(!small.contains(tr("Y Allow once", "Y 仅允许本次")));
    d.key(Char('y'), &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    d.key(End, &mut history).unwrap();
    let end = render(&mut d, 60, 16);
    assert!(end.contains("新需求") && end.contains(tr("Y Allow once", "Y 仅允许本次")));
    assert!(d.job.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn home_task_goes_to_consent_with_the_project_and_never_starts_by_itself() {
    let root = crate::demo::create_temp_project("routed").unwrap();
    let mut history = Projects::default();
    let task = "帮我在mOne加个按钮";
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.agent = Agent::ChatGpt(PathBuf::from("example.exe"));
    d.receive_task(task, &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    assert_eq!(d.cursor, task.len());
    assert!(!d.confirmed_visible);
    let screen = render(&mut d, 160, 32);
    assert!(
        screen.contains(task) && screen.contains(&*root.file_name().unwrap().to_string_lossy())
    );
    d.key(Esc, &mut history).unwrap();
    assert_eq!(d.page, Page::Write);
    assert_eq!(d.prompt, task);
    d.key(F(3), &mut history).unwrap();
    let mut offline = Desk::new(&root, d.access, &history, false).unwrap();
    offline.receive_task(task, &mut history).unwrap();
    assert_eq!(offline.page, Page::Write);
    assert!(offline.job.is_none() && d.job.is_none());
    assert!(Save::list(&root).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn home_task_respects_secret_checks_and_preserves_unreviewed_edits() {
    let dir = crate::demo::create_temp_project("routed-pending").unwrap();
    let root = dir.join("mOne");
    fs::create_dir(&root).unwrap();
    let mut history = Projects::read(Some(dir.join("state")));
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.agent = Agent::ChatGpt(PathBuf::from("example.exe"));
    d.receive_task("secret sk-example-not-a-real-token", &mut history)
        .unwrap();
    assert_eq!(d.page, Page::Write);
    assert!(!d.notice.is_empty() && d.job.is_none());
    history.remember(&root, &d.name).unwrap();
    fs::write(d.current().unwrap().work().join("edit.txt"), "kept").unwrap();
    let mut next = Desk::new(&root, studio(), &history, false).unwrap();
    next.agent = d.agent;
    next.receive_task("保留之前工作，加个按钮", &mut history)
        .unwrap();
    assert_eq!(next.page, Page::Results);
    assert!(!next.patch.is_empty());
    next.key(Char('C'), &mut history).unwrap();
    assert_eq!(next.page, Page::Write);
    assert_eq!(next.prompt, "保留之前工作，加个按钮");
    assert!(Save::list(&root).unwrap().is_empty());
    assert!(!root.join("edit.txt").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn chatgpt_has_its_own_consent_and_does_not_mix_context() {
    let root = crate::demo::create_temp_project("login-choice").unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.choices = vec![
        Agent::ChatGpt(PathBuf::from("example.exe")),
        Agent::Isolated(root.join("linux/codex")),
        Agent::Inspect,
    ];
    d.agent = d.choices[0].clone();
    d.insert("修复首页\n保留原来的布局");
    let draft = d.prompt.clone();
    d.key(Enter, &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    d.key(Char('y'), &mut history).unwrap();
    assert!(d.job.is_none());
    let consent = render(&mut d, 100, 26);
    assert!(consent.contains("ChatGPT") && consent.contains("example.exe"));
    assert!(!consent.contains("FON_OPENAI_API_KEY"));
    d.key(Esc, &mut history).unwrap();
    assert_eq!(d.prompt, draft);
    d.last_reply = "prior text".into();
    d.include_reply = true;
    assert!(d.request_text().contains("prior text"));
    d.key(F(7), &mut history).unwrap();
    d.key(Down, &mut history).unwrap();
    d.key(Enter, &mut history).unwrap();
    assert!(matches!(d.agent, Agent::Isolated(_)));
    assert_eq!(d.prompt, draft);
    assert!(!d.request_text().contains("prior text"));
    d.key(F(3), &mut history).unwrap();
    assert!(d.choices == vec![Agent::Inspect]);
    assert!(Save::list(&root).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn chatgpt_rejects_a_secret_and_rechecks_the_executable_before_saving() {
    let root = crate::demo::create_temp_project("login-guard").unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.agent = Agent::ChatGpt(root.join("unverified"));
    d.insert("sk-example-not-a-real-token");
    d.key(Enter, &mut history).unwrap();
    assert_eq!(d.page, Page::Write);
    d.prompt.clear();
    d.cursor = 0;
    d.insert("check");
    d.key(Enter, &mut history).unwrap();
    render(&mut d, 100, 30);
    assert!(d.key(Char('y'), &mut history).is_err());
    assert!(d.job.is_none() && d.prompt == "check");
    assert!(Save::list(&root).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn folder_starts_without_a_commit_and_can_continue_after_writeback() {
    let dir = crate::demo::create_temp_project("next-task").unwrap();
    let root = dir.join("新起点");
    fs::create_dir(&root).unwrap();
    let mut history = Projects::read(Some(dir.join("state")));
    let d = Desk::new(&root, studio(), &history, false).unwrap();
    assert!(d.local);
    history.remember(&root, &d.name).unwrap();
    let first = d.current().unwrap();
    fs::write(first.work().join("hello.txt"), "hello\n").unwrap();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    assert_eq!(d.page, Page::Results);
    assert_eq!(d.name, "A");
    d.key(Enter, &mut history).unwrap();
    render(&mut d, 100, 25);
    d.key(Char('y'), &mut history).unwrap();
    assert_eq!(d.page, Page::Applied);
    d.key(Char('c'), &mut history).unwrap();
    assert_eq!(d.page, Page::Write);
    assert_ne!(d.name, "A");
    assert!(d.patch.is_empty());
    assert_eq!(
        fs::read_to_string(d.current().unwrap().work().join("hello.txt"))
            .unwrap()
            .trim(),
        "hello"
    );
    assert_eq!(history.items[0].selected, d.name);
    assert!(!root.join(".git").exists());
    assert!(first.work().exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn guided_diagnosis_is_scoped_to_this_turn_and_never_inherits_a_prompt() {
    let root = demo::project().unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    d.agent = Agent::Isolated(root.join("codex"));
    d.insert("sk-example-fixture-only");
    d.key(Enter, &mut history).unwrap();
    assert!(d.page == Page::Write && !d.notice.is_empty() && d.job.is_none());
    d.prompt.clear();
    d.cursor = 0;
    d.insert("PRIVATE_TASK");
    render(&mut d, 60, 16);
    let button = d.controls.click(Target::Key(F(10)));
    assert_eq!(d.controls.hit(button), Some(Target::Key(F(10))));
    d.key(F(10), &mut history).unwrap();
    d.insert("question");
    d.key(Enter, &mut history).unwrap();
    d.key(Char('y'), &mut history).unwrap();
    let text = render(&mut d, 100, 30);
    assert!(text.contains("question") && !text.contains("PRIVATE_TASK"));
    d.key(Esc, &mut history).unwrap();
    d.key(Esc, &mut history).unwrap();
    assert_eq!(d.prompt, "PRIVATE_TASK");
    assert!(d.job.is_none());
    d.change_page(Page::Results);
    d.outcome = Some(job::Outcome {
        summary: "PRIVATE_SUMMARY".into(),
        check: "PRIVATE_CMD".into(),
        finding: smart::Finding::MissingDependency,
        log: "PRIVATE_LOG".into(),
    });
    let result = render(&mut d, 96, 25);
    assert!(result.contains(tr("No file changes this turn", "本轮没有文件改动")));
    d.key(F(10), &mut history).unwrap();
    let preview = render(&mut d, 90, 25);
    assert!(preview.contains(smart::Finding::MissingDependency.label()));
    d.key(Enter, &mut history).unwrap();
    let preview = render(&mut d, 90, 25);
    assert!(!preview.contains("PRIVATE_"));
    d.key(F(3), &mut history).unwrap();
    assert!(d.coach.is_none() && !d.access.can_request_network);
    d.key(F(10), &mut history).unwrap();
    d.key(Enter, &mut history).unwrap();
    assert!(!render(&mut d, 90, 25).contains("api.openai.com"));
    assert!(Save::list(&root).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_plain_folder_only_reports_whitespace_and_refuses_a_stale_task() {
    let root = crate::demo::create_temp_project("plain-offline").unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(
        &root,
        Access::studio(Policy::Sandbox(Duration::from_secs(5))).unwrap(),
        &history,
        false,
    )
    .unwrap();
    d.key(Enter, &mut history).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while d.job.is_some() {
        assert!(std::time::Instant::now() < deadline);
        d.poll();
        std::thread::sleep(Duration::from_millis(25));
    }
    let result = d.outcome.as_ref().expect("completed offline check");
    assert_eq!(result.finding, smart::Finding::Whitespace);
    let text = render(&mut d, 100, 27);
    assert!(text.contains(smart::Finding::Whitespace.label()));
    assert!(!text.contains(smart::Finding::Passed.label()));
    d.key(Char('c'), &mut history).unwrap();
    fs::write(root.join("changed"), "user\n").unwrap();
    assert!(d.key(Enter, &mut history).is_err());
    assert!(d.job.is_none());
    assert_eq!(Save::list(&root).unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn responsive_task_view_resizes_and_keeps_the_draft() {
    let root = demo::project().unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    let agent = Agent::ChatGpt(root.join("codex"));
    d.agent = agent.clone();
    d.choices.insert(0, agent);
    d.insert("中文 qdf Y\tQ");
    d.key(Left, &mut history).unwrap();
    d.insert("🚀");
    assert_eq!(d.prompt, "中文 qdf Y🚀Q");
    for (w, h) in [(60, 16), (97, 28), (208, 51), (60, 16)] {
        let screen = render(&mut d, w, h);
        assert!(
            screen.contains("F7") && screen.contains("中文 qdf Y"),
            "{screen}"
        );
        assert_eq!(screen.contains(tr("STATUS", "项目状态")), w >= 144);
        assert_eq!(screen.contains(tr("PROJECT", "当前项目")), w >= 96);
        let hit = d.controls.click(Target::Key(Enter));
        assert_eq!(hit.row, h - 2);
        assert!(d.controls.hit(hit) == Some(Target::Key(Enter)));
    }
    d.key(F(2), &mut history).unwrap();
    d.insert("x");
    d.key(Esc, &mut history).unwrap();
    assert_eq!(d.prompt, "中文 qdf Y🚀Q");
    d.key(Enter, &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    d.key(Esc, &mut history).unwrap();
    assert!(d.job.is_none());
    d.insert(&"x".repeat(1200));
    d.key(Enter, &mut history).unwrap();
    render(&mut d, 60, 16);
    assert!(!d.confirmed_visible);
    d.key(Char('y'), &mut history).unwrap();
    assert_eq!(d.page, Page::Consent);
    d.key(F(3), &mut history).unwrap();
    assert_eq!(d.page, Page::Write);
    assert!(!d.access.can_request_network && d.agent == Agent::Inspect);
    assert!(Save::list(&root).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selection_ignores_old_bases_and_apply_requires_the_reviewed_bytes() {
    let root = demo::project().unwrap();
    let mut history = Projects::read(Some(root.join(".git/test-history")));
    let a = Task::create(&root, "A", None).unwrap();
    fs::write(a.work().join("mine"), "kept").unwrap();
    git::output(git::command(&root).args([
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "--no-gpg-sign",
        "--allow-empty",
        "-qm",
        "new base",
    ]))
    .unwrap();
    history.remember(&root, "A").unwrap();
    let b = Task::create(&root, "B", None).unwrap();
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    assert_eq!(d.name, "B");
    fs::write(b.work().join("edit"), "v1\n").unwrap();
    d.refresh().unwrap();
    d.change_page(Page::Results);
    d.key(Enter, &mut history).unwrap();
    d.key(Char('y'), &mut history).unwrap();
    assert!(!root.join("edit").exists());
    render(&mut d, 120, 30);
    fs::write(b.work().join("edit"), "v2\n").unwrap();
    assert!(d.key(Char('y'), &mut history).is_err());
    assert!(!root.join("edit").exists());
    d.refresh().unwrap();
    d.key(Enter, &mut history).unwrap();
    render(&mut d, 120, 30);
    d.key(Char('y'), &mut history).unwrap();
    assert_eq!(fs::read_to_string(root.join("edit")).unwrap().trim(), "v2");
    assert_eq!(fs::read_to_string(a.work().join("mine")).unwrap(), "kept");
    assert_eq!(d.page, Page::Applied);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn discard_restores_preexisting_changes_in_a_new_copy() {
    let root = demo::project().unwrap();
    let mut history = Projects::read(Some(root.join(".git/test-history")));
    let mut d = Desk::new(&root, studio(), &history, false).unwrap();
    let first = d.current().unwrap();
    fs::write(first.work().join("mine"), "before\n").unwrap();
    d.save = Some(Save::before_agent(&root, &d.name, "codex").unwrap());
    fs::write(first.work().join("mine"), "after\n").unwrap();
    d.refresh().unwrap();
    d.change_page(Page::Results);
    d.key(Char('d'), &mut history).unwrap();
    render(&mut d, 60, 16);
    d.key(Char('y'), &mut history).unwrap();
    assert_eq!(d.name, "B");
    assert_eq!(
        fs::read_to_string(d.current().unwrap().work().join("mine"))
            .unwrap()
            .trim(),
        "before"
    );
    assert_eq!(
        fs::read_to_string(first.work().join("mine"))
            .unwrap()
            .trim(),
        "after"
    );
    assert!(!root.join("mine").exists());
    assert_eq!(history.items[0].selected, "B");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_save_never_starts_the_agent() {
    let root = demo::project().unwrap();
    let mut history = Projects::default();
    let mut d = Desk::new(&root, studio(), &history, true).unwrap();
    fs::write(root.join(".fon/saves"), "occupied").unwrap();
    assert!(d.key(Enter, &mut history).is_err());
    assert!(d.job.is_none() && d.current().unwrap().patch(None).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires AppContainer or Linux bubblewrap"]
fn sandbox_guided_demo_refine_and_restore_only_one_turn() {
    let root = demo::project().unwrap();
    let mut history = Projects::default();
    let mut desk = Desk::new(&root, studio(), &history, true).unwrap();
    for turn in 1..=2 {
        if turn > 1 {
            desk.key(Char('c'), &mut history).unwrap();
        }
        desk.key(Enter, &mut history).unwrap();
        assert_eq!(desk.page, Page::Running);
        let deadline = std::time::Instant::now() + Duration::from_secs(45);
        while desk.job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            desk.poll();
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(desk.page, Page::Results);
        let result = desk.outcome.as_ref().expect("demo outcome");
        assert_eq!(result.finding, smart::Finding::Passed, "{}", result.log);
        assert_eq!(Save::list(&root).unwrap().len(), turn);
        assert_eq!(desk.can_refine(), turn == 1);
        assert!(git::clean_head(&root).is_ok());
    }
    desk.key(Char('d'), &mut history).unwrap();
    render(&mut desk, 120, 30);
    desk.key(Char('y'), &mut history).unwrap();
    let text = fs::read_to_string(desk.current().unwrap().work().join("src/lib.rs")).unwrap();
    assert!(text.contains("cents >= threshold") && !text.contains("empty_order"));
    fs::remove_dir_all(root).unwrap();
}
