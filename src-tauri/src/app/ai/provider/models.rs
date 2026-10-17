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
        .ok_or(AiError::Budget)?
        .min(4096);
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
        reasoning: if completion >= 2048
            && params.iter().any(|v| v == "reasoning")
            && data["reasoning"]["supports_max_tokens"] == true
        {
            Some(json!({"enabled":true,"max_tokens":1024}))
        } else {
            None
        },
        context,
        completion,
        prompt_price: price(&data["pricing"]["prompt"])?,
        completion_price: price(&data["pricing"]["completion"])?,
    })
}
