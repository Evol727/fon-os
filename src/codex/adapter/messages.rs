//! Responses ↔ Anthropic Messages. Adapted from CC Switch, MIT,
//! Copyright (c) 2025 Jason Young, revision 3f612792e74c42127f9e8624b88ef751e1a4434f.
//! Sources under src-tauri/src/proxy/providers/: transform_codex_anthropic.rs
//! (system text, block grouping, tool history, schemas, SSE aggregation and output)
//! and transform_codex_chat.rs (namespace and custom tool mapping).
//! mOne supplies validated frames and requires a complete turn before any tool runs.
use crate::Result;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[cfg(test)]
mod tests;

const INVALID: &str = "Invalid Anthropic Messages payload";
const INCOMPLETE: &str = "Incomplete Anthropic Messages turn";

fn is_meaningful_text(text: &str) -> bool {
    !text.trim().is_empty()
}

fn responses_system_text(item: &Value) -> Vec<String> {
    match item.get("content") {
        Some(Value::String(text)) if is_meaningful_text(text) => {
            vec![text.trim().to_string()]
        }
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| {
                matches!(
                    part.get("type").and_then(Value::as_str),
                    Some("input_text" | "output_text" | "text")
                )
                .then(|| part.get("text").and_then(Value::as_str))
                .flatten()
                .filter(|text| is_meaningful_text(text))
                .map(|text| text.trim().to_string())
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn ensure_leading_user_message(messages: &mut Vec<Value>) {
    let leads_with_user = messages
        .first()
        .and_then(|m| m.get("role"))
        .and_then(|r| r.as_str())
        == Some("user");
    if !messages.is_empty() && !leads_with_user {
        messages.insert(
            0,
            json!({
                "role": "user",
                "content": [{ "type": "text", "text": "(continuing the conversation)" }]
            }),
        );
    }
}

/// Appends a content block to messages: merge if the last message has the same role, otherwise create a new message.
fn push_block(messages: &mut Vec<Value>, role: &str, block: Value) {
    if let Some(last) = messages.last_mut() {
        if last.get("role").and_then(|r| r.as_str()) == Some(role) {
            if let Some(arr) = last.get_mut("content").and_then(|c| c.as_array_mut()) {
                arr.push(block);
                return;
            }
        }
    }
    messages.push(json!({
        "role": role,
        "content": [block]
    }));
}

/// Appends a tool result to a user turn while preserving Anthropic's required
/// ordering: every tool_result block must precede any text or image blocks.
fn push_tool_result_block(messages: &mut Vec<Value>, block: Value) {
    if let Some(last) = messages.last_mut() {
        if last.get("role").and_then(Value::as_str) == Some("user") {
            if let Some(content) = last.get_mut("content").and_then(Value::as_array_mut) {
                let insert_at = content
                    .iter()
                    .position(|item| {
                        item.get("type").and_then(Value::as_str) != Some("tool_result")
                    })
                    .unwrap_or(content.len());
                content.insert(insert_at, block);
                return;
            }
        }
    }
    messages.push(json!({
        "role": "user",
        "content": [block]
    }));
}

// A custom tool (notably apply_patch) takes raw text in Responses. Messages
// requires an object, so wrap the text and preserve the original grammar.
struct Tool<'a> {
    spec: &'a Value,
    name: &'a str,
    namespace: Option<&'a str>,
}

fn flat_name(namespace: Option<&str>, name: &str) -> String {
    namespace.map_or_else(|| name.to_owned(), |ns| format!("{ns}__{name}"))
}

fn tools<'a>(body: &'a Value) -> Result<BTreeMap<String, Tool<'a>>> {
    let mut tools = BTreeMap::new();
    let mut register = |spec: &'a Value, namespace: Option<&'a str>| -> Result<()> {
        if !matches!(spec["type"].as_str(), Some("function" | "custom")) {
            return Ok(());
        }
        let name = spec["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(INVALID)?;
        let flat = flat_name(namespace, name);
        if tools
            .insert(
                flat,
                Tool {
                    spec,
                    name,
                    namespace,
                },
            )
            .is_some()
        {
            return Err(INVALID.into());
        }
        Ok(())
    };
    for spec in body["tools"].as_array().into_iter().flatten() {
        if spec["type"] == "namespace" {
            let namespace = spec["name"].as_str().ok_or(INVALID)?;
            let children = spec
                .get("tools")
                .or_else(|| spec.get("children"))
                .and_then(Value::as_array)
                .ok_or(INVALID)?;
            for child in children {
                register(child, Some(namespace))?;
            }
        } else {
            register(spec, spec["namespace"].as_str())?;
        }
    }
    Ok(tools)
}

fn definition(name: &str, tool: &Tool) -> Value {
    let spec = tool.spec;
    if spec["type"] == "custom" {
        return json!({"name":name,"description":format!("Pass the raw tool input as the input string. Original tool definition:\n{spec}"),
            "input_schema":{"type":"object","properties":{"input":{"type":"string"}},"required":["input"]}});
    }
    let mut input_schema = spec
        .get("parameters")
        .cloned()
        .filter(|value| value.as_object().is_some_and(|object| !object.is_empty()))
        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
    input_schema["type"] = json!("object");
    let mut tool = json!({ "name": name, "input_schema": input_schema });
    if let Some(description) = spec.get("description").and_then(|value| value.as_str()) {
        tool["description"] = json!(description);
    }
    tool
}

fn content(part: &Value) -> Result<Value> {
    match part["type"].as_str() {
        Some("input_text" | "output_text" | "text") => {
            Ok(json!({"type":"text","text":part["text"].as_str().ok_or(INVALID)?}))
        }
        Some("refusal") => {
            Ok(json!({"type":"text","text":part["refusal"].as_str().ok_or(INVALID)?}))
        }
        Some("input_image") => {
            // Only inline data. Never ask an upstream to dereference a URL.
            let (mime, data) = part["image_url"]
                .as_str()
                .and_then(|url| url.strip_prefix("data:"))
                .and_then(|url| url.split_once(";base64,"))
                .filter(|(mime, _)| mime.starts_with("image/"))
                .ok_or(INVALID)?;
            Ok(json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}))
        }
        _ => Err(INVALID.into()),
    }
}

