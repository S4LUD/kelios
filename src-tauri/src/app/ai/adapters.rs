//! Protocol translation only. Tool validation and permission checks stay native.
use super::{AiError, profiles::Protocol};
use serde_json::{Value, json};

fn claude_user_content(content: &Value) -> Result<Value, AiError> {
    if let Some(text) = content.as_str() {
        return Ok(json!([{"type":"text","text":text}]));
    }
    let parts = content.as_array().ok_or(AiError::Malformed)?;
    if parts.len() > 17 {
        return Err(AiError::TooLarge);
    }
    let mut blocks = Vec::new();
    for part in parts {
        match part["type"].as_str() {
            Some("text") => blocks.push(
                json!({"type":"text","text":part["text"].as_str().ok_or(AiError::Malformed)?}),
            ),
            Some("image_url") => {
                let url=part["image_url"]["url"].as_str().ok_or(AiError::Malformed)?;
                let (mime,data)=if let Some(data)=url.strip_prefix("data:image/jpeg;base64,"){("image/jpeg",data)}
                    else if let Some(data)=url.strip_prefix("data:image/png;base64,"){("image/png",data)}else{return Err(AiError::Malformed);};
                if data.is_empty()||data.len()>1_400_000 {return Err(AiError::Malformed);}
                blocks.push(json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}));
            }
            _ => return Err(AiError::Malformed),
        }
    }
    Ok(json!(blocks))
}

pub fn request(protocol: Protocol, body: &Value) -> Result<Value, AiError> {
    let mut body = body.clone();
    if protocol == Protocol::OpenRouter {
        // Standard routing means OpenRouter's defaults, like a plain client.
        if body["provider"].as_object().is_some_and(|p| p.is_empty()) {
            body.as_object_mut()
                .ok_or(AiError::Malformed)?
                .remove("provider");
        }
        return Ok(body);
    }
    let object = body.as_object_mut().ok_or(AiError::Malformed)?;
    object.remove("provider");
    let effort = object.remove("reasoning").and_then(|reasoning|
        reasoning["effort"].as_str().filter(|effort| matches!(*effort, "none" | "low" | "medium" | "high")).map(str::to_owned));
    if protocol != Protocol::Anthropic {
        if let Some(effort) = &effort {
            object.insert("reasoning_effort".into(), json!(effort));
        }
    }
    if protocol == Protocol::OpenAi {
        if let Some(tokens) = object.remove("max_tokens") {
            object.insert("max_completion_tokens".into(), tokens);
        }
        if let Some(messages) = object.get_mut("messages").and_then(Value::as_array_mut) {
            for message in messages {
                if message["role"] == "assistant" {
                    if let Some(message) = message.as_object_mut() {
                        message.retain(|key, _| {
                            matches!(key.as_str(), "role" | "content" | "tool_calls" | "refusal")
                        });
                    }
                }
            }
        }
    }
    if protocol != Protocol::Anthropic {
        return Ok(body);
    }
    let mut system = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    for message in body["messages"].as_array().ok_or(AiError::Malformed)? {
        let (role, content) = match message["role"].as_str() {
            Some("system") => {
                system.push(message["content"].clone());
                continue;
            }
            Some("user") => ("user", claude_user_content(&message["content"])?),
            Some("tool") => (
                "user",
                json!([{"type":"tool_result","tool_use_id":message["tool_call_id"],"content":message["content"]}]),
            ),
            Some("assistant") => {
                let content = if let Some(original) = message.get("_kelios_anthropic_content") {
                    original.clone()
                } else {
                    let mut blocks = Vec::new();
                    if let Some(text) = message["content"].as_str().filter(|s| !s.is_empty()) {
                        blocks.push(json!({"type":"text","text":text}));
                    }
                    if let Some(calls) = message["tool_calls"].as_array() {
                        for call in calls {
                            let input: Value = serde_json::from_str(
                                call["function"]["arguments"]
                                    .as_str()
                                    .ok_or(AiError::Malformed)?,
                            )
                            .map_err(|_| AiError::Malformed)?;
                            blocks.push(json!({"type":"tool_use","id":call["id"],"name":call["function"]["name"],"input":input}));
                        }
                    }
                    json!(blocks)
                };
                ("assistant", content)
            }
            _ => return Err(AiError::Malformed),
        };
        // Parallel tool results belong in one immediately following user turn.
        if let Some(last) = messages.last_mut().filter(|m| m["role"] == role) {
            last["content"]
                .as_array_mut()
                .ok_or(AiError::Malformed)?
                .extend(
                    content
                        .as_array()
                        .ok_or(AiError::Malformed)?
                        .iter()
                        .cloned(),
                );
        } else {
            messages.push(json!({"role":role,"content":content}));
        }
    }
    let mut result = json!({"model":body["model"],"messages":messages,"max_tokens":body["max_tokens"],"stream":body["stream"].as_bool().unwrap_or(false)});
    if let Some(effort) = effort {
        if effort=="none" {
            result["thinking"]=json!({"type":"disabled"});
        }else {
            result["thinking"]=json!({"type":"adaptive"});
            result["output_config"] = json!({"effort":effort});
        }
    }
    if !system.is_empty() {
        result["system"] = json!(
            system
                .into_iter()
                .map(|text| json!({"type":"text","text":text}))
                .collect::<Vec<_>>()
        );
    }
    if let Some(tools) = body["tools"].as_array() {
        result["tools"] = json!(tools.iter().map(|tool|json!({"name":tool["function"]["name"],"description":tool["function"]["description"],"input_schema":tool["function"]["parameters"]})).collect::<Vec<_>>());
        result["tool_choice"] = match body["tool_choice"].as_str() {
            Some("none") => json!({"type":"none"}),
            Some("auto") => json!({"type":"auto"}),
            _ => json!({"type":"tool","name":body["tool_choice"]["function"]["name"]}),
        };
    }
    Ok(result)
}

