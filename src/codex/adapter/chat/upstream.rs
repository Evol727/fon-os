//! Extracted and adapted from CC Switch 3f612792e74c42127f9e8624b88ef751e1a4434f.
//! Copyright (c) 2025 Jason Young. MIT licensed, see docs/CC-Switch-MIT.md.
//! Only stateless transformations are included. mOne owns the caller and transport.
use serde_json::{Value, json};

// src-tauri/src/proxy/providers/transform_codex_chat.rs
const CUSTOM_TOOL_INPUT_FIELD: &str = "input";
pub(super) const CHAT_TOOL_NAME_MAX_LEN: usize = 64;
const CUSTOM_TOOL_INPUT_DESCRIPTION: &str = "Raw string input for the original custom tool. Preserve formatting exactly and follow the original tool definition embedded in the description.";
const CUSTOM_TOOL_PRESERVED_METADATA_HEADING: &str = "Original tool definition:";

fn is_valid_chat_tool_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'
}

pub(super) fn sanitize_chat_tool_prefix(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    for ch in raw.chars() {
        if out.len() >= max_len {
            break;
        }
        if is_valid_chat_tool_char(ch) {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() && max_len > 0 {
        out.push('t');
    }
    out
}

pub(super) fn build_custom_chat_tool(tool: &Value, chat_name: &str) -> Value {
    let description = json!(responses_custom_tool_description(tool));
    json!({
        "type": "function",
        "function": {
            "name": chat_name,
            "description": description,
            "parameters": {
                "type": "object",
                "properties": {
                    CUSTOM_TOOL_INPUT_FIELD: {
                        "type": "string",
                        "description": CUSTOM_TOOL_INPUT_DESCRIPTION
                    }
                },
                "required": [CUSTOM_TOOL_INPUT_FIELD]
            }
        }
    })
}

pub(super) fn responses_role_to_chat_role(role: &str) -> &'static str {
    match role {
        "system" | "developer" => "system",
        "assistant" => "assistant",
        "tool" => "tool",
        "user" | "latest_reminder" => "user",
        _ => "user",
    }
}

pub(super) fn responses_tool_name(tool: &Value) -> Option<String> {
    tool.get("function")
        .and_then(|function| function.get("name"))
        .or_else(|| tool.get("name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn responses_custom_tool_description(tool: &Value) -> String {
    let mut description = String::new();
    description.push_str(CUSTOM_TOOL_PRESERVED_METADATA_HEADING);
    description.push_str("\n```json\n");
    description.push_str(&tool.to_string());
    description.push_str("\n```");
    description
}

/// Normalize a function's `parameters` JSON Schema for strict Chat Completions
/// providers while preserving the schema's validation semantics.
///
/// Some Responses tools carry `parameters: null`, `parameters: {"type": null}`
/// or `required: null`. A few strict OpenAI-compatible gateways also require
/// `required` to be an array whenever `additionalProperties` is `false`.
pub(super) fn normalize_function_parameters(params: Option<&Value>) -> Value {
    let mut params = match params {
        Some(Value::Object(obj)) => Value::Object(obj.clone()),
        _ => json!({"type": "object", "properties": {}}),
    };
    sanitize_parameter_schema(&mut params, true);
    params
}

fn sanitize_parameter_schema(schema: &mut Value, is_root: bool) {
    let Value::Object(obj) = schema else {
        return;
    };

    // Codex multi-agent v2 stamps a Responses-only `"encrypted": true` marker on
    // some parameters (spawn_agent / send_message `message`). It is not a JSON
    // Schema keyword; Gemini behind a Chat gateway rejects the whole request
    // with `Unknown name "encrypted"` (#9168). Only schema nodes reach here, so
    // a parameter that is itself named `encrypted` (a key of `properties`) and
    // literal data under `default` / `examples` / `enum` stay untouched.
    obj.remove("encrypted");

    if is_root && obj.get("type").and_then(Value::as_str) != Some("object") {
        obj.insert("type".to_string(), json!("object"));
    }

    let invalid_required = obj
        .get("required")
        .is_some_and(|required| !required.is_array());
    let strict_object_without_required = obj.get("required").is_none()
        && obj.get("additionalProperties") == Some(&Value::Bool(false));
    if invalid_required || strict_object_without_required {
        obj.insert("required".to_string(), json!([]));
    }

    // Recurse only through keywords whose values are themselves schemas. This
    // avoids rewriting arbitrary JSON objects in `default` or `examples`.
    for key in [
        "properties",
        "patternProperties",
        "$defs",
        "definitions",
        "dependentSchemas",
        "dependencies",
    ] {
        if let Some(children) = obj.get_mut(key).and_then(Value::as_object_mut) {
            for child in children.values_mut() {
                sanitize_parameter_schema_value(child, false);
            }
        }
    }

    for key in [
        "items",
        "additionalItems",
        "contains",
        "propertyNames",
        "additionalProperties",
        "unevaluatedItems",
        "unevaluatedProperties",
        "contentSchema",
        "not",
        "if",
        "then",
        "else",
    ] {
        if let Some(child) = obj.get_mut(key) {
            sanitize_parameter_schema_value(child, false);
        }
    }

    for key in ["prefixItems", "allOf", "anyOf", "oneOf"] {
        if let Some(children) = obj.get_mut(key).and_then(Value::as_array_mut) {
            for child in children {
                sanitize_parameter_schema_value(child, false);
            }
        }
    }
}

fn sanitize_parameter_schema_value(value: &mut Value, is_root: bool) {
    match value {
        Value::Object(_) => sanitize_parameter_schema(value, is_root),
        Value::Array(children) => {
            for child in children {
                sanitize_parameter_schema_value(child, false);
            }
        }
        _ => {}
    }
}

// src-tauri/src/proxy/providers/codex_chat_common.rs
// 穷举上游可能的 reasoning 回传字段，优先级：reasoning_content > reasoning(字符串/对象) > reasoning_text > reasoning_details。
// reasoning_text 是 GitHub Copilot `/chat/completions` 的思考字段（#10242）。
// 不依赖 provider meta 的 outputFormat 声明，因此对各家 Chat 兼容接口都能兜底提取。
pub(super) fn extract_reasoning_field_text(value: &Value) -> Option<String> {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(reasoning) = value.get("reasoning") {
        for key in ["content", "text", "summary"] {
            if let Some(text) = reasoning.get(key).and_then(|v| v.as_str()) {
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }

    if let Some(text) = value.get("reasoning_text").and_then(|v| v.as_str()) {
        if !text.is_empty() {
            return Some(text.to_string());
        }
    }

    if let Some(details) = value.get("reasoning_details") {
        if let Some(text) = extract_reasoning_details_text(details) {
            return Some(text);
        }
    }

    None
}

fn extract_reasoning_details_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => (!text.is_empty()).then(|| text.to_string()),
        Value::Array(parts) => {
            let text = parts
                .iter()
                .filter_map(extract_reasoning_detail_part_text)
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            (!text.is_empty()).then_some(text)
        }
        Value::Object(_) => extract_reasoning_detail_part_text(value),
        _ => None,
    }
}

fn extract_reasoning_detail_part_text(value: &Value) -> Option<String> {
    for key in ["text", "content", "summary"] {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }

    if let Some(parts) = value.get("parts").and_then(|v| v.as_array()) {
        let text = parts
            .iter()
            .filter_map(extract_reasoning_detail_part_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        return (!text.is_empty()).then_some(text);
    }

    None
}

/// 上游响应 `content` 里按顺序取出的一段正文或思考。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ChatContentSegment {
    Text(String),
    Thinking(String),
}

/// 把上游响应的 `content` 拆成有序的正文 / 思考段，空段丢弃。
///
/// `content` 可以是字符串，也可以是分段数组：Mistral 开思考后返回
/// `[{"type":"thinking","thinking":[{"type":"text","text":..}]}, {"type":"text","text":..}]`，
/// 流式里数组和字符串会在同一条流里交替出现（#9902）。只认 text / output_text /
/// thinking 三种段，refusal 等其余段由调用方自己处理。
pub(super) fn chat_content_segments(content: &Value) -> Vec<ChatContentSegment> {
    match content {
        Value::String(text) if !text.is_empty() => vec![ChatContentSegment::Text(text.clone())],
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| match part.get("type").and_then(Value::as_str) {
                Some("text" | "output_text") => part
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .map(|text| ChatContentSegment::Text(text.to_string())),
                Some("thinking") => chat_thinking_part_text(part).map(ChatContentSegment::Thinking),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `{"type":"thinking"}` 段的思考文本。`thinking` 字段是字符串，或 TextChunk 数组
/// （Mistral）；数组里是同一段思考的连续片段，直接拼接。
pub(super) fn chat_thinking_part_text(part: &Value) -> Option<String> {
    let text = match part.get("thinking")? {
        Value::String(text) => text.clone(),
        Value::Array(chunks) => chunks
            .iter()
            .filter_map(|chunk| chunk.get("text").and_then(Value::as_str))
            .collect(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

// src-tauri/src/proxy/providers/inline_think.rs
/// 内联思考标签：`<think>`（MiniMax M3 等）与 `<thinking>`（DeepSeek 系等）。
const INLINE_THINK_TAG_PAIRS: [(&str, &str); 2] =
    [("<think>", "</think>"), ("<thinking>", "</thinking>")];

/// 标签与内容之间的分隔符（开标签之后、闭合标签前后）。
/// 只认换行：空格、制表符可能是正文的缩进。
const THINK_SEPARATORS: [char; 2] = ['\r', '\n'];

pub(super) fn strip_leading_think_open_tag(text: &str) -> Option<&str> {
    let after_ws = text.trim_start();
    INLINE_THINK_TAG_PAIRS
        .iter()
        .find_map(|(open_tag, _)| after_ws.strip_prefix(open_tag))
}

/// 在文本里找最早出现的闭合标签。容忍开闭不配对（如 `<think>` 开、`</thinking>` 闭）：
/// 只认配对闭合会让整段连正文一起被当成推理吞掉。
fn find_think_close_tag(text: &str) -> Option<(usize, &'static str)> {
    INLINE_THINK_TAG_PAIRS
        .iter()
        .filter_map(|(_, close_tag)| text.find(close_tag).map(|index| (index, *close_tag)))
        .min_by_key(|(index, _)| *index)
}

pub(super) fn split_leading_think_block(text: &str) -> Option<(String, String)> {
    let body = strip_leading_think_open_tag(text)?;
    let (close_start, close_tag) = find_think_close_tag(body)?;
    let answer = body[close_start + close_tag.len()..].trim_start_matches(THINK_SEPARATORS);

    let thinking = body[..close_start].trim_matches(THINK_SEPARATORS);

    Some((thinking.to_string(), answer.to_string()))
}
