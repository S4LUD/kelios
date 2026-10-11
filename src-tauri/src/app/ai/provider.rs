use super::{AiError, Qualification, RoutingPolicy, credentials::ApiKey};
use reqwest::{
    Client, Method,
    header::{AUTHORIZATION, HeaderValue, RETRY_AFTER},
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub const ORIGIN: &str = "https://openrouter.ai";
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub fn validate_model(model: &str) -> Result<(), AiError> {
    let (base, variant) = model
        .split_once(':')
        .map_or((model, None), |(base, variant)| (base, Some(variant)));
    // Model IDs, not URLs, presets, routing selectors or server tools.
    if model.is_empty()
        || model.len() > 256
        || model.contains("://")
        || model.contains('@')
        || matches!(base, "openrouter/auto" | "openrouter/free")
        || model.starts_with("@preset/")
        || variant == Some("online")
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.:".contains(&b))
        || model.split('/').count() > 4
        || model
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Err(AiError::UnsupportedModel);
    }
    Ok(())
}
fn endpoint(path: &str) -> Result<String, AiError> {
    if !matches!(
        path,
        "/api/v1/key" | "/api/v1/models" | "/api/v1/chat/completions"
    ) {
        return Err(AiError::Configuration);
    }
    Ok(format!("{ORIGIN}{path}"))
}
pub fn client() -> Result<Client, AiError> {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(120))
        .tls_backend_rustls()
        .tls_sslkeylogfile(false)
        .user_agent("Kelios/0.1.0")
        .build()
        .map_err(|_| AiError::Connection)
}
pub async fn cancelable<T>(
    future: impl std::future::Future<Output = Result<T, AiError>>,
    cancel: &AtomicBool,
) -> Result<T, AiError> {
    tokio::pin!(future);
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(AiError::Canceled);
        }
        tokio::select! {result=&mut future=>return result,_=tokio::time::sleep(Duration::from_millis(50))=>{}}
    }
}
fn status_error(status: u16) -> AiError {
    match status {
        401 => AiError::InvalidKey,
        402 => AiError::Credits,
        403 => AiError::Refused,
        404 => AiError::RouteUnavailable,
        400 | 422 => AiError::UnsupportedModel,
        _ => AiError::Connection,
    }
}
fn classify_error(status: u16, path: &str, body: &[u8]) -> AiError {
    if status == 404 && path == "/api/v1/chat/completions" {
        // Inspect bounded data locally; only return a fixed safe category,
        // never provider text, metadata, paths, prompts or credentials.
        if let Ok(value) = serde_json::from_slice::<Value>(body) {
            let message = value["error"]["message"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase();
            if message.contains("data policy")
                || message.contains("data policies")
                || message.contains("privacy")
                || message.contains("zero data retention")
                || message.contains("zdr")
            {
                return AiError::PrivacyRoute;
            }
        }
    }
    status_error(status)
}
fn retry_delay(
    status: u16,
    header: Option<&str>,
    attempt: usize,
) -> Result<Option<Duration>, AiError> {
    if !matches!(status, 429 | 502 | 503 | 504) || attempt >= 2 {
        return Ok(None);
    }
    let seconds = match header {
        Some(v) => v.parse::<u64>().map_err(|_| AiError::Connection)?,
        None => (attempt + 1) as u64,
    };
    // Refuse an excessive/unparseable wait, never retry earlier than requested.
    if seconds > 30 {
        return Err(AiError::Connection);
    }
    Ok(Some(Duration::from_secs(seconds)))
}
pub struct Transport {
    config: super::profiles::ApiConfig,
    routing_policy: RoutingPolicy,
    client: Client,
    used: usize,
    text_sink: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    thinking_sink: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    #[cfg(test)]
    test_origin: Option<String>,
}
impl Transport {
    pub(super) fn stream_thinking(&mut self, sink: Arc<dyn Fn(&str) + Send + Sync>) {
        self.thinking_sink = Some(sink);
    }
    pub(super) fn stream_text(&mut self, sink: Arc<dyn Fn(&str) + Send + Sync>) {
        self.text_sink = Some(sink);
    }
    pub fn new() -> Result<Self, AiError> {
        Ok(Self {
            config: super::profiles::ApiConfig::default(),
            routing_policy: RoutingPolicy::Strict,
            client: client()?,
            used: 0,
            text_sink: None,
            thinking_sink: None,
            #[cfg(test)]
            test_origin: None,
        })
    }
    pub(super) fn with_policy(policy: RoutingPolicy) -> Result<Self, AiError> {
        let mut transport = Self::new()?;
        transport.routing_policy = policy;
        Ok(transport)
    }
    pub(super) fn configured(
        config: super::profiles::ApiConfig,
        policy: RoutingPolicy,
    ) -> Result<Self, AiError> {
        config.validate()?;
        let mut transport = Self::with_policy(policy)?;
        transport.config = config;
        Ok(transport)
    }
    pub(super) async fn send(
        &mut self,
        key: &ApiKey,
        path: &str,
        body: Option<&Value>,
        cancel: &AtomicBool,
    ) -> Result<Value, AiError> {
        let url = if path == "/api/v1/chat/completions" {
            self.config.endpoint.clone()
        } else {
            endpoint(path)?
        };
        let mut adapted = body
            .map(|body| super::adapters::request(self.config.protocol, body))
            .transpose()?;
        if let Some(sink) = &self.thinking_sink {sink("");}
        if let Some(sink) = &self.text_sink {
            sink(""); // A new tool round replaces provisional narration.
            if let Some(request) = &mut adapted {
                request["stream"] = json!(true);
                if matches!(self.config.protocol, super::profiles::Protocol::OpenAi | super::profiles::Protocol::OpenRouter) {
                    request["stream_options"] = json!({"include_usage":true});
                }
            }
        }
        let requested_model = body.and_then(|b| b["model"].as_str()).unwrap_or("");
        #[cfg(test)]
        let url = if let Some(origin) = &self.test_origin {
            format!("{origin}{path}")
        } else {
            url
        };
        let bearer = zeroize::Zeroizing::new(format!("Bearer {}", key.expose()));
        let mut authorization = HeaderValue::from_str(&bearer).map_err(|_| AiError::InvalidKey)?;
        authorization.set_sensitive(true);
        for attempt in 0..=2 {
            if cancel.load(Ordering::Acquire) {
                return Err(AiError::Canceled);
            }
            let mut request = self.client.request(
                if body.is_some() {
                    Method::POST
                } else {
                    Method::GET
                },
                &url,
            );
            if self.config.protocol == super::profiles::Protocol::Anthropic {
                let mut api_key =
                    HeaderValue::from_str(key.expose()).map_err(|_| AiError::InvalidKey)?;
                api_key.set_sensitive(true);
                request = request
                    .header("x-api-key", api_key)
                    .header("anthropic-version", "2023-06-01");
            } else {
                request = request.header(AUTHORIZATION, authorization.clone());
            }
            if let Some(body) = &adapted {
                request = request.json(body);
            }
            let mut response = cancelable(
                async {
                    request.send().await.map_err(|e| {
                        if e.is_timeout() {
                            AiError::Timeout
                        } else {
                            AiError::Connection
                        }
                    })
                },
                cancel,
            )
            .await?;
            let status = response.status().as_u16();
            if !response.status().is_success() {
                // Only idempotent discovery/auth GETs retry. Ambiguous inference
                // failures never cause a second billable generation.
                if body.is_none() {
                    if let Some(delay) = retry_delay(
                        status,
                        response
                            .headers()
                            .get(RETRY_AFTER)
                            .and_then(|v| v.to_str().ok()),
                        attempt,
                    )? {
                        cancelable(
                            async {
                                tokio::time::sleep(delay).await;
                                Ok(())
                            },
                            cancel,
                        )
                        .await?;
                        continue;
                    }
                }
                let mut error_body = zeroize::Zeroizing::new(Vec::<u8>::new());
                if status == 404 && path == "/api/v1/chat/completions" {
                    loop {
                        let chunk = cancelable(
                            async { response.chunk().await.map_err(|_| AiError::Connection) },
                            cancel,
                        )
                        .await;
                        match chunk {
                            Err(AiError::Canceled) => return Err(AiError::Canceled),
                            Err(AiError::Timeout) => return Err(AiError::Timeout),
                            Ok(Some(chunk)) if chunk.len() <= 16 * 1024 - error_body.len() => {
                                error_body.extend_from_slice(&chunk)
                            }
                            _ => break,
                        }
                    }
                }
                return Err(classify_error(status, path, &error_body));
            }
            if response
                .content_length()
                .is_some_and(|n| n > MAX_BYTES.saturating_sub(self.used) as u64)
            {
                return Err(AiError::TooLarge);
            }
            let is_sse = body.is_some() && response.headers().get(reqwest::header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok()).is_some_and(|h| h.split(';').next().is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream")));
            let mut stream = super::streaming::StreamReply::new(self.config.protocol);
            let mut bytes = Vec::new();
            while let Some(chunk) = cancelable(
                async { response.chunk().await.map_err(|_| AiError::Connection) },
                cancel,
            )
            .await?
            {
                self.used = self
                    .used
                    .checked_add(chunk.len())
                    .ok_or(AiError::TooLarge)?;
                if self.used > MAX_BYTES {
                    return Err(AiError::TooLarge);
                }
                if is_sse {
                    let sink = self.text_sink.as_deref();
                    stream.feed(&chunk, &|text| { if let Some(sink) = sink { sink(text); } })?;
                    if let Some(sink)=&self.thinking_sink {sink(&stream.thinking());}
                } else {
                    bytes.extend_from_slice(&chunk);
                }
            }
            let value: Value = if is_sse { stream.finish()? } else {
                serde_json::from_slice(&bytes).map_err(|_| AiError::Malformed)?
            };
            if value.get("error").is_some() {
                let code = value["error"]["code"]
                    .as_u64()
                    .and_then(|c| u16::try_from(c).ok())
                    .filter(|c| (400..=599).contains(c));
                return Err(code
                    .map(|c| classify_error(c, path, &bytes))
                    .unwrap_or(AiError::Malformed));
            }
            if body.is_some() {
                let host = reqwest::Url::parse(&self.config.endpoint)
                    .map_err(|_| AiError::Configuration)?
                    .host_str()
                    .ok_or(AiError::Configuration)?
                    .to_owned();
                let normalized = super::adapters::response(
                    self.config.protocol,
                    value,
                    requested_model,
                    &host,
                )?;
                if let Some(sink) = self.text_sink.as_ref().filter(|_| !is_sse) {
                    let text = normalized["choices"][0]["message"]["content"].as_str().unwrap_or("");
                    if text.len() > 16384 { return Err(AiError::TooLarge); }
                    sink(text);
                }
                if let Some(sink)=self.thinking_sink.as_ref().filter(|_| !is_sse) {
                    sink(&readable_thinking(&normalized["choices"][0]["message"]));
                }
                return Ok(normalized);
            }
            return Ok(value);
        }
        Err(AiError::Connection)
    }
}

pub(crate) fn bounded_thinking<'a>(parts: impl IntoIterator<Item=&'a str>) -> String {
    let mut output=String::new();
    for part in parts {
        if !output.is_empty() && !part.is_empty() && output.len()<16384 {output.push('\n');}
        for ch in part.chars() {
            if output.len()+ch.len_utf8()>16384 {return output;}
            output.push(ch);
        }
    }
    output
}
pub(super) fn readable_thinking(message:&Value) -> String {
    for key in ["reasoning", "reasoning_content"] {
        if let Some(text)=message[key].as_str().filter(|t|!t.is_empty()) {
            return bounded_thinking([text]);
        }
    }
    let mut parts=Vec::new();
    if let Some(details)=message["reasoning_details"].as_array() {
        for detail in details {
            if matches!(detail["type"].as_str(),Some("reasoning.text"|"reasoning.summary")) {
                if let Some(text)=detail["text"].as_str().or_else(||detail["summary"].as_str()) {parts.push(text);}
            }
        }
    }
    if let Some(blocks)=message["_kelios_anthropic_content"].as_array() {
        for block in blocks {
            if block["type"]=="thinking" {
                if let Some(text)=block["thinking"].as_str() {parts.push(text);}
            }
        }
    }
    bounded_thinking(parts)
}

#[derive(Clone)]
struct ModelLimits {
    image_input: Option<bool>,
    probe_reasoning: Option<Value>,
    reasoning: Option<Value>,
    context: u64,
    completion: u64,
    prompt_price: String,
    completion_price: String,
}
async fn discover_limits(
    transport: &mut Transport,
    key: &ApiKey,
    model: &str,
    cancel: &AtomicBool,
) -> Result<ModelLimits, AiError> {
    if transport.config.protocol == super::profiles::Protocol::OpenRouter {
        let catalog = transport.send(key, "/api/v1/models", None, cancel).await?;
        return model_limits(&catalog, model);
    }
    // These are explicit request ceilings, not invented model metadata/prices.
    transport.config.validate()?;
    Ok(ModelLimits {
        image_input: None,
        probe_reasoning: None,
        reasoning: None,
        context: transport.config.context_tokens,
        completion: transport.config.output_tokens,
        prompt_price: "unknown".into(),
        completion_price: "unknown".into(),
    })
}
fn price(value: &Value) -> Result<String, AiError> {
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
fn model_limits(catalog: &Value, model: &str) -> Result<ModelLimits, AiError> {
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
        image_input: Some(data["architecture"]["input_modalities"].as_array().is_some_and(|values|values.iter().any(|value|value=="image"))),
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
fn probe_tool() -> Value {
    json!({"type":"function","function":{"name":"kelios_connection_probe","description":"Synthetic connectivity test, not an editor tool. Echo the marker.","parameters":{"type":"object","properties":{"marker":{"type":"string","maxLength":36}},"required":["marker"],"additionalProperties":false}}})
}
fn body(
    model: &str,
    messages: Vec<Value>,
    limits: &ModelLimits,
    choice: Value,
    policy: RoutingPolicy,
) -> Result<Value, AiError> {
    let mut value = json!({"model":model,"messages":messages,"tools":[probe_tool()],"tool_choice":choice,"max_tokens":limits.completion,"stream":false,"provider":policy.parameters()});
    if let Some(reasoning) = &limits.probe_reasoning {
        value["reasoning"] = reasoning.clone();
    }
    // Conservative byte upper bound plus envelope allowance, not an invented
    // exact token count. Production context preparation is a later-phase gate.
    let bytes = serde_json::to_vec(&value)
        .map_err(|_| AiError::Malformed)?
        .len() as u64;
    if bytes + 1024 > limits.context.saturating_div(2).min(32000)
        || bytes + 1024 + limits.completion > limits.context
    {
        return Err(AiError::Budget);
    }
    Ok(value)
}
pub(super) fn response_message(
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

pub(super) async fn refresh_limits(
    transport: &mut Transport,
    key: &ApiKey,
    model: &str,
    cancel: &AtomicBool,
) -> Result<Qualification, AiError> {
    let limits = discover_limits(transport, key, model, cancel).await?;
    Ok(Qualification {
        image_input:limits.image_input,
        routing_policy: transport.routing_policy,
        reasoning: limits.reasoning,
        model: model.into(),
        providers: vec![],
        context_length: limits.context,
        prompt_budget: (limits.context / 2).min(32000),
        completion_budget: limits.completion,
        prompt_price: limits.prompt_price,
        completion_price: limits.completion_price,
    })
}
fn probe_call(message: &Value, marker: &str) -> Result<String, AiError> {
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
pub async fn verify(
    key: ApiKey,
    model: String,
    cancel: Arc<AtomicBool>,
    policy: RoutingPolicy,
    config: super::profiles::ApiConfig,
) -> Result<Qualification, AiError> {
    verify_with_transport(key, model, cancel, Transport::configured(config, policy)?).await
}
async fn verify_with_transport(
    key: ApiKey,
    model: String,
    cancel: Arc<AtomicBool>,
    mut transport: Transport,
) -> Result<Qualification, AiError> {
    validate_model(&model)?;
    if transport.config.protocol == super::profiles::Protocol::OpenRouter {
        let key_info = transport.send(&key, "/api/v1/key", None, &cancel).await?;
        if !key_info["data"].is_object() {
            return Err(AiError::InvalidKey);
        }
    }
    let limits = discover_limits(&mut transport, &key, &model, &cancel).await?;
    let marker = uuid::Uuid::new_v4().to_string();
    let mut messages = vec![
        json!({"role":"system","content":"You are performing a synthetic Kelios connectivity probe. Call kelios_connection_probe with the exact marker given. After its result, reply only kelios-ready. No editor data exists in this request."}),
        json!({"role":"user","content":format!("Probe marker: {marker}")}),
    ];
    let first = body(
        &model,
        messages.clone(),
        &limits,
        json!("auto"),
        transport.routing_policy,
    )?;
    let response = transport
        .send(&key, "/api/v1/chat/completions", Some(&first), &cancel)
        .await?;
    let (message, provider) = response_message(&response, &model, "tool_calls")?;
    let id = probe_call(&message, &marker)?;
    // Preserve the COMPLETE bounded assistant message, including opaque
    // reasoning continuity fields. Never display/log hidden provider state.
    messages.push(message);
    messages.push(json!({"role":"tool","tool_call_id":id,"content":json!({"ok":true,"marker":marker}).to_string()}));
    let second = body(
        &model,
        messages,
        &limits,
        json!("none"),
        transport.routing_policy,
    )?;
    let response = transport
        .send(&key, "/api/v1/chat/completions", Some(&second), &cancel)
        .await?;
    let (message, last_provider) = response_message(&response, &model, "stop")?;
    if message
        .get("tool_calls")
        .is_some_and(|v| !v.is_null() && v.as_array().is_none_or(|v| !v.is_empty()))
        || message["content"].as_str().map(str::trim) != Some("kelios-ready")
    {
        return Err(AiError::Malformed);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(AiError::Canceled);
    }
    let providers = if provider == last_provider {
        vec![provider]
    } else {
        vec![provider, last_provider]
    };
    Ok(Qualification {
        image_input:limits.image_input,
        routing_policy: transport.routing_policy,
        reasoning: limits.reasoning,
        model,
        providers,
        context_length: limits.context,
        prompt_budget: (limits.context / 2).min(32000),
        completion_budget: limits.completion,
        prompt_price: limits.prompt_price,
        completion_price: limits.completion_price,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn route_errors_are_safe_specific_and_not_all_404s_are_privacy_failures() {
        let message=br#"{"error":{"code":404,"message":"No endpoints found matching your data policy. CANARY_SECRET"}}"#;
        assert_eq!(
            classify_error(404, "/api/v1/chat/completions", message),
            AiError::PrivacyRoute
        );
        assert_eq!(
            classify_error(404, "/api/v1/models", message),
            AiError::RouteUnavailable
        );
        assert_eq!(
            classify_error(
                404,
                "/api/v1/chat/completions",
                br#"{"error":{"message":"Model not found"}}"#
            ),
            AiError::RouteUnavailable
        );
        assert!(
            !classify_error(404, "/api/v1/chat/completions", message)
                .message()
                .contains("CANARY_SECRET")
        );
    }
    #[test]
    fn standard_routing_uses_defaults_and_probe_preserves_optional_reasoning() {
        let mut data = metadata();
        data["data"][0]["supported_parameters"]
            .as_array_mut()
            .unwrap()
            .push(json!("reasoning"));
        data["data"][0]["reasoning"] =
            json!({"mandatory":false,"default_enabled":true,"supports_max_tokens":true});
        let limits = model_limits(&data, "vendor/model").unwrap();
        let strict = body(
            "vendor/model",
            vec![],
            &limits,
            json!("auto"),
            RoutingPolicy::Strict,
        )
        .unwrap();
        let standard = body(
            "vendor/model",
            vec![],
            &limits,
            json!("auto"),
            RoutingPolicy::Standard,
        )
        .unwrap();
        assert_eq!(strict["provider"]["zdr"], true);
        assert!(standard["provider"].get("zdr").is_none());
        assert!(standard["provider"].get("data_collection").is_none());
        assert!(standard["provider"].as_object().unwrap().is_empty());
        assert!(strict.get("reasoning").is_none());
        assert_eq!(standard["tool_choice"], "auto");
        assert_eq!(standard["max_tokens"], 4096);
        assert_eq!(limits.reasoning.unwrap()["max_tokens"], 1024);
        let truncated = json!({"model":"vendor/model","provider":"Mock","choices":[{"finish_reason":"length","message":{"role":"assistant","content":null}}]});
        assert_eq!(
            response_message(&truncated, "vendor/model", "stop").unwrap_err(),
            AiError::Truncated
        );
    }
    pub(crate) fn metadata() -> Value {
        json!({"data":[{"id":"vendor/model","context_length":32000,"supported_parameters":["tools","tool_choice","max_tokens"],"architecture":{"input_modalities":["text"],"output_modalities":["text"],"tokenizer":"test"},"top_provider":{"context_length":32000,"max_completion_tokens":4096},"pricing":{"prompt":"0.000001","completion":"0.000002"}}]})
    }
    #[test]
    fn fixed_endpoints_models_and_privacy_policy_cannot_be_overridden() {
        for model in [
            "https://evil.test/model",
            "a/b\nheader",
            "openrouter/auto",
            "openrouter/free",
            "vendor/model:online",
            "a/../b",
            "@preset/x",
            "",
        ] {
            assert!(validate_model(model).is_err());
        }
        assert!(validate_model("vendor/model:free").is_ok());
        assert!(endpoint("/api/v1/files").is_err());
        let limits = model_limits(&metadata(), "vendor/model").unwrap();
        let request = body(
            "vendor/model",
            vec![],
            &limits,
            json!("none"),
            RoutingPolicy::Strict,
        )
        .unwrap();
        assert_eq!(request["provider"]["zdr"], true);
        assert_eq!(request["provider"]["data_collection"], "deny");
        assert_eq!(request["provider"]["require_parameters"], true);
        for forbidden in ["models", "plugins", "fallbacks", "api_key", "transforms"] {
            assert!(request.get(forbidden).is_none());
        }
        assert!(
            body(
                "vendor/model",
                vec![json!({"role":"user","content":"x".repeat(32000)})],
                &limits,
                json!("none"),
                RoutingPolicy::Strict
            )
            .is_err()
        );
    }
    #[test]
    fn metadata_unknown_pricing_capabilities_or_context_fail_closed() {
        for path in [
            "context_length",
            "supported_parameters",
            "architecture",
            "pricing",
            "top_provider",
        ] {
            let mut data = metadata();
            data["data"][0].as_object_mut().unwrap().remove(path);
            assert!(model_limits(&data, "vendor/model").is_err());
        }
        assert!(model_limits(&metadata(), "other/model").is_err());
        for value in [json!(null), json!("NaN"), json!("-1"), json!("unknown")] {
            assert!(price(&value).is_err());
        }
    }
    #[test]
    fn malformed_partial_refused_or_different_model_responses_are_rejected() {
        let message = json!({"role":"assistant","content":null,"tool_calls":[{"id":"call1","type":"function","function":{"name":"kelios_connection_probe","arguments":"{\"marker\":\"marker\"}"}}],"reasoning_details":[{"type":"reasoning.encrypted","data":"opaque"}]});
        assert_eq!(probe_call(&message, "marker").unwrap(), "call1");
        let response = json!({"model":"vendor/model","provider":"SyntheticProvider","choices":[{"finish_reason":"tool_calls","message":message}]});
        let (retained, _) = response_message(&response, "vendor/model", "tool_calls").unwrap();
        assert_eq!(
            retained["reasoning_details"],
            response["choices"][0]["message"]["reasoning_details"]
        );
        let mut bad = response.clone();
        bad["model"] = json!("other/model");
        assert!(response_message(&bad, "vendor/model", "tool_calls").is_err());
        let mut bad = response;
        bad["choices"][0]["finish_reason"] = json!("length");
        assert!(response_message(&bad, "vendor/model", "tool_calls").is_err());
        let mut bad = message.clone();
        bad["tool_calls"][0]["function"]["arguments"] = json!("{");
        assert!(probe_call(&bad, "marker").is_err());
        let mut bad = message;
        bad["tool_calls"][0]["function"]["name"] = json!("delete_file");
        assert!(probe_call(&bad, "marker").is_err());
    }
    #[test]
    fn retries_are_bounded_and_errors_never_include_provider_bodies() {
        assert_eq!(
            retry_delay(429, Some("5"), 0).unwrap(),
            Some(Duration::from_secs(5))
        );
        assert_eq!(retry_delay(429, Some("5"), 2).unwrap(), None);
        assert!(retry_delay(503, Some("300"), 0).is_err());
        assert_eq!(retry_delay(401, None, 0).unwrap(), None);
        assert_eq!(status_error(401), AiError::InvalidKey);
        assert_eq!(status_error(402), AiError::Credits);
        assert_eq!(status_error(404), AiError::RouteUnavailable);
    }
    #[tokio::test]
    async fn canceled_network_work_stops_without_waiting_for_the_deadline() {
        let cancel = AtomicBool::new(true);
        assert_eq!(
            cancelable(
                async {
                    tokio::time::sleep(Duration::from_secs(120)).await;
                    Ok(())
                },
                &cancel
            )
            .await,
            Err(AiError::Canceled)
        );
    }
    #[test]
    fn thinking_display_excludes_encrypted_blocks_and_is_unicode_bounded() {
        assert_eq!(readable_thinking(&json!({"reasoning_details":[{"type":"reasoning.encrypted","data":"secret","text":"never show"}],"_kelios_anthropic_content":[{"type":"redacted_thinking","data":"secret"}]})), "");
        assert_eq!(readable_thinking(&json!({"reasoning":"visible","reasoning_content":"duplicate","reasoning_details":[{"type":"reasoning.text","text":"duplicate"}]})), "visible");
        assert_eq!(readable_thinking(&json!({"_kelios_anthropic_content":[{"type":"thinking","thinking":"readable","signature":"never show"}]})), "readable");
        let huge="🌍".repeat(5000);
        assert_eq!(bounded_thinking([huge.as_str()]).len(),16384);
    }

    pub(crate) fn mock_transport(address: std::net::SocketAddr) -> Transport {
        Transport {
            config: Default::default(),
            routing_policy: RoutingPolicy::Strict,
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap(),
            used: 0,
            test_origin: Some(format!("http://{address}")),
            text_sink: None,
            thinking_sink: None,
        }
    }

    #[tokio::test]
    async fn inference_streams_once_and_json_only_endpoints_do_not_trigger_a_retry() {
        use std::io::Write;
        for sse in [true, false] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let (_, body) = read_request(&mut socket);
                assert_eq!(body["stream"], true);
                assert_eq!(body["stream_options"]["include_usage"], true);
                if sse {
                    let payload = concat!(
                        "data: {\"model\":\"vendor/model\",\"provider\":\"test\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hello\"},\"finish_reason\":null}]}\n\n",
                        "data: {\"model\":\"vendor/model\",\"provider\":\"test\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    );
                    write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len()).unwrap();
                    for bytes in payload.as_bytes().chunks(7) { socket.write_all(bytes).unwrap(); }
                } else {
                    send_response(&mut socket, "200 OK", &json!({"model":"vendor/model","provider":"test","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"Hello world"}}]}));
                }
            });
            let received = Arc::new(std::sync::Mutex::new(Vec::new()));
            let sink = received.clone();
            let mut transport = mock_transport(address);
            transport.stream_text(Arc::new(move |text| sink.lock().unwrap().push(text.to_owned())));
            let result = transport.send(&ApiKey::new("synthetic-local-test-key".into()).unwrap(),
                "/api/v1/chat/completions", Some(&json!({"model":"vendor/model","messages":[],"stream":false})), &AtomicBool::new(false)).await.unwrap();
            assert_eq!(result["choices"][0]["message"]["content"], "Hello world");
            assert_eq!(received.lock().unwrap().last().unwrap(), "Hello world");
            server.join().unwrap();
        }
    }
    pub(crate) fn read_request(stream: &mut std::net::TcpStream) -> (String, Value) {
        use std::io::{BufRead, Read};
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("content-length:") {
                length = line
                    .split(':')
                    .nth(1)
                    .unwrap()
                    .trim()
                    .parse::<usize>()
                    .unwrap();
            }
        }
        assert!(length < 100_000);
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        (
            first,
            if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body).unwrap()
            },
        )
    }
    pub(crate) fn send_response(stream: &mut std::net::TcpStream, status: &str, body: &Value) {
        use std::io::Write;
        let bytes = serde_json::to_vec(body).unwrap();
        write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
        stream.write_all(&bytes).unwrap();
    }
    #[tokio::test]
    async fn native_http_probe_preserves_tool_ids_definitions_reasoning_and_fixed_policy_across_rounds()
     {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut first_message = Value::Null;
            for round in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let (line, request) = read_request(&mut stream);
                let response = match round {
                    0 => {
                        assert!(line.starts_with("GET /api/v1/key "));
                        json!({"data":{"is_free_tier":false}})
                    }
                    1 => {
                        assert!(line.starts_with("GET /api/v1/models "));
                        metadata()
                    }
                    2 => {
                        assert!(line.starts_with("POST /api/v1/chat/completions "));
                        assert_eq!(request["provider"]["zdr"], true);
                        assert_eq!(request["provider"]["data_collection"], "deny");
                        let marker = request["messages"][1]["content"]
                            .as_str()
                            .unwrap()
                            .strip_prefix("Probe marker: ")
                            .unwrap();
                        first_message = json!({"role":"assistant","content":null,"tool_calls":[{"id":"mock-call","type":"function","function":{"name":"kelios_connection_probe","arguments":json!({"marker":marker}).to_string()}}],"reasoning_details":[{"type":"reasoning.encrypted","data":"bounded-opaque-state"}]});
                        json!({"model":"vendor/model","provider":"MockProvider","choices":[{"finish_reason":"tool_calls","message":first_message}]})
                    }
                    _ => {
                        assert_eq!(request["messages"][2], first_message);
                        assert_eq!(request["messages"][3]["tool_call_id"], "mock-call");
                        assert_eq!(request["tools"][0], probe_tool());
                        assert_eq!(request["provider"]["require_parameters"], true);
                        assert_eq!(request["model"], "vendor/model");
                        json!({"model":"vendor/model","provider":"MockProvider","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"kelios-ready"}}]})
                    }
                };
                send_response(&mut stream, "200 OK", &response);
            }
        });
        let result = verify_with_transport(
            ApiKey::new("synthetic-key-for-local-mock".into()).unwrap(),
            "vendor/model".into(),
            Arc::new(AtomicBool::new(false)),
            mock_transport(address),
        )
        .await
        .unwrap();
        assert_eq!(result.providers, vec!["MockProvider"]);
        server.join().unwrap();
    }
    #[tokio::test]
    async fn redirects_and_oversized_declared_bodies_are_refused_without_following_or_reading() {
        use std::io::Write;
        for response in ["HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",MAX_BYTES+1)] {
            let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();let address=listener.local_addr().unwrap();
            let oversized=response.contains(&(MAX_BYTES+1).to_string());
            let server=std::thread::spawn(move || {let (mut stream,_)=listener.accept().unwrap();let _=read_request(&mut stream);stream.write_all(response.as_bytes()).unwrap();});
            let result=mock_transport(address).send(&ApiKey::new("synthetic-local-test-key".into()).unwrap(),"/api/v1/key",None,&AtomicBool::new(false)).await;
            assert_eq!(result.unwrap_err(),if oversized {AiError::TooLarge}else{AiError::Connection});server.join().unwrap();
        }
    }

    #[tokio::test]
    async fn streamed_response_limit_is_enforced_without_a_content_length() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_request(&mut stream);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            let bytes = vec![b'x'; 65536];
            for _ in 0..(MAX_BYTES / 65536 + 1) {
                if stream
                    .write_all(b"10000\r\n")
                    .and_then(|_| stream.write_all(&bytes))
                    .and_then(|_| stream.write_all(b"\r\n"))
                    .is_err()
                {
                    break;
                }
            }
            let _ = stream.write_all(b"0\r\n\r\n");
        });
        let result = mock_transport(address)
            .send(
                &ApiKey::new("synthetic-local-test-key".into()).unwrap(),
                "/api/v1/key",
                None,
                &AtomicBool::new(false),
            )
            .await;
        assert_eq!(result.unwrap_err(), AiError::TooLarge);
        server.join().unwrap();
    }

    #[tokio::test]
    async fn cancellation_drops_an_inflight_http_response_not_only_future_dispatch() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let server_cancel = cancel.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_request(&mut stream);
            server_cancel.store(true, Ordering::Release);
            std::thread::sleep(Duration::from_millis(150));
        });
        let before = std::time::Instant::now();
        let result = mock_transport(address)
            .send(
                &ApiKey::new("synthetic-local-test-key".into()).unwrap(),
                "/api/v1/key",
                None,
                &cancel,
            )
            .await;
        assert_eq!(result.unwrap_err(), AiError::Canceled);
        assert!(before.elapsed() < Duration::from_secs(1));
        server.join().unwrap();
    }
}