pub fn response(
    protocol: Protocol,
    mut value: Value,
    requested_model: &str,
    host: &str,
) -> Result<Value, AiError> {
    if protocol == Protocol::OpenRouter {
        return Ok(value);
    }
    let actual = value["model"].as_str().ok_or(AiError::Malformed)?;
    // Direct APIs can resolve an explicitly selected alias to its dated snapshot.
    if actual != requested_model
        && !(matches!(protocol, Protocol::OpenAi | Protocol::Anthropic)
            && actual
                .strip_prefix(
                    requested_model
                        .strip_suffix("-latest")
                        .unwrap_or(requested_model),
                )
                .is_some_and(|suffix| {
                    suffix.starts_with('-')
                        && suffix.len() > 1
                        && suffix[1..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
                }))
    {
        return Err(AiError::UnsupportedModel);
    }
    if protocol == Protocol::Anthropic {
        let content = value["content"].as_array().ok_or(AiError::Malformed)?;
        let mut text = String::new();
        let mut calls = Vec::new();
        for block in content {
            match block["type"].as_str() {
                Some("text") => text.push_str(block["text"].as_str().ok_or(AiError::Malformed)?),
                Some("tool_use") => calls.push(json!({"id":block["id"],"type":"function","function":{"name":block["name"],"arguments":block["input"].to_string()}})),
                Some("thinking" | "redacted_thinking") => {},
                _ => return Err(AiError::Malformed),
            }
        }
        let finish = match value["stop_reason"].as_str() {
            Some("tool_use") => "tool_calls",
            Some("end_turn" | "stop_sequence") => "stop",
            Some("max_tokens") => "length",
            _ => return Err(AiError::Refused),
        };
        let mut message =
            json!({"role":"assistant","content":text,"_kelios_anthropic_content":content});
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        return Ok(
            json!({"model":requested_model,"provider":host,"choices":[{"finish_reason":finish,"message":message}],"usage":{"prompt_tokens":value["usage"]["input_tokens"],"completion_tokens":value["usage"]["output_tokens"]}}),
        );
    }
    value["model"] = json!(requested_model);
    value["provider"] = json!(host);
    Ok(value)
}

#[cfg(test)]
mod tests {
    #[test]
    fn approved_image_wire_formats_preserve_data_without_remote_fetches() {
        let parts=serde_json::json!([{"type":"text","text":"approved frame"},{"type":"image_url","image_url":{"url":"data:image/jpeg;base64,/9j/2Q=="}}]);
        let value=super::claude_user_content(&parts).unwrap();
        assert_eq!(value[1]["source"]["media_type"],"image/jpeg");
        assert_eq!(value[1]["source"]["data"],"/9j/2Q==");
        assert!(super::claude_user_content(&serde_json::json!([{"type":"image_url","image_url":{"url":"https://example.com/private.jpg"}}])).is_err());
    }
    use super::*;
    #[test]
    fn standard_openrouter_omits_routing_overrides_but_keeps_tools() {
        let source = json!({"model":"vendor/model:free","provider":{},"tools":[{"type":"function"}],"tool_choice":"auto"});
        let result = request(Protocol::OpenRouter, &source).unwrap();
        assert!(result.get("provider").is_none());
        assert_eq!(result["tool_choice"], "auto");
        assert_eq!(result["tools"], source["tools"]);
        let strict = request(
            Protocol::OpenRouter,
            &json!({"provider":{"zdr":true,"require_parameters":true}}),
        )
        .unwrap();
        assert_eq!(strict["provider"]["zdr"], true);
    }
    #[test]
    fn eight_labelled_images_preserve_order_and_png_or_jpeg_format() {
        let mut parts=Vec::new();
        for index in 0..8 {parts.push(json!({"type":"text","text":format!("frame {index}")}));parts.push(json!({"type":"image_url","image_url":{"url":if index%2==0 {"data:image/png;base64,iVBORw0KGgo="}else{"data:image/jpeg;base64,/9j/2Q=="}}}));}
        let body=json!({"messages":[{"role":"user","content":parts}],"max_tokens":4096});
        let adapted=request(Protocol::Anthropic,&body).unwrap();
        let content=adapted["messages"][0]["content"].as_array().unwrap();assert_eq!(content.len(),16);
        for index in 0..8 {assert_eq!(content[index*2]["text"],format!("frame {index}"));assert_eq!(content[index*2+1]["source"]["media_type"],if index%2==0 {"image/png"}else{"image/jpeg"});}
        let mut remote=body;remote["messages"][0]["content"][1]["image_url"]["url"]=json!("https://example.invalid/image.png");assert!(request(Protocol::Anthropic,&remote).is_err());
    }
    #[test]
    fn direct_openai_omits_router_fields_and_uses_completion_budget() {
        let body = request(
            Protocol::OpenAi,
            &json!({"max_tokens":4096,"provider":{"zdr":true},"reasoning":{},"messages":[]}),
        )
        .unwrap();
        assert_eq!(body["max_completion_tokens"], 4096);
        assert!(body.get("provider").is_none());
        assert!(body.get("max_tokens").is_none());
    }
    #[test]
    fn anthropic_round_trip_preserves_opaque_blocks_and_parallel_results() {
        let source = json!({"model":"claude-test","stop_reason":"tool_use","content":[{"type":"thinking","thinking":"private","signature":"opaque"},{"type":"tool_use","id":"a","name":"test","input":{"x":1}}],"usage":{"input_tokens":3,"output_tokens":5}});
        let normalized = response(
            Protocol::Anthropic,
            source.clone(),
            "claude-test",
            "api.anthropic.com",
        )
        .unwrap();
        let body=request(Protocol::Anthropic,&json!({"model":"claude-test","max_tokens":4096,"messages":[{"role":"system","content":"rules"},normalized["choices"][0]["message"],{"role":"tool","tool_call_id":"a","content":"ok"},{"role":"tool","tool_call_id":"b","content":"ok"}]})).unwrap();
        assert_eq!(body["messages"][0]["content"], source["content"]);
        assert_eq!(body["messages"][1]["content"].as_array().unwrap().len(), 2);
        assert!(body.get("provider").is_none());
    }
    #[test]
    fn compatible_preserves_reasoning_continuity_without_router_options() {
        let source = json!({"model":"mimo-test","provider":{"zdr":true},"reasoning":{},"messages":[{"role":"assistant","content":null,"reasoning_content":"opaque","tool_calls":[]}],"max_tokens":4096});
        let adapted = request(Protocol::Compatible, &source).unwrap();
        assert!(adapted.get("provider").is_none());
        assert!(adapted.get("reasoning").is_none());
        assert_eq!(adapted["messages"][0]["reasoning_content"], "opaque");
        assert_eq!(adapted["max_tokens"], 4096);
    }
    #[test]
    fn reasoning_medium_effort_uses_native_provider_fields() {
        let body=json!({"model":"test","messages":[{"role":"user","content":"Inspect clips"}],"max_tokens":4096,"reasoning":{"effort":"medium"}});
        let openai=request(Protocol::OpenAi,&body).unwrap();
        assert_eq!(openai["reasoning_effort"],"medium");
        assert_eq!(openai["max_completion_tokens"],4096);
        assert!(openai.get("reasoning").is_none());
        let claude=request(Protocol::Anthropic,&body).unwrap();
        assert_eq!(claude["output_config"]["effort"],"medium");
        assert!(claude.get("reasoning_effort").is_none());
        let router=request(Protocol::OpenRouter,&body).unwrap();
        assert_eq!(router["reasoning"]["effort"],"medium");
    }
    #[test]
    fn adapter_never_accepts_a_different_model_or_server_tool() {
        assert!(
            response(
                Protocol::OpenAi,
                json!({"model":"other-model"}),
                "gpt-test",
                "api.openai.com"
            )
            .is_err()
        );
        assert!(response(Protocol::Anthropic,json!({"model":"claude-test","stop_reason":"tool_use","content":[{"type":"server_tool_use"}]}),"claude-test","api.anthropic.com").is_err());
        let dated = json!({"model":"gpt-test-2026-10-09","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"ok"}}]});
        assert!(response(Protocol::OpenAi, dated, "gpt-test", "api.openai.com").is_ok());
    }
}
