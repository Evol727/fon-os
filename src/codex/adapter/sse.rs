//! Responses event builders adapted from CC Switch's codex_responses_sse.rs.
//! Copyright (c) 2025 Jason Young · MIT · see docs/CC-Switch-MIT.md.
//! Validate a provider response before sending any executable items to Codex.
//! mOne stamps each event as it writes to a bounded synchronous buffer.
use super::{LIMIT, invalid};
use crate::Result;
use serde_json::{Value, json};
use std::io::Write;

pub(super) fn parse(raw: &[u8]) -> Result<Vec<Value>> {
    let text = std::str::from_utf8(raw)?
        .trim_start_matches('\u{feff}')
        .trim();
    if text.starts_with('{') {
        return Ok(vec![serde_json::from_str(text)?]);
    }
    let mut frames = Vec::new();
    let mut data = String::new();
    let mut done = false;
    for line in text.lines().chain(std::iter::once("")) {
        if let Some(s) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(s.strip_prefix(' ').unwrap_or(s));
        } else if line.is_empty() && !data.is_empty() {
            if done || frames.len() >= 65536 {
                return Err(invalid().into());
            }
            if data.trim() == "[DONE]" {
                done = true;
            } else {
                let frame: Value = serde_json::from_str(&data)?;
                if !frame.is_object() || !frame["error"].is_null() {
                    return Err(invalid().into());
                }
                frames.push(frame);
            }
            data.clear();
        }
    }
    if frames.is_empty() {
        return Err(invalid().into());
    }
    Ok(frames)
}

fn usage(frames: &[Value]) -> Option<Value> {
    let (mut input, mut output) = (None, None);
    for frame in frames {
        for usage in [&frame["usage"], &frame["message"]["usage"]] {
            input = usage["prompt_tokens"]
                .as_u64()
                .or_else(|| usage["input_tokens"].as_u64())
                .or(input);
            output = usage["completion_tokens"]
                .as_u64()
                .or_else(|| usage["output_tokens"].as_u64())
                .or(output);
        }
    }
    let (input, output) = (input?, output?);
    Some(
        json!({"input_tokens":input,"output_tokens":output,"total_tokens":input.checked_add(output)?}),
    )
}

pub(super) fn encode(
    model: &str,
    turn: usize,
    items: Vec<Value>,
    frames: &[Value],
) -> Result<Vec<u8>> {
    let mut stream = Events::default();
    let created_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let mut response = json!({"id":format!("resp_mone_{turn}"),"object":"response","model":model,
        "created_at":created_at,"status":"in_progress","output":[]});
    stream.response_created(&response)?;
    stream.response_in_progress(&response)?;
    for (index, item) in items.iter().enumerate() {
        let i = index as u32;
        let id = item["id"].as_str().ok_or_else(invalid)?;
        let mut pending = item.clone();
        pending["status"] = "in_progress".into();
        match item["type"].as_str() {
            Some("function_call") => {
                let args = item["arguments"].as_str().ok_or_else(invalid)?;
                pending["arguments"] = "".into();
                stream.output_item_added(i, &pending)?;
                stream.function_call_arguments_delta(i, id, args)?;
                stream.function_call_arguments_done(i, id, args)?;
            }
            Some("custom_tool_call") => {
                let args = item["input"].as_str().ok_or_else(invalid)?;
                pending["input"] = "".into();
                stream.output_item_added(i, &pending)?;
                stream.custom_tool_call_input_delta(i, id, args)?;
                stream.custom_tool_call_input_done(i, id, args)?;
            }
            Some("message") => {
                pending["content"] = json!([]);
                stream.output_item_added(i, &pending)?;
                for (part_index, part) in item["content"]
                    .as_array()
                    .ok_or_else(invalid)?
                    .iter()
                    .enumerate()
                {
                    let text = part["text"].as_str().ok_or_else(invalid)?;
                    for (name, field, value) in [
                        (
                            "response.content_part.added",
                            "part",
                            json!({"type":"output_text","text":"","annotations":[]}),
                        ),
                        ("response.output_text.delta", "delta", json!(text)),
                        ("response.output_text.done", "text", json!(text)),
                        ("response.content_part.done", "part", part.clone()),
                    ] {
                        stream.sse_event(
                            name,
                            json!({"type":name,"item_id":id,"output_index":i,
                            "content_index":part_index, (field):value}),
                        )?;
                    }
                }
            }
            _ => return Err(invalid().into()),
        }
        stream.output_item_done(i, item)?;
    }
    response["status"] = "completed".into();
    response["output"] = Value::Array(items);
    if let Some(tokens) = usage(frames) {
        response["usage"] = tokens;
    }
    stream.response_completed(&response)?;
    Ok(stream.bytes)
}

