//! Chat Completions adapter. Derived from CC Switch, Copyright (c) 2025
//! Jason Young, MIT license. See chat/upstream.rs and docs/CC-Switch-MIT.md.
//! Adapted transform_codex_chat.rs and streaming_codex_chat.rs to the
//! one-turn bridge. Validate the complete reply before exposing any call.
#[cfg(test)]
mod tests;
mod upstream;

use crate::{Result, tr};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use upstream::*;

fn invalid() -> &'static str {
    tr(
        "Invalid Chat Completions data or tool call.",
        "Chat Completions 数据或工具调用无效。",
    )
}

fn incomplete() -> &'static str {
    tr(
        "Incomplete Chat Completions response.",
        "Chat Completions 回复不完整。",
    )
}

fn required(v: &Value) -> Result<&str> {
    Ok(v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(invalid)?)
}

struct Tool<'a> {
    source: &'a Value,
    namespace: Option<&'a str>,
    name: String,
    chat_name: String,
}

impl Tool<'_> {
    fn custom(&self) -> bool {
        self.source["type"] == "custom"
    }

    fn definition(&self) -> Value {
        if self.custom() {
            return build_custom_chat_tool(self.source, &self.chat_name);
        }
        let tool = self.source.get("function").unwrap_or(self.source);
        let mut function = json!({
            "name": self.chat_name,
            "parameters": normalize_function_parameters(tool.get("parameters"))
        });
        if let Some(description) = tool["description"].as_str() {
            function["description"] = json!(description);
        }
        json!({"type":"function","function":function})
    }
}

// Retain the original name and namespace for the return path. In particular
// Codex custom tools must not be sent back as ordinary function_call items.
#[derive(Default)]
struct Tools<'a>(Vec<Tool<'a>>);

impl<'a> Tools<'a> {
    fn from(body: &'a Value) -> Result<Self> {
        let mut result = Self::default();
        let mut declared = HashSet::new();
        let mut taken = HashSet::new();
        let mut add = |tool: &'a Value, ns: Option<&'a str>| -> Result<()> {
            if !matches!(tool["type"].as_str(), Some("function" | "custom")) {
                return Ok(());
            }
            let name = responses_tool_name(tool).ok_or_else(invalid)?;
            if !declared.insert((ns, name.clone())) {
                return Err(invalid().into());
            }
            let raw = ns.map_or_else(|| name.clone(), |ns| format!("{ns}__{name}"));
            let mut chat_name = sanitize_chat_tool_prefix(&raw, CHAT_TOOL_NAME_MAX_LEN);
            if chat_name != raw || taken.contains(&chat_name) {
                let id = format!("{:x}", Sha256::digest(serde_json::to_vec(&(ns, &name))?));
                chat_name.truncate(CHAT_TOOL_NAME_MAX_LEN - 14);
                chat_name.push_str("__");
                chat_name.push_str(&id[..12]);
            }
            if !taken.insert(chat_name.clone()) {
                return Err(invalid().into());
            }
            result.0.push(Tool {
                source: tool,
                name,
                namespace: ns,
                chat_name,
            });
            Ok(())
        };
        for tool in body["tools"].as_array().into_iter().flatten() {
            if tool["type"] == "namespace" {
                let ns = required(&tool["name"])?;
                let children = tool
                    .get("tools")
                    .or_else(|| tool.get("children"))
                    .and_then(Value::as_array)
                    .ok_or_else(invalid)?;
                for child in children {
                    add(child, Some(ns))?;
                }
            } else {
                add(tool, tool["namespace"].as_str())?;
            }
        }
        Ok(result)
    }

    fn named(&self, item: &Value) -> Result<&Tool<'a>> {
        let name = required(&item["name"])?;
        let ns = item["namespace"].as_str();
        let t = self
            .0
            .iter()
            .find(|t| t.name == name && t.namespace == ns)
            .or_else(|| {
                self.0.iter().find(|t| {
                    t.name == name
                        && matches!(
                            (ns, t.namespace),
                            (None, Some("functions")) | (Some("functions"), None)
                        )
                })
            });
        Ok(t.ok_or_else(invalid)?)
    }

    fn resolve(&self, name: &str) -> Result<&Tool<'a>> {
        let t = self.0.iter().find(|t| t.chat_name == name).or_else(|| {
            self.0
                .iter()
                .find(|t| t.namespace == Some("functions") && t.name == name)
        });
        Ok(t.ok_or_else(invalid)?)
    }
}

fn content(value: &Value) -> Result<Value> {
    if value.is_string() {
        return Ok(value.clone());
    }
    let mut parts = Vec::new();
    let mut has_image = false;
    for part in value.as_array().ok_or_else(invalid)? {
        match part["type"].as_str() {
            Some("input_text" | "output_text" | "text") => {
                parts
                    .push(json!({"type":"text","text":part["text"].as_str().ok_or_else(invalid)?}));
            }
            Some("input_image") => {
                let mut image = json!({"url":required(&part["image_url"])?});
                if let Some(detail) = part["detail"].as_str() {
                    image["detail"] = json!(detail);
                }
                parts.push(json!({"type":"image_url","image_url":image}));
                has_image = true;
            }
            _ => return Err(invalid().into()),
        }
    }
    if has_image {
        Ok(Value::Array(parts))
    } else {
        Ok(Value::String(
            parts
                .iter()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ))
    }
}