// Only replay provider-signed blocks from this route's in-memory tool history.
// The route consumes the private field before encoding Codex events.
fn replayable(block: &Value) -> bool {
    let field = match block["type"].as_str() {
        Some("thinking") if block["thinking"].is_string() => "signature",
        Some("redacted_thinking") => "data",
        _ => return false,
    };
    block[field].as_str().is_some_and(|s| !s.is_empty())
}

fn history(items: &[Value], system: &mut Vec<String>) -> Result<Vec<Value>> {
    let mut messages: Vec<Value> = Vec::new();
    for item in items {
        if matches!(item["role"].as_str(), Some("system" | "developer")) {
            system.extend(responses_system_text(item));
            continue;
        }
        match item["type"].as_str() {
            Some("function_call" | "custom_tool_call") => {
                if let Some(encoded) = item["reasoning_content"].as_str() {
                    let replay: Vec<Value> = serde_json::from_str(encoded).map_err(|_| INVALID)?;
                    if !replay.iter().all(replayable) {
                        return Err(INVALID.into());
                    }
                    if let Some(last) = messages.last_mut().filter(|m| m["role"] == "assistant") {
                        last["content"]
                            .as_array_mut()
                            .ok_or(INVALID)?
                            .splice(..0, replay);
                    } else {
                        for block in replay {
                            push_block(&mut messages, "assistant", block);
                        }
                    }
                }
                let name = flat_name(
                    item["namespace"].as_str(),
                    item["name"].as_str().ok_or(INVALID)?,
                );
                let call_id = item["call_id"].as_str().ok_or(INVALID)?;
                let input: Value = if item["type"] == "custom_tool_call" {
                    json!({"input":item["input"].as_str().ok_or(INVALID)?})
                } else {
                    let arguments = item["arguments"].as_str().ok_or(INVALID)?;
                    if arguments.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(arguments).map_err(|_| INVALID)?
                    }
                };
                if !input.is_object() || item["status"] == "incomplete" {
                    return Err(INVALID.into());
                }
                push_block(
                    &mut messages,
                    "assistant",
                    json!({"type":"tool_use","id":call_id,"name":name,"input":input}),
                );
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let call_id = item["call_id"].as_str().ok_or(INVALID)?;
                let output = match item.get("output").ok_or(INVALID)? {
                    Value::Array(parts) => {
                        Value::Array(parts.iter().map(content).collect::<Result<_>>()?)
                    }
                    text @ Value::String(_) => text.clone(),
                    other => Value::String(other.to_string()),
                };
                push_tool_result_block(
                    &mut messages,
                    json!({"type":"tool_result","tool_use_id":call_id,"content":output}),
                );
            }
            Some("input_text" | "input_image") => push_block(&mut messages, "user", content(item)?),
            Some("reasoning") => (),
            _ => {
                let role = if item["role"] == "assistant" {
                    "assistant"
                } else {
                    "user"
                };
                match item.get("content") {
                    Some(Value::String(text)) if is_meaningful_text(text) => {
                        push_block(&mut messages, role, json!({"type":"text","text":text}))
                    }
                    Some(Value::Array(parts)) => {
                        for part in parts {
                            let block = content(part)?;
                            if block["type"] != "text"
                                || block["text"].as_str().is_some_and(is_meaningful_text)
                            {
                                push_block(&mut messages, role, block);
                            }
                        }
                    }
                    _ => (),
                }
            }
        }
    }
    Ok(messages)
}

