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
    let mut app = App::new(&root, true, demo::SOURCE_CHECK).unwrap();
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
    let mut app = App::new(&dir, false, &[]).unwrap();
    for size in [(1, 1), (59, 15), (60, 16), (80, 24), (132, 38)] {
        render(&mut app, size.0, size.1);
    }
    press(&mut app, Char('n')).unwrap();
    assert!(matches!(app.mode, Mode::Name { .. }));
    render(&mut app, 20, 10);
    press(&mut app, Enter).unwrap();
    assert!(matches!(app.mode, Mode::Browse));
    assert!(press(&mut app, Char('q')).unwrap());
}

#[test]
fn fork_shortcut_and_invalid_check_do_not_destroy_the_diff() {
    use KeyCode::*;
    let root = demo::create().unwrap();
    let mut app = App::new(&root, false, &["fon-no-such-check-123456"]).unwrap();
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
