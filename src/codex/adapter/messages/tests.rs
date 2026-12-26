use super::*;

fn task() -> Value {
    json!({
        "model":"example/model",
        "instructions":"base rules",
        "input":[
            {"type":"message","role":"developer","content":[{"type":"input_text","text":"project rules"}]},
            {"type":"message","role":"user","content":[{"type":"input_text","text":"edit the copy"}]}
        ],
        "tools":[
            {"type":"function","name":"exec_command","strict":true,"parameters":{"type":"object","properties":{"cmd":{"type":"string"}}}},
            {"type":"custom","name":"apply_patch","format":{"type":"grammar","definition":"patch grammar"}},
            {"type":"web_search"}
        ],
        "tool_choice":"auto","store":false,"max_output_tokens":2048
    })
}

#[test]
fn request_preserves_instructions_and_only_supported_tools() {
    let body = request(&task()).unwrap();
    assert_eq!(body["model"], "example/model");
    assert_eq!(body["system"], "base rules\n\nproject rules");
    assert_eq!(body["stream"], true);
    assert_eq!(body["max_tokens"], 2048);
    assert_eq!(
        body["messages"],
        json!([{"role":"user","content":[{"type":"text","text":"edit the copy"}]}])
    );
    assert_eq!(body["tool_choice"], json!({"type":"auto"}));
    let tools = body["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], "apply_patch");
    assert_eq!(tools[0]["input_schema"]["required"], json!(["input"]));
    assert!(
        tools[0]["description"]
            .as_str()
            .unwrap()
            .contains("patch grammar")
    );
    assert_eq!(tools[1]["name"], "exec_command");
    assert_eq!(
        tools[1]["input_schema"]["properties"]["cmd"]["type"],
        "string"
    );
    assert!(tools[1].get("strict").is_none());
    assert!(body.get("store").is_none());
}

fn tool_frames() -> Vec<Value> {
    vec![
        json!({"type":"message_start","message":{"id":"first","role":"assistant","type":"message","content":[]}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"tool_A","name":"exec_command","input":{}}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"cmd\":\"echo "}}),
        json!({"type":"ping"}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"ok\"}"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"tool_B","name":"apply_patch","input":{}}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"input\":\"*** Begin Patch\\n*** End Patch\"}"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        json!({"type":"message_stop"}),
    ]
}

#[test]
fn streamed_parallel_calls_and_results_round_trip() {
    let mut body = task();
    let calls = response(&body, &tool_frames()).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["call_id"], "tool_A");
    assert_eq!(calls[0]["type"], "function_call");
    assert_eq!(calls[0]["arguments"], r#"{"cmd":"echo ok"}"#);
    assert_eq!(calls[1]["type"], "custom_tool_call");
    assert_eq!(calls[1]["input"], "*** Begin Patch\n*** End Patch");
    let input = body["input"].as_array_mut().unwrap();
    input.extend(calls);
    input.push(json!({"type":"message","role":"user","content":"next request"}));
    input.push(json!({"type":"function_call_output","call_id":"tool_A","output":"ok"}));
    input.push(json!({"type":"custom_tool_call_output","call_id":"tool_B","output":[{"type":"input_text","text":"applied"}]}));
    let history = &request(&body).unwrap()["messages"];
    assert_eq!(history.as_array().unwrap().len(), 3);
    assert_eq!(history[1]["role"], "assistant");
    assert_eq!(history[1]["content"][0]["input"], json!({"cmd":"echo ok"}));
    assert_eq!(
        history[1]["content"][1]["input"],
        json!({"input":"*** Begin Patch\n*** End Patch"})
    );
    assert_eq!(history[2]["role"], "user");
    assert_eq!(
        history[2]["content"],
        json!([
            {"type":"tool_result","tool_use_id":"tool_A","content":"ok"},
            {"type":"tool_result","tool_use_id":"tool_B","content":[{"type":"text","text":"applied"}]},
            {"type":"text","text":"next request"}
        ])
    );
}

