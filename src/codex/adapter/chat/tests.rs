use super::*;

fn input() -> Value {
    json!({
        "model":"test/coder",
        "stream":true,
        "instructions":"Follow project rules",
        "input":[
            {"role":"developer","content":[{"type":"input_text","text":"Use the shell"}]},
            {"type":"message","role":"user","content":[{"type":"input_text","text":"Inspect and edit"}]}
        ],
        "tools":[
            {"type":"function","name":"exec_command","description":"Run shell",
                "parameters":{"type":"object","properties":{"cmd":{"type":"string","encrypted":true}},"required":null}},
            {"type":"custom","name":"apply_patch","format":{"type":"grammar","syntax":"lark","definition":"start: PATCH"}},
            {"type":"web_search"},
            {"type":"namespace","name":"workspace","tools":[{"type":"function","name":"open_file"}]}
        ],
        "tool_choice":"auto",
        "store":true,
        "metadata":{"not_forwarded":"private"}
    })
}

#[test]
fn maps_instructions_namespaces_and_custom_tools_without_codex_only_fields() {
    let mut req = input();
    req["tool_choice"] = json!({"type":"function","name":"open_file","namespace":"workspace"});
    let body = request(&req).unwrap();
    assert_eq!(body["model"], "test/coder");
    assert_eq!(body["stream"], true);
    assert_eq!(
        body["messages"],
        json!([
            {"role":"system","content":"Follow project rules\n\nUse the shell"},
            {"role":"user","content":"Inspect and edit"}
        ])
    );
    assert_eq!(body["tools"].as_array().unwrap().len(), 3);
    assert_eq!(
        body["tools"][0]["function"]["parameters"],
        json!({"type":"object","properties":{"cmd":{"type":"string"}},"required":[]})
    );
    let custom = &body["tools"][1]["function"];
    assert_eq!(custom["name"], "apply_patch");
    assert_eq!(custom["parameters"]["required"], json!(["input"]));
    assert!(
        custom["description"]
            .as_str()
            .unwrap()
            .contains("start: PATCH")
    );
    assert_eq!(body["tools"][2]["function"]["name"], "workspace__open_file");
    assert_eq!(
        body["tool_choice"]["function"]["name"],
        "workspace__open_file"
    );
    for k in ["input", "instructions", "store", "metadata"] {
        assert!(body.get(k).is_none());
    }
}

#[test]
fn parallel_calls_and_multichunk_arguments_round_trip() {
    let mut req = input();
    let data = [
        json!({"choices":[{"delta":{"role":"assistant","reasoning_content":"step "}}]}),
        json!({"choices":[{"delta":{"reasoning_content":"one","tool_calls":[
            {"index":0,"id":"shell","function":{"name":"exec_","arguments":"{\"cmd\":"}},
            {"index":1,"id":"edit","function":{"name":"apply_patch","arguments":"{\"input\":\"patch"}}
        ]}}]}),
        json!({"choices":[{"delta":{"tool_calls":[
            {"index":1,"function":{"arguments":"\\nline\"}"}},
            {"index":0,"function":{"name":"command","arguments":"\"pwd\"}"}}
        ]},"finish_reason":"tool_calls"}]}),
        json!({"choices":[],"usage":{"total_tokens":1}}),
    ];
    let items = response(&req, &data).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["type"], "function_call");
    assert_eq!(items[0]["arguments"], "{\"cmd\":\"pwd\"}");
    assert_eq!(items[0]["reasoning_content"], "step one");
    assert_eq!(items[1]["type"], "custom_tool_call");
    assert_eq!(items[1]["input"], "patch\nline");
    let turns = req["input"].as_array_mut().unwrap();
    turns.extend(items);
    turns.push(json!({"type":"custom_tool_call_output","call_id":"edit","output":"done"}));
    turns.push(json!({"role":"user","content":"reminder"}));
    turns.push(json!({"type":"function_call_output","call_id":"shell","output":[{"type":"input_text","text":"cwd"}]}));
    let replay = request(&req).unwrap();
    let rows = &replay["messages"];
    assert_eq!(rows[2]["role"], "assistant");
    assert_eq!(rows[2]["reasoning_content"], "step one");
    assert_eq!(rows[2]["tool_calls"][0]["id"], "shell");
    assert_eq!(
        rows[2]["tool_calls"][1]["function"]["arguments"],
        "{\"input\":\"patch\\nline\"}"
    );
    assert_eq!(
        rows[3],
        json!({"role":"tool","tool_call_id":"edit","content":"done"})
    );
    assert_eq!(
        rows[4],
        json!({"role":"tool","tool_call_id":"shell","content":"cwd"})
    );
    assert_eq!(rows[5]["content"], "reminder");
}

#[test]
fn joins_sse_text_and_accepts_complete_json_messages() {
    let req = input();
    let frames = [
        json!({"choices":[{"delta":{"content":"<thin"}}]}),
        json!({"choices":[{"delta":{"content":"k>unused</think>\nhello "}}]}),
        json!({"choices":[{"delta":{"content":"world"},"finish_reason":"stop"}]}),
    ];
    let items = response(&req, &frames).unwrap();
    assert_eq!(items[0]["content"][0]["text"], "hello world");
    let frames = [
        json!({"choices":[{"message":{"tool_calls":[{"id":"c","function":{"name":"workspace__open_file","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}),
    ];
    let items = response(&req, &frames).unwrap();
    assert_eq!(items[0]["namespace"], "workspace");
    assert_eq!(items[0]["name"], "open_file");
}

#[test]
fn commentary_and_call_replay_as_one_assistant_turn() {
    let mut req = input();
    let frames = [
        json!({"choices":[{"message":{"content":"Working","reasoning":"plan","tool_calls":[
        {"type":"function","id":"shell","function":{"name":"exec_command","arguments":"{\"cmd\":\"pwd\"}"}}
    ]},"finish_reason":"tool_calls"}]}),
    ];
    let items = response(&req, &frames).unwrap();
    assert_eq!(items[0]["phase"], "commentary");
    let history = req["input"].as_array_mut().unwrap();
    history.extend(items);
    history.push(json!({"type":"function_call_output","call_id":"shell","output":"cwd"}));
    let body = request(&req).unwrap();
    assert_eq!(body["messages"].as_array().unwrap().len(), 4);
    assert_eq!(body["messages"][2]["content"], "Working");
    assert_eq!(body["messages"][2]["reasoning_content"], "plan");
    assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "shell");
    assert_eq!(body["messages"][3]["tool_call_id"], "shell");
}

#[test]
fn rejects_partial_empty_and_malformed_replies_before_exposing_calls() {
    let req = input();
    for frame in [
        json!({"choices":[{"delta":{"content":"unfinished"}}]}),
        json!({"choices":[{"delta":{"content":"unfinished"},"finish_reason":"length"}]}),
        json!({"choices":[{"delta":{"content":"<think>unfinished"},"finish_reason":"stop"}]}),
        json!({"choices":[{"delta":{"reasoning_content":"only reasoning"},"finish_reason":"stop"}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"id":"x","function":{"name":"exec_command","arguments":"{"}}]},"finish_reason":"tool_calls"}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"id":"x","function":{"name":"apply_patch","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"id":"x","function":{"name":"undeclared","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}),
    ] {
        assert!(response(&req, &[frame]).is_err());
    }
}
