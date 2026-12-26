use super::*;
use serde_json::json;

#[test]
fn event_framing_handles_crlf_comments_multiline_and_truncation() {
    let bytes=b": heartbeat\r\n\r\nevent: chunk\r\ndata: {\"text\":\r\ndata: \"hi\"}\r\n\r\ndata: [DONE]\r\n\r\n";
    assert_eq!(sse::parse(bytes).unwrap(), [json!({"text":"hi"})]);
    for bad in [
        "data: {",
        "data: [DONE]\n\n",
        "data: {}\n\ndata: [DONE]\n\ndata: {}",
        "data: {\"error\":{\"message\":\"no\"}}",
    ] {
        assert!(sse::parse(bad.as_bytes()).is_err());
    }
    let output = vec![
        json!({"id":"m","type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"中文"}]}),
    ];
    let frames = sse::parse(
        &sse::encode(
            "custom",
            1,
            output.clone(),
            &[json!({"usage":{"prompt_tokens":3,"completion_tokens":5}})],
        )
        .unwrap(),
    )
    .unwrap();
    for (i, v) in frames.iter().enumerate() {
        assert_eq!(v["sequence_number"], i);
    }
    let last = frames.last().unwrap();
    assert_eq!(last["type"], "response.completed");
    assert_eq!(last["response"]["usage"]["total_tokens"], 8);
    assert_eq!(last["response"]["output"], json!(output));
}

#[test]
fn local_route_only_accepts_a_single_authenticated_responses_request() {
    let good = "POST /v1/responses HTTP/1.1\r\nAuthorization: Bearer fixture\r\nContent-Length: 2\r\n\r\n{}";
    assert_eq!(
        read_request(&mut good.as_bytes(), "Bearer fixture").unwrap(),
        b"{}"
    );
    for bad in [
        good.replace("fixture", "other"),
        good.replace("POST", "GET"),
        good.replace("responses", "chat/completions"),
        good.replace(
            "Content-Length:",
            "Authorization: Bearer fixture\r\nContent-Length:",
        ),
        good.replace(
            "Content-Length:",
            "Transfer-Encoding: chunked\r\nContent-Length:",
        ),
        good.replace("Content-Length:", "Content-Length: 2\r\nContent-Length:"),
        good.replace(": 2", ": 99999999"),
        good.replace(": 2", ": 1"),
        good.replace(": 2", ": 3"),
    ] {
        assert!(read_request(&mut bad.as_bytes(), "Bearer fixture").is_err());
    }
}

#[test]
fn credentials_and_curl_configuration_cannot_come_from_the_prompt() {
    let body =
        json!({"messages":[{"content":"@file\nurl = \"https://example.invalid\"\r\n\\\t中文"}]});
    let mut server = Server {
        token: "Bearer route-only".into(),
        model: "model".into(),
        endpoint: "http://127.0.0.1:0/v1/chat/completions".into(),
        wire: Wire::Chat,
        key: Some("test-key".into()),
        reasoning: HashMap::new(),
        turns: 0,
    };
    for wire in [Wire::Chat, Wire::Messages] {
        server.wire = wire;
        let config = server.config(&body).unwrap();
        assert!(!config.contains("route-only"));
        assert_eq!(config.matches("test-key").count(), 1);
        assert!(
            config
                .lines()
                .all(|l| l.starts_with("header = ") || l.starts_with("data-binary = "))
        );
        let payload = config
            .lines()
            .last()
            .unwrap()
            .strip_prefix("data-binary = ")
            .unwrap();
        let plain: String = serde_json::from_str(payload).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&plain).unwrap(), body);
        assert_eq!(config.contains("x-api-key:"), wire == Wire::Messages);
        assert_eq!(config.contains("Authorization: Bearer"), wire == Wire::Chat);
    }
    for raw in [
        json!({"model":"other","stream":true}),
        json!({"model":"model","stream":false}),
        json!({"model":"model","stream":true,"previous_response_id":"unrelated"}),
    ] {
        assert!(
            server
                .convert(&serde_json::to_vec(&raw).unwrap(), &AtomicBool::new(false))
                .is_err()
        );
    }
    assert_eq!(server.turns, 0);
}

#[test]
#[ignore = "requires system curl and loopback sockets"]
fn errors_redirects_and_cancellation_close_the_route_without_retry() {
    use std::{
        io::{BufRead, BufReader},
        net::TcpStream,
    };
    let upstream = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    upstream.set_nonblocking(true).unwrap();
    let api = format!("http://{}/v1", upstream.local_addr().unwrap());
    let profile = Profile::new_with_wire("test", &api, "fixture-secret", None, Wire::Chat).unwrap();
    for code in [401, 429, 302, 200, 0] {
        let (route, local) = Route::start(&profile).unwrap();
        let addr = local
            .base
            .strip_prefix("http://")
            .unwrap()
            .strip_suffix("/v1")
            .unwrap();
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let token = local.credential().unwrap().unwrap();
        assert_ne!(token, "fixture-secret");
        let data=json!({"model":"test","stream":true,"input":[{"type":"message","role":"user","content":"test"}]}).to_string();
        write!(client,"POST /v1/responses HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{data}",data.len()).unwrap();
        let start = Instant::now();
        let mut socket = loop {
            if let Ok((s, _)) = upstream.accept() {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(POLL);
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut reader = BufReader::new(&mut socket);
        let mut header = String::new();
        while reader.read_line(&mut header).unwrap() > 2 {}
        let len = header
            .to_ascii_lowercase()
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        reader.read_exact(&mut vec![0; len]).unwrap();
        if code == 0 {
            let now = Instant::now();
            drop(route);
            assert!(now.elapsed() < Duration::from_secs(3));
        } else {
            let payload = "data: {\"choices\":[{\"delta\":{\"content\":\"private-body\"}}]}\n\n";
            write!(socket,"HTTP/1.1 {code} Reply\r\nLocation: {api}/forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",payload.len()).unwrap();
            drop(socket);
            let mut result = String::new();
            client.read_to_string(&mut result).unwrap();
            assert!(result.starts_with("HTTP/1.1 400"));
            let error = route.finish().unwrap_err().to_string();
            for secret in ["fixture-secret", "private-body", &token] {
                assert!(!result.contains(secret) && !error.contains(secret));
            }
        }
        assert!(TcpStream::connect(addr).is_err());
        assert!(upstream.accept().is_err());
    }
}
