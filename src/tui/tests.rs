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

#[test]
fn navigate_checks_and_protect_reviewed_patch() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, true, demo::SOURCE_CHECK, Policy::Host).unwrap();
    settle(&mut app);
    assert!(matches!(&app.rows[0].status, Status::Done(s) if !s.success));
    assert!(matches!(&app.rows[1].status, Status::Done(s) if s.success));
    assert_eq!(app.selected().unwrap().name, "B");
    assert!(format!("{}", render(&mut app, 100, 29)).contains("cents >= threshold"));
    press(&mut app, Up).unwrap();
    assert_eq!(app.selected().unwrap().name, "A");
    press(&mut app, Tab).unwrap();
    assert!(app.logs);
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
    press(&mut app, Enter).unwrap();
    press(&mut app, Char('Y')).unwrap();
    assert_eq!(current().trim(), "// another edit");
    assert!(press(&mut app, Char('q')).unwrap());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn empty_and_small_frames_block_invisible_actions() {
    use KeyCode::*;
    let dir = std::env::temp_dir().join(format!("fon-empty-ui-{}", std::process::id()));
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
    assert!(matches!(app.policy, Policy::Sandbox(_)));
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
    let mut app = App::new(&root, false, &["fon-no-such-check-123456"], Policy::Host).unwrap();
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
    assert_eq!(Save::list(&root).unwrap().len(), 1);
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