fn arguments(v: &Value) -> Result<String> {
    if v.is_object() {
        return Ok(v.to_string());
    }
    let text = required(v)?;
    if !serde_json::from_str::<Value>(text).is_ok_and(|v| v.is_object()) {
        return Err(invalid().into());
    }
    Ok(text.to_owned())
}

fn messages(body: &Value, tools: &Tools<'_>) -> Result<Vec<Value>> {
    let mut system = Vec::new();
    if let Some(s) = body["instructions"].as_str().filter(|s| !s.is_empty()) {
        system.push(s.to_owned());
    }
    let mut messages = Vec::new();
    let mut pending = Vec::new();
    let mut calls = HashSet::new();
    let mut delayed = Vec::new();
    let mut reasoning = None;
    if let Some(text) = body["input"].as_str() {
        messages.push(json!({"role":"user","content":text}));
    }
    for item in body["input"].as_array().into_iter().flatten() {
        match item["type"].as_str().unwrap_or("message") {
            "reasoning" => {
                if let Some(text) = extract_reasoning_field_text(item) {
                    reasoning = Some(text);
                }
            }
            "message" => {
                let role = responses_role_to_chat_role(required(&item["role"])?);
                let text = content(&item["content"])?;
                if role == "system" {
                    system.push(text.as_str().ok_or_else(invalid)?.to_owned());
                    continue;
                }
                let mut msg = json!({"role":role,"content":text});
                if role == "assistant" {
                    if let Some(s) = extract_reasoning_field_text(item).or_else(|| reasoning.take())
                    {
                        msg["reasoning_content"] = json!(s);
                    }
                } else if calls.is_empty() {
                    reasoning = None;
                }
                // Keep tool results adjacent to their calls even if Codex added
                // a user reminder between the call and the tool's output.
                if calls.is_empty() {
                    messages.push(msg);
                } else {
                    delayed.push(msg);
                }
            }
            "function_call" | "custom_tool_call" => {
                let tool = tools.named(item)?;
                let id = required(&item["call_id"])?;
                if tool.custom() != (item["type"] == "custom_tool_call") || !calls.insert(id) {
                    return Err(invalid().into());
                }
                let args = if tool.custom() {
                    json!({"input":item["input"].as_str().ok_or_else(invalid)?}).to_string()
                } else {
                    arguments(&item["arguments"])?
                };
                pending.push(json!({"id":id,"type":"function","function":{"name":tool.chat_name,"arguments":args}}));
                if let Some(text) = extract_reasoning_field_text(item) {
                    reasoning = Some(text);
                }
            }
            "function_call_output" | "custom_tool_call_output" => {
                let id = required(&item["call_id"])?;
                if !calls.remove(id) {
                    return Err(invalid().into());
                }
                if !pending.is_empty() {
                    // Codex may report the commentary and tool calls of a
                    // single model response as separate items. Reunite them
                    // for providers that require one contiguous assistant turn.
                    if !messages
                        .last()
                        .is_some_and(|m| m["role"] == "assistant" && m["tool_calls"].is_null())
                    {
                        messages.push(json!({"role":"assistant","content":null}));
                    }
                    let assistant = messages.last_mut().ok_or_else(invalid)?;
                    assistant["tool_calls"] = Value::Array(std::mem::take(&mut pending));
                    if let Some(s) = reasoning.take() {
                        assistant["reasoning_content"] = json!(s);
                    }
                }
                messages.push(
                    json!({"role":"tool","tool_call_id":id,"content":content(&item["output"])?}),
                );
                if calls.is_empty() {
                    messages.append(&mut delayed);
                }
            }
            _ => return Err(invalid().into()),
        }
    }
    if !calls.is_empty() || messages.is_empty() {
        return Err(invalid().into());
    }
    if !system.is_empty() {
        messages.insert(0, json!({"role":"system","content":system.join("\n\n")}));
    }
    Ok(messages)
}

pub(super) fn request(body: &Value) -> Result<Value> {
    let tools = Tools::from(body)?;
    let mut out = json!({"model":required(&body["model"])?,"stream":true});
    out["messages"] = Value::Array(messages(body, &tools)?);
    for key in ["temperature", "top_p"] {
        if body[key].is_number() {
            out[key] = body[key].clone();
        }
    }
    if let Some(n) = body["max_output_tokens"].as_u64() {
        out["max_tokens"] = json!(n);
    }
    if !tools.0.is_empty() {
        out["tools"] = Value::Array(tools.0.iter().map(Tool::definition).collect());
        if let Some(choice) = body.get("tool_choice") {
            out["tool_choice"] = if choice.is_string() {
                choice.clone()
            } else {
                json!({"type":"function","function":{"name":tools.named(choice)?.chat_name}})
            };
        }
    }
    Ok(out)
}

