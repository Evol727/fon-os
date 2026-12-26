use super::*;
use ratatui::{Terminal, backend::TestBackend};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

fn draw(p: &Picker, width: u16, height: u16) -> (String, Controls) {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut controls = Controls::default();
    term.draw(|f| p.draw(f, &mut controls)).unwrap();
    let screen = format!("{}", term.backend());
    assert!(!screen.contains("test-secret"));
    (screen, controls)
}

fn create(base: &str) -> Picker {
    let mut p = Picker::default();
    p.show();
    p.handle(Char('n'));
    p.paste(base);
    p.handle(Tab);
    p.paste("test-secret");
    p
}

#[test]
fn model_search_is_local_and_keyboard_and_mouse_fill_without_saving() {
    let mut p = create("https://example.org/v1/chat/completions");
    let choices = || {
        Discovery::Choose(Candidates::new(
            vec![
                "team/A".into(),
                "vendor/Fast".into(),
                "team/b".into(),
                "z".repeat(160),
            ],
            "team/b",
        ))
    };
    for (w, h) in [(60, 16), (72, 18), (96, 24)] {
        let (screen, controls) = draw(&p, w, h);
        for label in ["F7", "F9", "/models", "Esc", "Tab", "API Key", "Base URL"] {
            assert!(screen.contains(label), "{label} missing in {screen}");
        }
        let hit = controls.click(Target::Key(F(7)));
        assert_eq!(controls.hit(hit), Some(Target::Key(F(7))));
        p.edit.as_mut().unwrap().discovery = choices();
        p.handle(End);
        let (screen, _) = draw(&p, w, h);
        assert!(screen.contains("4 / 4") && screen.contains("zzzz"));
        p.paste("unknown");
        p.handle(Enter);
        assert!(draw(&p, w, h).0.contains("0 / 4"));
        p.handle(F(5));
        p.paste("TEAM/");
        p.handle(Char('B'));
        p.handle(Backspace);
        let (screen, controls) = draw(&p, w, h);
        assert!(screen.contains("2 / 4") && !screen.contains("vendor/Fast"));
        let hit = controls.click(Target::Row(1));
        p.mouse(controls.hit(hit).unwrap());
        assert_eq!(p.edit.as_ref().unwrap().values[MODEL], "team/b");
        p.edit.as_mut().unwrap().discovery = choices();
        p.handle(Up);
        p.handle(Enter);
        assert_eq!(p.edit.as_ref().unwrap().values[MODEL], "vendor/Fast");
        p.edit.as_mut().unwrap().discovery = choices();
        p.handle(Esc);
        assert_eq!(p.edit.as_ref().unwrap().values[MODEL], "vendor/Fast");
        p.handle(BackTab);
        p.handle(Backspace);
        assert!(p.edit.as_ref().unwrap().values[MODEL].is_empty());
        p.handle(Char('t'));
        assert!(!p.waiting() && p.active().is_none());
    }
}

