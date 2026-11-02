use super::*;

pub(crate) fn bounded_reply(text:&str)->String {
    if text.len()<=16384{return text.into();}
    let suffix="\n\n[Response shortened for display.]";
    let mut end=16384-suffix.len();while !text.is_char_boundary(end){end-=1;}
    format!("{}{suffix}",&text[..end])
}

pub(crate) fn bounded_thinking<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut output = String::new();
    for part in parts {
        if !output.is_empty() && !part.is_empty() && output.len() < 16384 {
            output.push('\n');
        }
        for ch in part.chars() {
            if output.len() + ch.len_utf8() > 16384 {
                return output;
            }
            output.push(ch);
        }
    }
    output
}
pub(crate) fn readable_thinking(message: &Value) -> String {
    for key in ["reasoning", "reasoning_content"] {
        if let Some(text) = message[key].as_str().filter(|t| !t.is_empty()) {
            return bounded_thinking([text]);
        }
    }
    let mut parts = Vec::new();
    if let Some(details) = message["reasoning_details"].as_array() {
        for detail in details {
            if matches!(
                detail["type"].as_str(),
                Some("reasoning.text" | "reasoning.summary")
            ) {
                if let Some(text) = detail["text"]
                    .as_str()
                    .or_else(|| detail["summary"].as_str())
                {
                    parts.push(text);
                }
            }
        }
    }
    if let Some(blocks) = message["_kelios_anthropic_content"].as_array() {
        for block in blocks {
            if block["type"] == "thinking" {
                if let Some(text) = block["thinking"].as_str() {
                    parts.push(text);
                }
            }
        }
    }
    bounded_thinking(parts)
}

pub(crate) fn response_message(
    response: &Value,
    model: &str,
    finish: &str,
) -> Result<(Value, String), AiError> {
    if response.get("error").is_some() {
        return Err(AiError::Malformed);
    }
    // OpenRouter may normalize a routing suffix to the same model's canonical
    // slug. Only exact match or removal of known endpoint-selection suffixes is
    // accepted; a different model never inherits qualification.
    let actual = response["model"].as_str().ok_or(AiError::Malformed)?;
    let canonical = model
        .strip_suffix(":free")
        .or_else(|| model.strip_suffix(":nitro"))
        .unwrap_or(model);
    if actual != model && actual != canonical {
        return Err(AiError::UnsupportedModel);
    }
    let provider = response["provider"]
        .as_str()
        .filter(|p| !p.is_empty() && p.len() <= 128 && !p.chars().any(char::is_control))
        .ok_or(AiError::Malformed)?
        .to_owned();
    let choices = response["choices"]
        .as_array()
        .filter(|v| v.len() == 1)
        .ok_or(AiError::Malformed)?;
    if choices[0]["finish_reason"].as_str() != Some(finish) {
        if choices[0]["finish_reason"] == "length" {
            return Err(AiError::Truncated);
        }
        return Err(AiError::Refused);
    }
    let message = choices[0]["message"].clone();
    if message["role"] != "assistant" || message.get("refusal").is_some_and(|v| !v.is_null()) {
        return Err(AiError::Refused);
    }
    if message.get("images").is_some() || message.get("audio").is_some() {
        return Err(AiError::Malformed);
    }
    Ok((message, provider))
}

pub(super) fn probe_call(message: &Value, marker: &str) -> Result<String, AiError> {
    let calls = message["tool_calls"]
        .as_array()
        .filter(|v| v.len() == 1)
        .ok_or(AiError::Malformed)?;
    let call = &calls[0];
    let id = call["id"]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 128 && !v.chars().any(char::is_control))
        .ok_or(AiError::Malformed)?;
    if call["type"] != "function" || call["function"]["name"] != "kelios_connection_probe" {
        return Err(AiError::Malformed);
    }
    let args = call["function"]["arguments"]
        .as_str()
        .filter(|v| v.len() <= 1024)
        .ok_or(AiError::Malformed)?;
    let args: Value = serde_json::from_str(args).map_err(|_| AiError::Malformed)?;
    if args != json!({"marker":marker}) {
        return Err(AiError::Malformed);
    }
    Ok(id.to_owned())
}