#[derive(Default)]
struct Events {
    bytes: Vec<u8>,
    seq: u64,
}

impl Events {
    fn sse_event(&mut self, event: &str, mut data: Value) -> Result<()> {
        data["sequence_number"] = self.seq.into();
        self.seq += 1;
        writeln!(self.bytes, "event: {event}")?;
        self.bytes.extend_from_slice(b"data: ");
        serde_json::to_writer(&mut self.bytes, &data)?;
        self.bytes.extend_from_slice(b"\n\n");
        if self.bytes.len() > LIMIT * 6 {
            return Err(invalid().into());
        }
        Ok(())
    }
    fn response_created(&mut self, response: &Value) -> Result<()> {
        self.sse_event(
            "response.created",
            json!({ "type": "response.created", "response": response }),
        )
    }

    fn response_in_progress(&mut self, response: &Value) -> Result<()> {
        self.sse_event(
            "response.in_progress",
            json!({ "type": "response.in_progress", "response": response }),
        )
    }

    fn response_completed(&mut self, response: &Value) -> Result<()> {
        self.sse_event(
            "response.completed",
            json!({ "type": "response.completed", "response": response }),
        )
    }

    fn output_item_added(&mut self, output_index: u32, item: &Value) -> Result<()> {
        self.sse_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": output_index,
                "item": item
            }),
        )
    }

    fn output_item_done(&mut self, output_index: u32, item: &Value) -> Result<()> {
        self.sse_event(
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "output_index": output_index,
                "item": item
            }),
        )
    }

    fn function_call_arguments_delta(
        &mut self,
        output_index: u32,
        item_id: &str,
        delta: &str,
    ) -> Result<()> {
        self.sse_event(
            "response.function_call_arguments.delta",
            json!({
                "type": "response.function_call_arguments.delta",
                "item_id": item_id,
                "output_index": output_index,
                "delta": delta
            }),
        )
    }

    fn function_call_arguments_done(
        &mut self,
        output_index: u32,
        item_id: &str,
        arguments: &str,
    ) -> Result<()> {
        self.sse_event(
            "response.function_call_arguments.done",
            json!({
                "type": "response.function_call_arguments.done",
                "item_id": item_id,
                "output_index": output_index,
                "arguments": arguments
            }),
        )
    }

    fn custom_tool_call_input_delta(
        &mut self,
        output_index: u32,
        item_id: &str,
        delta: &str,
    ) -> Result<()> {
        self.sse_event(
            "response.custom_tool_call_input.delta",
            json!({
                "type": "response.custom_tool_call_input.delta",
                "item_id": item_id,
                "output_index": output_index,
                "delta": delta
            }),
        )
    }

    fn custom_tool_call_input_done(
        &mut self,
        output_index: u32,
        item_id: &str,
        input: &str,
    ) -> Result<()> {
        self.sse_event(
            "response.custom_tool_call_input.done",
            json!({
                "type": "response.custom_tool_call_input.done",
                "item_id": item_id,
                "output_index": output_index,
                "input": input
            }),
        )
    }
}