#[test]
fn truncated_frames_invalid_arguments_and_unlisted_tools_fail_closed() {
    let body = task();
    let frames = tool_frames();
    for i in 0..frames.len() {
        assert!(
            response(&body, &frames[..i]).is_err(),
            "unexpected success at {i}"
        );
    }
    let mut missing = tool_frames();
    missing.remove(5);
    assert!(response(&body, &missing).is_err());
    let mut corrupt = tool_frames();
    corrupt[4]["delta"]["partial_json"] = json!("}");
    assert!(response(&body, &corrupt).is_err());
    let mut unlisted = tool_frames();
    unlisted[1]["content_block"]["name"] = json!("not_declared");
    assert!(response(&body, &unlisted).is_err());
    let mut duplicate = tool_frames();
    duplicate[6]["content_block"]["id"] = json!("tool_A");
    assert!(response(&body, &duplicate).is_err());
    let mut limited = tool_frames();
    limited[9]["delta"]["stop_reason"] = json!("max_tokens");
    assert!(response(&body, &limited).is_err());
    let mut failed = tool_frames();
    failed.push(json!({"type":"error","error":{"message":"do not echo"}}));
    assert!(
        !response(&body, &failed)
            .unwrap_err()
            .to_string()
            .contains("do not echo")
    );
}

#[test]
fn text_only_json_and_streaming_replies_match() {
    let body = json!({"input":"hello","model":"model-id","tool_choice":"auto"});
    let req = request(&body).unwrap();
    assert!(req.get("tools").is_none() && req.get("tool_choice").is_none());
    let single = json!({"type":"message","id":"x","stop_reason":"end_turn","content":[{"type":"text","text":"done!"}]});
    let frames = [
        json!({"type":"message_start","message":{"id":"x"}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"do"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ne!"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
        json!({"type":"message_stop"}),
    ];
    let reply = response(&body, &frames).unwrap();
    assert_eq!(reply, response(&body, &[single]).unwrap());
    assert_eq!(reply[0]["content"][0]["text"], "done!");
    assert_eq!(reply[0]["role"], "assistant");
}

#[test]
fn only_signed_envelopes_replay_once_before_tool_calls() {
    let mut body = task();
    let mut frames = tool_frames();
    for frame in &mut frames {
        if let Some(index) = frame["index"].as_u64() {
            frame["index"] = json!(index + 1);
        }
    }
    frames.splice(1..1,[
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"test-only"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"stub"}}),
        json!({"type":"content_block_stop","index":0})
    ]);
    let calls = response(&body, &frames).unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].get("reasoning_content").is_none());
    let replay = body["input"].as_array_mut().unwrap();
    replay.extend(calls);
    replay.push(json!({"type":"function_call_output","call_id":"tool_A","output":"ok"}));
    replay.push(json!({"type":"custom_tool_call_output","call_id":"tool_B","output":"ok"}));
    let history = &request(&body).unwrap()["messages"];
    assert_eq!(
        history[1]["content"][0],
        json!({"type":"thinking","thinking":"test-only","signature":"stub"})
    );
    assert_eq!(history[1]["content"].as_array().unwrap().len(), 3);
    frames.remove(3);
    let plain = response(&body, &frames).unwrap();
    assert!(plain[0].get("reasoning_content").is_none());
}

#[test]
fn namespaced_tools_remain_unambiguous() {
    let body = json!({"input":"hello","model":"m","tools":[{"type":"namespace","name":"functions","tools":[{"type":"function","name":"list"}]}],
        "tool_choice":{"type":"function","namespace":"functions","name":"list"},"parallel_tool_calls":false});
    let req = request(&body).unwrap();
    assert_eq!(req["tools"][0]["name"], "functions__list");
    assert_eq!(
        req["tool_choice"],
        json!({"type":"tool","name":"functions__list","disable_parallel_tool_use":true})
    );
    let call = json!({"type":"message","stop_reason":"tool_use","content":[{"type":"tool_use","name":"functions__list","id":"tool_C","input":{}}]});
    let calls = response(&body, &[call]).unwrap();
    assert_eq!(calls[0]["name"], "list");
    assert_eq!(calls[0]["namespace"], "functions");
}