// CC Switch streaming_codex_chat.rs, adapted to a bounded, buffered reply.
// Track parallel calls by index across deltas, never execute partial arguments.
#[derive(Default)]
struct ToolCallState {
    call_id: String,
    name: String,
    arguments: String,
}

fn push_tool_call_delta(tools: &mut BTreeMap<u64, ToolCallState>, delta: &Value) -> Result<()> {
    if delta
        .get("type")
        .is_some_and(|kind| !kind.is_null() && kind != "function")
    {
        return Err(invalid().into());
    }
    let id = delta["id"].as_str().filter(|s| !s.is_empty());
    let index = if let Some(index) = delta["index"].as_u64() {
        index
    } else if let Some(id) = id {
        tools
            .iter()
            .find(|(_, v)| v.call_id == id)
            .map(|(&k, _)| k)
            .or_else(|| {
                tools
                    .keys()
                    .next_back()
                    .copied()
                    .unwrap_or(0)
                    .checked_add(1)
            })
            .ok_or_else(invalid)?
    } else if tools.len() == 1 {
        *tools.keys().next().ok_or_else(invalid)?
    } else {
        return Err(invalid().into());
    };
    let state = tools.entry(index).or_default();
    if let Some(id) = id {
        if !state.call_id.is_empty() && state.call_id != id {
            return Err(invalid().into());
        }
        state.call_id = id.to_owned();
    }
    if let Some(name) = delta["function"]["name"].as_str() {
        if state.name != name {
            state.name.push_str(name);
        }
    }
    if let Some(args) = delta["function"].get("arguments") {
        if let Some(s) = args.as_str() {
            state.arguments.push_str(s);
        } else if args.is_object() {
            state.arguments.push_str(&args.to_string());
        } else if !args.is_null() {
            return Err(invalid().into());
        }
    }
    Ok(())
}

pub(super) fn response(body: &Value, frames: &[Value]) -> Result<Vec<Value>> {
    let mut finish = None;
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut calls = BTreeMap::new();
    for frame in frames {
        if !frame["error"].is_null() {
            return Err(invalid().into());
        }
        let choices = frame["choices"].as_array().ok_or_else(invalid)?;
        let Some(choice) = choices.first() else {
            continue;
        };
        if finish.is_some() || choices.len() != 1 {
            return Err(invalid().into());
        }
        if let Some(delta) = choice.get("delta").or_else(|| choice.get("message")) {
            if let Some(s) = extract_reasoning_field_text(delta) {
                reasoning.push_str(&s);
            }
            for segment in chat_content_segments(&delta["content"]) {
                match segment {
                    ChatContentSegment::Thinking(s) => reasoning.push_str(&s),
                    ChatContentSegment::Text(s) => text.push_str(&s),
                }
            }
            if let Some(s) = delta["refusal"].as_str() {
                text.push_str(s);
            }
            if !delta["tool_calls"].is_null() {
                for call in delta["tool_calls"].as_array().ok_or_else(invalid)? {
                    push_tool_call_delta(&mut calls, call)?;
                }
            }
        }
        finish = choice["finish_reason"].as_str();
    }
    if !matches!(finish, Some("stop" | "tool_calls"))
        || (finish == Some("tool_calls") && calls.is_empty())
    {
        return Err(incomplete().into());
    }
    if let Some((think, answer)) = split_leading_think_block(&text) {
        reasoning.push_str(&think);
        text = answer;
    } else if strip_leading_think_open_tag(&text).is_some() {
        return Err(incomplete().into());
    }
    let mut items = Vec::new();
    if !text.trim().is_empty() {
        let id = format!("msg_{}", body["input"].as_array().map_or(0, Vec::len));
        let mut message = json!({"id":id,"type":"message","role":"assistant","status":"completed",
            "content":[{"type":"output_text","text":text,"annotations":[]}]});
        if !calls.is_empty() {
            message["phase"] = json!("commentary");
        }
        items.push(message);
    }
    let tools = Tools::from(body)?;
    let mut ids = HashSet::new();
    for state in calls.into_values() {
        let spec = tools.resolve(&state.name)?;
        let id = state.call_id;
        if id.trim().is_empty() || !ids.insert(id.clone()) {
            return Err(invalid().into());
        }
        let args = serde_json::from_str::<Value>(&state.arguments).map_err(|_| invalid())?;
        if !args.is_object() {
            return Err(invalid().into());
        }
        let mut call = json!({"status":"completed","call_id":id,"name":spec.name});
        if let Some(ns) = spec.namespace {
            call["namespace"] = json!(ns);
        }
        if spec.custom() {
            call["id"] = json!(format!("ctc_{id}"));
            call["type"] = json!("custom_tool_call");
            call["input"] = json!(args["input"].as_str().ok_or_else(invalid)?);
        } else {
            call["id"] = json!(format!("fc_{id}"));
            call["type"] = json!("function_call");
            call["arguments"] = Value::String(state.arguments);
        }
        // The host consumes this once for tool follow-up in the same turn.
        if !reasoning.is_empty() {
            call["reasoning_content"] = Value::String(std::mem::take(&mut reasoning));
        }
        items.push(call);
    }
    if items.is_empty() {
        return Err(incomplete().into());
    }
    Ok(items)
}
