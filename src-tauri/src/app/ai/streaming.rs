//! Bounded SSE framing and protocol aggregation. No editor operations run here.
use super::{AiError, profiles::Protocol};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub struct StreamReply {
    protocol: Protocol,
    line: Vec<u8>,
    data: String,
    after_cr: bool,
    done: bool,
    value: Value,
    calls: BTreeMap<u64, Value>,
    reasoning: BTreeMap<u64, Value>,
    blocks: BTreeMap<u64, (Value, String, bool)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[test]
    fn token_limits_large_reasoning_and_text_do_not_fail_at_the_ui_preview_limit() {
        let mut stream=StreamReply::new(Protocol::Compatible);
        for _ in 0..512 {stream.feed(frame(chunk(json!({"reasoning_content":"r".repeat(1024)}),Value::Null)).as_bytes(),&|_|{}).unwrap();}
        assert_eq!(stream.thinking().len(),16384);
        let preview=RefCell::new(String::new());
        for _ in 0..40 {stream.feed(frame(chunk(json!({"content":"x".repeat(1024)}),Value::Null)).as_bytes(),&|text|*preview.borrow_mut()=text.into()).unwrap();}
        stream.feed(frame(chunk(json!({}),json!("stop"))).as_bytes(),&|_|{}).unwrap();
        stream.feed(b"data: [DONE]\n\n",&|_|{}).unwrap();
        let response=stream.finish().unwrap();
        assert_eq!(response["choices"][0]["message"]["reasoning_content"].as_str().unwrap().len(),512*1024);
        assert_eq!(response["choices"][0]["message"]["content"].as_str().unwrap().len(),40*1024);
        assert!(preview.borrow().len()<=16384);assert!(preview.borrow().contains("shortened for display"));
    }
    #[test]
    fn repeated_complete_tool_name_does_not_corrupt_arguments_stream() {
        let mut stream=StreamReply::new(Protocol::Compatible);
        stream.feed(frame(chunk(json!({"tool_calls":[{"index":0,"id":"speed","type":"function","function":{"name":"set_track_speed","arguments":"{"}}]}),Value::Null)).as_bytes(),&|_|{}).unwrap();
        stream.feed(frame(chunk(json!({"tool_calls":[{"index":0,"function":{"name":"set_track_speed","arguments":"\"track\":\"track-screen\",\"speed_milli\":3000}"}}]}),json!("stop"))).as_bytes(),&|_|{}).unwrap();
        stream.feed(b"data: [DONE]\n\n",&|_|{}).unwrap();
        let result=stream.finish().unwrap();
        assert_eq!(result["choices"][0]["message"]["tool_calls"][0]["function"]["name"],"set_track_speed");
    }

    fn frame(value: Value) -> String {
        format!("data: {value}\r\n\r\n")
    }
    fn chunk(delta: Value, finish: Value) -> Value {
        json!({"id":"test","model":"vendor/model","provider":"test-provider",
            "choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
    }

    #[test]
    fn fragmented_unicode_is_visible_before_terminal_and_accounting_is_retained() {
        let snapshots = RefCell::new(Vec::new());
        let sink = |text: &str| snapshots.borrow_mut().push(text.to_owned());
        let mut stream = StreamReply::new(Protocol::OpenRouter);
        let first = frame(chunk(
            json!({"role":"assistant","content":"**Hello 🌍"}),
            Value::Null,
        ));
        for byte in first.bytes() {
            stream.feed(&[byte], &sink).unwrap();
        }
        assert_eq!(snapshots.borrow().as_slice(), &["**Hello 🌍"]);
        stream.feed(b": heartbeat\r\n\r\n", &sink).unwrap();
        stream
            .feed(
                frame(chunk(json!({"content":"**"}), json!("stop"))).as_bytes(),
                &sink,
            )
            .unwrap();
        let mut accounting = chunk(json!({"content":""}), json!("stop"));
        accounting["usage"] = json!({"prompt_tokens":10,"completion_tokens":3});
        stream.feed(frame(accounting).as_bytes(), &sink).unwrap();
        stream.feed(b"data: [DONE]\r\n\r\n", &sink).unwrap();
        let value = stream.finish().unwrap();
        assert_eq!(value["choices"][0]["message"]["content"], "**Hello 🌍**");
        assert_eq!(value["usage"]["completion_tokens"], 3);
    }

    #[test]
    fn indexed_tools_and_opaque_reasoning_are_assembled_without_displaying_arguments() {
        let snapshots = RefCell::new(Vec::new());
        let sink = |text: &str| snapshots.borrow_mut().push(text.to_owned());
        let mut stream = StreamReply::new(Protocol::OpenRouter);
        let first = chunk(
            json!({"reasoning_details":[{"index":0,"type":"reasoning.encrypted","data":"opaque","format":"test"}],
            "tool_calls":[{"index":1,"id":"b","type":"function","function":{"name":"get_project","arguments":"{"}},
                {"index":0,"id":"a","type":"function","function":{"name":"get_tools","arguments":"{}"}}]}),
            Value::Null,
        );
        stream.feed(frame(first).as_bytes(), &sink).unwrap();
        let last = chunk(
            json!({"reasoning_details":[{"index":0,"data":"-signature"}],
            "tool_calls":[{"index":1,"function":{"arguments":"}"}}]}),
            json!("tool_calls"),
        );
        stream.feed(frame(last).as_bytes(), &sink).unwrap();
        stream.feed(b"data: [DONE]\n\n", &sink).unwrap();
        let value = stream.finish().unwrap();
        let message = &value["choices"][0]["message"];
        assert_eq!(message["tool_calls"][0]["id"], "a");
        assert_eq!(message["tool_calls"][1]["function"]["arguments"], "{}");
        assert_eq!(message["reasoning_details"][0]["data"], "opaque-signature");
        assert!(snapshots.borrow().is_empty());
    }

    #[test]
    fn incomplete_failed_oversized_and_changed_model_streams_cannot_complete() {
        let mut stream = StreamReply::new(Protocol::OpenAi);
        stream
            .feed(
                frame(chunk(json!({"content":"partial"}), Value::Null)).as_bytes(),
                &|_| {},
            )
            .unwrap();
        assert_eq!(stream.finish().unwrap_err(), AiError::IncompleteStream);
        let mut stream = StreamReply::new(Protocol::OpenAi);
        assert_eq!(
            stream
                .feed(
                    frame(json!({"error":{"message":"never surface provider details"}})).as_bytes(),
                    &|_| {}
                )
                .unwrap_err(),
            AiError::Connection
        );
        let mut stream = StreamReply::new(Protocol::Compatible);
        assert_eq!(
            stream
                .feed(
                    frame(chunk(json!({"content":"x".repeat(1024*1024+1)}), Value::Null)).as_bytes(),
                    &|_| {}
                )
                .unwrap_err(),
            AiError::TooLarge
        );
        let mut stream = StreamReply::new(Protocol::OpenAi);
        stream
            .feed(
                frame(chunk(json!({"content":"first"}), Value::Null)).as_bytes(),
                &|_| {},
            )
            .unwrap();
        let mut changed = chunk(json!({"content":"second"}), Value::Null);
        changed["model"] = json!("other/model");
        assert_eq!(
            stream.feed(frame(changed).as_bytes(), &|_| {}).unwrap_err(),
            AiError::Malformed
        );
    }

    #[test]
    fn multiline_sse_and_usage_only_chunk_are_supported() {
        let mut stream = StreamReply::new(Protocol::OpenAi);
        let data = chunk(json!({"content":"hello"}), json!("stop")).to_string();
        let comma = data.find(',').unwrap() + 1;
        let multiline = format!("data: {}\ndata: {}\n\n", &data[..comma], &data[comma..]);
        stream.feed(multiline.as_bytes(), &|_| {}).unwrap();
        stream
            .feed(
                frame(json!({"choices":[],"usage":{"completion_tokens":2}})).as_bytes(),
                &|_| {},
            )
            .unwrap();
        stream.feed(b"data: [DONE]\n\n", &|_| {}).unwrap();
        assert_eq!(stream.finish().unwrap()["usage"]["completion_tokens"], 2);
    }

    #[test]
    fn anthropic_retains_signatures_and_partial_tool_json_in_native_message() {
        let snapshots = RefCell::new(Vec::new());
        let sink = |text: &str| snapshots.borrow_mut().push(text.to_owned());
        let mut stream = StreamReply::new(Protocol::Anthropic);
        for event in [
            json!({"type":"message_start","message":{"id":"test","model":"claude-test","role":"assistant","content":[],"usage":{"input_tokens":4,"output_tokens":0}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"private"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"opaque-signature"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"call","name":"get_project","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{"}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"}"}}),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":12}}),
            json!({"type":"message_stop"}),
        ] {
            stream.feed(frame(event).as_bytes(), &sink).unwrap();
        }
        let value = stream.finish().unwrap();
        assert_eq!(value["content"][0]["signature"], "opaque-signature");
        assert_eq!(value["content"][2]["input"], json!({}));
        assert_eq!(value["usage"]["input_tokens"], 4);
        assert_eq!(value["usage"]["output_tokens"], 12);
        assert!(
            snapshots
                .borrow()
                .iter()
                .all(|text| text.is_empty() || text == "Hello")
        );
        let normalized = super::super::adapters::response(
            Protocol::Anthropic,
            value,
            "claude-test",
            "api.anthropic.com",
        )
        .unwrap();
        assert_eq!(normalized["choices"][0]["message"]["content"], "Hello");
    }
}

fn append(target: &mut Value, fragment: &Value) -> Result<(), AiError> {
    if fragment.is_null() {
        return Ok(());
    }
    let fragment = fragment.as_str().ok_or(AiError::Malformed)?;
    if target.is_null() {
        *target = json!("");
    }
    let text = target.as_str().ok_or(AiError::Malformed)?;
    if text.len().saturating_add(fragment.len()) > super::provider::MAX_BYTES {
        return Err(AiError::TooLarge);
    }
    let mut text = text.to_owned();
    text.push_str(fragment);
    *target = json!(text);
    Ok(())
}

fn fixed(target: &mut Value, fragment: &Value) -> Result<(), AiError> {
    if fragment.is_null() {
        return Ok(());
    }
    if !target.is_null() && *target != *fragment {
        return Err(AiError::Malformed);
    }
    *target = fragment.clone();
    Ok(())
}

impl StreamReply {
    pub fn thinking(&self) -> String {
        if self.protocol==Protocol::Anthropic {
            return super::provider::bounded_thinking(self.blocks.values()
                .filter(|(b,_,_)|b["type"]=="thinking")
                .filter_map(|(b,_,_)|b["thinking"].as_str()));
        }
        let text=super::provider::readable_thinking(&self.value["choices"][0]["message"]);
        if !text.is_empty() {return text;}
        super::provider::bounded_thinking(self.reasoning.values()
            .filter(|v|matches!(v["type"].as_str(),Some("reasoning.text"|"reasoning.summary")))
            .filter_map(|v|v["text"].as_str().or_else(||v["summary"].as_str())))
    }
    pub fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            line: Vec::new(),
            data: String::new(),
            after_cr: false,
            done: false,
            value: if protocol == Protocol::Anthropic {
                Value::Null
            } else {
                json!({"choices":[{"index":0,"finish_reason":null,"message":{"role":"assistant","content":""}}]})
            },
            calls: BTreeMap::new(),
            reasoning: BTreeMap::new(),
            blocks: BTreeMap::new(),
        }
    }

    pub fn feed(&mut self, bytes: &[u8], text: &dyn Fn(&str)) -> Result<(), AiError> {
        for &byte in bytes {
            if byte == b'\n' && self.after_cr {
                self.after_cr = false;
                continue;
            }
            self.after_cr = byte == b'\r';
            if matches!(byte, b'\r' | b'\n') {
                self.line(text)?;
            } else {
                if self.line.len() >= 1024 * 1024 {
                    return Err(AiError::TooLarge);
                }
                self.line.push(byte);
            }
        }
        Ok(())
    }

    fn line(&mut self, text: &dyn Fn(&str)) -> Result<(), AiError> {
        let bytes = std::mem::take(&mut self.line);
        let line = std::str::from_utf8(&bytes).map_err(|_| AiError::Malformed)?;
        if line.is_empty() {
            if !self.data.is_empty() {
                let data = std::mem::take(&mut self.data);
                self.event(data.trim_end_matches('\n'), text)?;
            }
        } else if let Some(data) = line.strip_prefix("data:") {
            let data = data.strip_prefix(' ').unwrap_or(data);
            if self.data.len().saturating_add(data.len()) > 1024 * 1024 {
                return Err(AiError::TooLarge);
            }
            self.data.push_str(data);
            self.data.push('\n');
        }
        // event, id, retry and heartbeat comment fields do not contain data.
        Ok(())
    }

    fn event(&mut self, data: &str, text: &dyn Fn(&str)) -> Result<(), AiError> {
        if self.done {
            return Err(AiError::Malformed);
        }
        if data == "[DONE]" && self.protocol != Protocol::Anthropic {
            self.done = true;
            return Ok(());
        }
        let event: Value = serde_json::from_str(data).map_err(|_| AiError::Malformed)?;
        if event.get("error").is_some() || event["type"] == "error" {
            return Err(AiError::Connection);
        }
        if self.protocol == Protocol::Anthropic {
            self.anthropic(event, text)
        } else {
            self.openai(event, text)
        }
    }

    fn openai(&mut self, event: Value, text: &dyn Fn(&str)) -> Result<(), AiError> {
        for key in ["id", "model", "provider"] {
            fixed(&mut self.value[key], &event[key])?;
        }
        if !event["usage"].is_null() {
            self.value["usage"] = event["usage"].clone();
        }
        let choices = event["choices"].as_array().ok_or(AiError::Malformed)?;
        if choices.len() > 1 {
            return Err(AiError::Malformed);
        }
        let Some(choice) = choices.first() else {
            return Ok(());
        };
        if choice["index"].as_u64() != Some(0) {
            return Err(AiError::Malformed);
        }
        let result = &mut self.value["choices"][0];
        fixed(&mut result["finish_reason"], &choice["finish_reason"])?;
        let delta = &choice["delta"];
        if !delta.is_object() {
            return Err(AiError::Malformed);
        }
        if !delta["role"].is_null() && delta["role"] != "assistant" {
            return Err(AiError::Malformed);
        }
        let message = &mut result["message"];
        for key in ["content", "refusal", "reasoning", "reasoning_content"] {
            append(&mut message[key], &delta[key])?;
        }
        if let Some(details) = delta["reasoning_details"].as_array() {
            for detail in details {
                let index = detail["index"].as_u64().ok_or(AiError::Malformed)?;
                if index >= 1024 {
                    return Err(AiError::TooLarge);
                }
                let target = self
                    .reasoning
                    .entry(index)
                    .or_insert_with(|| json!({"index":index}));
                for (key, value) in detail.as_object().ok_or(AiError::Malformed)? {
                    if matches!(key.as_str(), "text" | "summary" | "data") {
                        append(&mut target[key], value)?;
                    } else {
                        fixed(&mut target[key], value)?;
                    }
                }
            }
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for call in calls {
                let index = call["index"].as_u64().ok_or(AiError::Malformed)?;
                if index >= 32 {
                    return Err(AiError::Budget);
                }
                let target = self
                    .calls
                    .entry(index)
                    .or_insert_with(|| json!({"function":{}}));
                for key in ["id", "type"] {
                    fixed(&mut target[key], &call[key])?;
                }
                for key in ["name", "arguments"] {
                    // Compatible providers may repeat the full function name
                    // on argument-only chunks. Do not manufacture a doubled
                    // name; genuinely fragmented names still concatenate.
                    if key=="name" && target["function"][key]==call["function"][key] {continue;}
                    append(&mut target["function"][key], &call["function"][key])?;
                }
            }
        }
        // Answer sink never includes reasoning, refusal or tool arguments.
        if !delta["content"].is_null() {
            text(&super::provider::bounded_reply(message["content"].as_str().unwrap_or("")));
        }
        Ok(())
    }

    fn anthropic(&mut self, event: Value, text: &dyn Fn(&str)) -> Result<(), AiError> {
        match event["type"].as_str().ok_or(AiError::Malformed)? {
            "ping" => {}
            "message_start" => {
                if !self.value.is_null() {
                    return Err(AiError::Malformed);
                }
                self.value = event["message"].clone();
                if !self.value.is_object() || self.value["role"] != "assistant" {
                    return Err(AiError::Malformed);
                }
            }
            "content_block_start" => {
                if self.value.is_null() {
                    return Err(AiError::Malformed);
                }
                let index = event["index"].as_u64().ok_or(AiError::Malformed)?;
                if index >= 1024 || self.blocks.contains_key(&index) {
                    return Err(AiError::Malformed);
                }
                let block = event["content_block"].clone();
                if !matches!(
                    block["type"].as_str(),
                    Some("text" | "tool_use" | "thinking" | "redacted_thinking")
                ) {
                    return Err(AiError::Malformed);
                }
                self.blocks.insert(index, (block, String::new(), false));
            }
            "content_block_delta" => {
                let index = event["index"].as_u64().ok_or(AiError::Malformed)?;
                let (block, input, stopped) =
                    self.blocks.get_mut(&index).ok_or(AiError::Malformed)?;
                if *stopped {
                    return Err(AiError::Malformed);
                }
                let delta = &event["delta"];
                match (block["type"].as_str(), delta["type"].as_str()) {
                    (Some("text"), Some("text_delta")) => {
                        append(&mut block["text"], &delta["text"])?
                    }
                    (Some("tool_use"), Some("input_json_delta")) => {
                        input.push_str(delta["partial_json"].as_str().ok_or(AiError::Malformed)?);
                        if input.len() > 512 * 1024 {
                            return Err(AiError::TooLarge);
                        }
                    }
                    (Some("thinking"), Some("thinking_delta")) => {
                        append(&mut block["thinking"], &delta["thinking"])?
                    }
                    (Some("thinking"), Some("signature_delta")) => {
                        append(&mut block["signature"], &delta["signature"])?
                    }
                    _ => return Err(AiError::Malformed),
                }
                let visible = self
                    .blocks
                    .values()
                    .filter(|(b, _, _)| b["type"] == "text")
                    .filter_map(|(b, _, _)| b["text"].as_str())
                    .collect::<String>();
                text(&super::provider::bounded_reply(&visible));
            }
            "content_block_stop" => {
                let index = event["index"].as_u64().ok_or(AiError::Malformed)?;
                let (block, input, stopped) =
                    self.blocks.get_mut(&index).ok_or(AiError::Malformed)?;
                if *stopped {
                    return Err(AiError::Malformed);
                }
                if block["type"] == "tool_use" && !input.is_empty() {
                    block["input"] = serde_json::from_str(input).map_err(|_| AiError::Malformed)?;
                }
                *stopped = true;
            }
            "message_delta" => {
                if self.value.is_null() {
                    return Err(AiError::Malformed);
                }
                for (key, value) in event["delta"].as_object().ok_or(AiError::Malformed)? {
                    self.value[key] = value.clone();
                }
                if let Some(usage) = event["usage"].as_object() {
                    for (key, value) in usage {
                        self.value["usage"][key] = value.clone();
                    }
                }
            }
            "message_stop" => {
                if self.value.is_null() || self.blocks.values().any(|(_, _, stopped)| !stopped) {
                    return Err(AiError::Malformed);
                }
                self.done = true;
            }
            _ => return Err(AiError::Malformed),
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Value, AiError> {
        if !self.done || !self.data.is_empty() || !self.line.is_empty() {
            return Err(AiError::IncompleteStream);
        }
        if self.protocol == Protocol::Anthropic {
            self.value["content"] = json!(
                self.blocks
                    .into_values()
                    .map(|(b, _, _)| b)
                    .collect::<Vec<_>>()
            );
        } else {
            if self.value["choices"][0]["finish_reason"].is_null() {
                return Err(AiError::IncompleteStream);
            }
            let message = &mut self.value["choices"][0]["message"];
            if !self.calls.is_empty() {
                message["tool_calls"] = json!(self.calls.into_values().collect::<Vec<_>>());
            }
            if !self.reasoning.is_empty() {
                message["reasoning_details"] =
                    json!(self.reasoning.into_values().collect::<Vec<_>>());
            }
        }
        Ok(self.value)
    }
}
