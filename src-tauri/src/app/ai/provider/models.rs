use super::*;

#[derive(Clone)]
pub(super) struct ModelLimits {
    pub(super) image_input: Option<bool>,
    pub(super) probe_reasoning: Option<Value>,
    pub(super) reasoning: Option<Value>,
    pub(super) context: u64,
    pub(super) completion: u64,
    pub(super) prompt_price: String,
    pub(super) completion_price: String,
}
// Only set provider-specific controls for documented models on their original
// endpoint. OpenAI-compatible APIs (including MiMo) need not implement effort.
pub(super) fn direct_reasoning(config: &super::super::profiles::ApiConfig, model: &str) -> Option<Value> {
    use super::super::profiles::Protocol;
    let url = reqwest::Url::parse(&config.endpoint).ok()?;
    let matches_model = |base: &str| model == base || model.strip_prefix(base)
        .and_then(|s| s.strip_prefix('-'))
        .is_some_and(|date| date.len() == 10 && date.bytes().enumerate()
            .all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }));
    let supported = match (config.protocol, url.host_str()?) {
        (Protocol::OpenAi | Protocol::Compatible, "api.openai.com") =>
            ["o1", "o3", "o3-mini", "o4-mini", "gpt-5", "gpt-5-mini", "gpt-5-nano", "gpt-5.1", "gpt-5.2", "gpt-5.4", "gpt-5.4-mini", "gpt-5.4-nano"]
                .iter().any(|base| matches_model(base)),
        (Protocol::Anthropic, "api.anthropic.com") =>
            ["claude-opus-4-5", "claude-opus-4-6", "claude-sonnet-4-6"]
                .iter().any(|base| model == *base || model.strip_prefix(base)
                    .and_then(|s| s.strip_prefix('-')).is_some_and(|date| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))),
        _ => false,
    };
    supported.then(|| json!({"effort":"medium"}))
}

fn catalog_reasoning(data: &Value, completion: u64) -> Option<Value> {
    if !data["supported_parameters"].as_array()?.iter().any(|p| p == "reasoning") {
        return None;
    }
    let capabilities = &data["reasoning"];
    // Prefer medium, then low; never silently choose high to satisfy a model.
    if let Some(efforts) = capabilities["supported_efforts"].as_array() {
        for effort in ["medium", "low"] {
            if efforts.iter().any(|value| value == effort) {
                return Some(json!({"effort":effort}));
            }
        }
    } else if capabilities.get("supported_efforts").is_some_and(Value::is_null) {
        return Some(json!({"effort":"medium"}));
    }
    // Older/budget-only models expose a token budget instead of effort levels.
    (completion >= 2048 && capabilities["supports_max_tokens"] == true)
        .then(|| json!({"enabled":true,"max_tokens":1024}))
}
pub(super) fn price(value: &Value) -> Result<String, AiError> {
    let text = value.as_str().ok_or(AiError::Budget)?;
    if text.len() > 32 || text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return Err(AiError::Budget);
    }
    let price = text.parse::<f64>().map_err(|_| AiError::Budget)?;
    if !price.is_finite() || price < 0.0 {
        return Err(AiError::Budget);
    }
    Ok(text.to_owned())
}
pub(super) fn model_limits(catalog: &Value, model: &str) -> Result<ModelLimits, AiError> {
    let entries = catalog["data"].as_array().ok_or(AiError::Malformed)?;
    let data = entries
        .iter()
        .find(|entry| entry["id"].as_str() == Some(model))
        .ok_or(AiError::UnsupportedModel)?;
    let params = data["supported_parameters"]
        .as_array()
        .ok_or(AiError::UnsupportedModel)?;
    if !["tools", "tool_choice", "max_tokens"]
        .iter()
        .all(|p| params.iter().any(|v| v.as_str() == Some(p)))
    {
        return Err(AiError::UnsupportedModel);
    }
    for field in ["input_modalities", "output_modalities"] {
        if !data["architecture"][field]
            .as_array()
            .is_some_and(|v| v.iter().any(|v| v.as_str() == Some("text")))
        {
            return Err(AiError::UnsupportedModel);
        }
    }
    if data["architecture"]["tokenizer"]
        .as_str()
        .is_none_or(|v| v.is_empty())
    {
        return Err(AiError::Budget);
    }
    let context = data["context_length"].as_u64().ok_or(AiError::Budget)?;
    let context = context.min(
        data["top_provider"]["context_length"]
            .as_u64()
            .ok_or(AiError::Budget)?,
    );
    let completion = data["top_provider"]["max_completion_tokens"]
        .as_u64()
        .ok_or(AiError::Budget)?;
    if context < 4096 || completion < 128 {
        return Err(AiError::Budget);
    }
    Ok(ModelLimits {
        image_input: Some(
            data["architecture"]["input_modalities"]
                .as_array()
                .is_some_and(|values| values.iter().any(|value| value == "image")),
        ),
        // Leave optional reasoning at the provider's default; do not force it off.
        probe_reasoning: (data["reasoning"]["mandatory"] == true
            && params.iter().any(|v| v == "reasoning"))
        .then(|| json!({"enabled":true})),
        reasoning: catalog_reasoning(data, completion),
        context,
        completion,
        prompt_price: price(&data["pricing"]["prompt"])?,
        completion_price: price(&data["pricing"]["completion"])?,
    })
}