pub(super) fn request(body: &Value) -> Result<Value> {
    let mut system_parts = Vec::new();
    if let Some(text) = body["instructions"]
        .as_str()
        .filter(|s| is_meaningful_text(s))
    {
        system_parts.push(text.trim().to_string());
    }
    let mut messages = match body.get("input") {
        Some(Value::Array(items)) => history(items, &mut system_parts)?,
        Some(Value::String(text)) if is_meaningful_text(text) => {
            vec![json!({"role":"user","content":[{"type":"text","text":text}]})]
        }
        _ => return Err(INVALID.into()),
    };
    ensure_leading_user_message(&mut messages);
    if messages.is_empty() {
        return Err(INVALID.into());
    }
    let max_tokens = body["max_output_tokens"]
        .as_u64()
        .filter(|v| *v > 0)
        .unwrap_or(8192);
    let mut result = json!({"model":body["model"].as_str().ok_or(INVALID)?,"messages":messages,"max_tokens":max_tokens,"stream":true});
    if !system_parts.is_empty() {
        result["system"] = json!(system_parts.join("\n\n"));
    }

    let declared = tools(body)?;
    if !declared.is_empty() {
        result["tools"] = Value::Array(
            declared
                .iter()
                .map(|(name, tool)| definition(name, tool))
                .collect(),
        );
        let mut choice = match body.get("tool_choice") {
            Some(Value::String(s)) if s == "required" => json!({"type":"any"}),
            Some(Value::String(s)) if s == "none" => json!({"type":"none"}),
            Some(c) if matches!(c["type"].as_str(), Some("function" | "custom")) => {
                let name = flat_name(c["namespace"].as_str(), c["name"].as_str().ok_or(INVALID)?);
                if !declared.contains_key(&name) {
                    return Err(INVALID.into());
                }
                json!({"type":"tool","name":name})
            }
            _ => json!({"type":"auto"}),
        };
        if body["parallel_tool_calls"] == false && choice["type"] != "none" {
            choice["disable_parallel_tool_use"] = json!(true);
        }
        result["tool_choice"] = choice;
    }
    Ok(result)
}

// CC Switch's anthropic_sse_to_message_value, adapted to already parsed
// frames. Never turn truncation or malformed tool arguments into a valid call.
fn aggregate(frames: &[Value]) -> Result<Value> {
    let mut message: Option<Value> = None;
    let mut blocks: BTreeMap<u64, Value> = BTreeMap::new();
    let mut json_accum: BTreeMap<u64, String> = BTreeMap::new();
    let mut stop_reason: Option<&str> = None;
    let mut saw_message_stop = false;
    for value in frames {
        let event = value["type"].as_str().ok_or(INVALID)?;
        if event == "ping" {
            continue;
        }
        if saw_message_stop || !value["error"].is_null() {
            return Err(INVALID.into());
        }
        if message.is_none() {
            if event != "message_start" || !value["message"].is_object() {
                return Err(INVALID.into());
            }
            message = Some(value["message"].clone());
            continue;
        }
        let index = || value["index"].as_u64().ok_or(INVALID);
        match event {
            "content_block_start" if stop_reason.is_none() => {
                let i = index()?;
                let block = value
                    .get("content_block")
                    .filter(|b| b.is_object())
                    .ok_or(INVALID)?;
                if blocks.insert(i, block.clone()).is_some() {
                    return Err(INVALID.into());
                }
                json_accum.entry(i).or_default();
            }
            "content_block_delta" => {
                let i = index()?;
                let block = blocks.get_mut(&i).ok_or(INVALID)?;
                let pending = json_accum.get_mut(&i).ok_or(INVALID)?;
                let delta = &value["delta"];
                match (block["type"].as_str(), delta["type"].as_str()) {
                    (Some("text"), Some("text_delta"))
                    | (Some("thinking"), Some("thinking_delta" | "signature_delta")) => {
                        let field = delta["type"]
                            .as_str()
                            .and_then(|s| s.strip_suffix("_delta"))
                            .ok_or(INVALID)?;
                        let text = delta[field].as_str().ok_or(INVALID)?;
                        match &mut block[field] {
                            Value::String(existing) => existing.push_str(text),
                            Value::Null => block[field] = json!(text),
                            _ => return Err(INVALID.into()),
                        }
                    }
                    (Some("tool_use"), Some("input_json_delta")) => {
                        pending.push_str(delta["partial_json"].as_str().ok_or(INVALID)?)
                    }
                    (Some("text"), Some("citations_delta")) => (),
                    _ => return Err(INVALID.into()),
                }
            }
            "content_block_stop" => {
                let i = index()?;
                let accum = json_accum.remove(&i).ok_or(INVALID)?;
                if !accum.is_empty() {
                    let parsed: Value = serde_json::from_str(&accum).map_err(|_| INVALID)?;
                    blocks.get_mut(&i).ok_or(INVALID)?["input"] = parsed;
                }
            }
            "message_delta" if json_accum.is_empty() => {
                if let Some(reason) = value.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    stop_reason = Some(reason);
                }
            }
            "message_stop" if json_accum.is_empty() => saw_message_stop = true,
            _ => return Err(INCOMPLETE.into()),
        }
    }
    if !saw_message_stop || blocks.keys().copied().ne(0..blocks.len() as u64) {
        return Err(INCOMPLETE.into());
    }
    let mut message = message.ok_or(INCOMPLETE)?;
    message["content"] = Value::Array(blocks.into_values().collect());
    message["stop_reason"] = json!(stop_reason.ok_or(INCOMPLETE)?);
    Ok(message)
}