fn accept(p: &mut Picker, listener: &TcpListener, path: &str, wire: Wire) -> TcpStream {
    let start = Instant::now();
    let mut socket = loop {
        if let Ok((socket, _)) = listener.accept() {
            break socket;
        }
        p.poll();
        assert!(
            p.waiting() && start.elapsed() < Duration::from_secs(5),
            "{}",
            p.error
        );
        thread::sleep(Duration::from_millis(10));
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(&mut socket);
    let mut header = String::new();
    while reader.read_line(&mut header).unwrap() > 2 {}
    let header = header.to_ascii_lowercase();
    assert!(
        header.starts_with(&format!("get /api/v1/models{path} http/1.1\r\n").to_ascii_lowercase())
    );
    assert!(!header.contains("content-length:") && !header.contains("transfer-encoding:"));
    assert_eq!(
        header.contains("x-api-key: test-secret"),
        wire == Wire::Messages
    );
    assert_eq!(
        header.contains("anthropic-version: 2023-06-01"),
        wire == Wire::Messages
    );
    assert_eq!(
        header.contains("authorization: bearer test-secret"),
        wire != Wire::Messages
    );
    socket
}

fn reply(mut socket: TcpStream, status: u16, body: &str) {
    write!(socket, "HTTP/1.1 {status} Reply\r\nLocation: /forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
}

fn finish(p: &mut Picker) {
    let start = Instant::now();
    while p.waiting() {
        p.poll();
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "system curl and local loopback only"]
fn discover_models_on_all_protocols_without_sending_a_task() {
    let dir = crate::demo::create_temp_project("discover-models").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}/api/v1", listener.local_addr().unwrap());
    for wire in Wire::ALL {
        let mut p = create(&format!("{base}{}/", wire.path()));
        p.dir = Some(dir.clone());
        #[cfg(windows)]
        p.handle(F(4));
        assert!(!p.handle(F(9)) && !p.waiting());
        assert!(listener.accept().is_err());
        p.handle(Enter);
        assert!(p.waiting() && !p.settings().open());
        let (screen, _) = draw(&p, 60, 16);
        assert!(screen.contains("GET http://") && screen.contains("/models"));
        p.paste("ignored");
        p.handle(F(6));
        let first = accept(&mut p, &listener, "", wire);
        reply(
            first,
            200,
            r#"{"data":[{"id":"team/coder:1"},{"id":"team/coder:1"}]}"#,
        );
        finish(&mut p);
        assert!(p.active().is_none() && p.error.is_empty());
        assert_eq!(p.edit.as_ref().unwrap().values[MODEL], "team/coder:1");
        assert!(p.handle(F(9)));
        let old = p.active().unwrap();
        assert_eq!(old.base, base);
        assert_eq!(old.wire, wire);
        assert_eq!(old.model, "team/coder:1");
        assert!(
            !fs::read_to_string(dir.join("model-profiles.json"))
                .unwrap()
                .contains("test-secret")
        );
        p.show();
        p.handle(Char('d'));
        p.handle(F(7));
        let first = accept(&mut p, &listener, "", wire);
        reply(
            first,
            200,
            r#"{"data":[{"id":"a/b+c"}],"has_more":true,"last_id":"a/b+c"}"#,
        );
        let cursor = if wire == Wire::Messages {
            "?after_id=a%2Fb%2Bc"
        } else {
            "?after=a%2Fb%2Bc"
        };
        let second = accept(&mut p, &listener, cursor, wire);
        reply(
            second,
            200,
            r#"{"data":[{"id":"vendor/Fast"}],"has_more":false}"#,
        );
        finish(&mut p);
        assert!(draw(&p, 60, 16).0.contains("2 / 2"));
        p.paste("FaSt");
        p.handle(Enter);
        assert_eq!(p.active().unwrap().model, "team/coder:1");
        assert!(p.handle(F(9)));
        assert_eq!(p.active().unwrap().model, "vendor/Fast");
        assert!(listener.accept().is_err());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "system curl and local loopback only"]
fn lookup_can_be_cancelled_and_does_not_retry_or_replace_a_manual_model() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut p = create(&format!("http://{}/api/v1", listener.local_addr().unwrap()));
    p.handle(Tab);
    p.paste("manual");
    for code in [401, 302, 429, 404, 200, 0] {
        p.handle(F(7));
        let socket = accept(&mut p, &listener, "", Wire::Responses);
        if code == 0 {
            p.handle(Esc);
            assert!(!p.waiting() && p.open());
        } else {
            reply(socket, code, r#"{"error":"test-secret"}"#);
            finish(&mut p);
            assert!(!p.error.is_empty() && !p.error.contains("test-secret"));
        }
        assert_eq!(p.edit.as_ref().unwrap().values[MODEL], "manual");
        assert!(listener.accept().is_err());
    }
}