pub(super) fn response(body: &Value, frames: &[Value]) -> Result<Vec<Value>> {
    let stream;
    let message = match frames {
        [m] if m["type"] == "message" && m["error"].is_null() => m,
        _ => {
            stream = aggregate(frames)?;
            &stream
        }
    };
    let expects_tool = match message["stop_reason"].as_str() {
        Some("tool_use") => true,
        Some("end_turn" | "stop_sequence") => false,
        _ => return Err(INCOMPLETE.into()),
    };
    let blocks = message["content"].as_array().ok_or(INVALID)?;
    let declared = tools(body)?;
    let mut seen = HashSet::new();
    let id = message["id"]
        .as_str()
        .filter(|id| id.len() <= 256)
        .unwrap_or("messages");

    let mut output: Vec<Value> = Vec::new();
    let mut text_parts: Vec<Value> = Vec::new();
    let mut replay = Vec::new();

    let flush_text = |output: &mut Vec<Value>, text_parts: &mut Vec<Value>| {
        if !text_parts.is_empty() {
            let idx = output.len();
            output.push(json!({
                "id": format!("msg_{id}_{idx}"),
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": std::mem::take(text_parts)
            }));
        }
    };
    for block in blocks {
        match block["type"].as_str() {
            Some("text") => {
                let text = block["text"].as_str().ok_or(INVALID)?;
                if !text.is_empty() {
                    text_parts.push(json!({"type":"output_text","text":text,"annotations":[]}));
                }
            }
            Some("tool_use") => {
                flush_text(&mut output, &mut text_parts);
                let call_id = block["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(INVALID)?;
                if !seen.insert(call_id) {
                    return Err(INVALID.into());
                }
                let name = block["name"].as_str().ok_or(INVALID)?;
                let tool = declared.get(name).ok_or(INVALID)?;
                let input = block
                    .get("input")
                    .filter(|v| v.is_object())
                    .ok_or(INVALID)?;
                let mut item = json!({"status":"completed","call_id":call_id,"name":tool.name});
                if tool.spec["type"] == "custom" {
                    item["type"] = json!("custom_tool_call");
                    item["id"] = json!(format!("ctc_{call_id}"));
                    item["input"] = json!(input["input"].as_str().ok_or(INVALID)?);
                } else {
                    item["type"] = json!("function_call");
                    item["id"] = json!(format!("fc_{call_id}"));
                    item["arguments"] = json!(input.to_string());
                }
                if let Some(ns) = tool.namespace {
                    item["namespace"] = json!(ns);
                }
                if !replay.is_empty() {
                    item["reasoning_content"] = serde_json::to_string(&replay)?.into();
                    replay.clear();
                }
                output.push(item);
            }
            Some("thinking" | "redacted_thinking") => {
                if replayable(block) {
                    replay.push(block);
                }
            }
            _ => return Err(INVALID.into()),
        }
    }
    flush_text(&mut output, &mut text_parts);
    if output.is_empty() || expects_tool == seen.is_empty() {
        return Err(INCOMPLETE.into());
    }
    Ok(output)
}
