#[path = "provider/errors.rs"]
mod errors;
#[path = "provider/models.rs"]
mod models;
#[path = "provider/responses.rs"]
mod responses;
use errors::{classify_error, retry_delay};
#[cfg(test)]
use errors::status_error;
use models::{ModelLimits, model_limits};
#[cfg(test)]
use models::price;
use responses::probe_call;
pub(crate) use responses::{bounded_thinking,bounded_reply};
pub(super) use responses::{readable_thinking, response_message};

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
pub const MAX_BYTES: usize = 32 * 1024 * 1024;

pub(super) fn editor_controls(config:&super::profiles::ApiConfig,model:&str,request:&mut Value) {
    use super::profiles::Protocol;
    // MiMo Chat Completions documents an on/off switch, not low/medium effort:
    // https://mimo.mi.com/static/docs/api/chat/openai-api.md
    let official=reqwest::Url::parse(&config.endpoint).ok().is_some_and(|url|
        url.scheme()=="https"&&url.host_str()==Some("api.xiaomimimo.com")
            &&url.path().trim_end_matches('/')=="/v1/chat/completions");
    let Some(effort)=config.thinking.effort() else{
        request.as_object_mut().unwrap().remove("reasoning");
        return;
    };
    if official&&matches!(config.protocol,Protocol::Compatible|Protocol::OpenAi)
        &&matches!(model,"mimo-v2.6-flash"|"mimo-v2.6-pro"|"mimo-v2.6-pro-ultraspeed") {
        request["thinking"]=json!({"type":if effort=="none"{"disabled"}else{"enabled"}});
        request.as_object_mut().unwrap().remove("reasoning");
    }else if config.protocol==Protocol::OpenRouter&&effort=="none" {
        request["reasoning"]=json!({"enabled":false});
    }else {
        request["reasoning"]=json!({"effort":effort});
    }
}

fn network_error(error:reqwest::Error)->AiError {
    if error.is_timeout(){AiError::Timeout}else{AiError::Connection}
}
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
        .user_agent(concat!("Kelios/", env!("CARGO_PKG_VERSION")))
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
pub struct Transport {
    config: super::profiles::ApiConfig,
    routing_policy: RoutingPolicy,
    client: Client,
    used: usize,
    text_sink: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    thinking_sink: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    tool_sink: Option<Arc<dyn Fn(Option<&str>) + Send + Sync>>,
    round_sink:Option<Arc<dyn Fn()+Send+Sync>>,
    #[cfg(test)]
    test_origin: Option<String>,
}
impl Transport {
    pub(super) fn stream_rounds(&mut self,sink:Arc<dyn Fn()+Send+Sync>){self.round_sink=Some(sink);}
    pub(super) fn stream_tools(&mut self, sink: Arc<dyn Fn(Option<&str>) + Send + Sync>) {
        self.tool_sink = Some(sink);
    }
    pub(super) fn tool_activity(&self, name: Option<&str>) {
        if let Some(sink) = &self.tool_sink { sink(name); }
    }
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
            tool_sink: None,
            round_sink:None,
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
        if body.is_some() {
            if let Some(sink)=&self.round_sink {sink();}
            if let Some(sink)=&self.thinking_sink {sink("");}
        }
        if let Some(sink) = &self.text_sink {
            if body.is_some(){sink("");}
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
                    request.send().await.map_err(network_error)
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
                            async { response.chunk().await.map_err(network_error) },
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
                async { response.chunk().await.map_err(network_error) },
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
                    sink(&bounded_reply(text));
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

async fn discover_limits(
    transport: &mut Transport,
    key: &ApiKey,
    model: &str,
    cancel: &AtomicBool,
) -> Result<ModelLimits, AiError> {
    if transport.config.protocol == super::profiles::Protocol::OpenRouter {
        let catalog = transport.send(key, "/api/v1/models", None, cancel).await?;
        let mut limits=model_limits(&catalog,model)?;
        limits.context=limits.context.min(transport.config.context_tokens);
        limits.completion=limits.completion.min(transport.config.output_tokens);
        if limits.completion<2048&&limits.reasoning.as_ref().is_some_and(|reasoning|reasoning.get("max_tokens").is_some()){limits.reasoning=None;}
        return Ok(limits);
    }
    // These are explicit request ceilings, not invented model metadata/prices.
    transport.config.validate()?;
    Ok(ModelLimits {
        image_input: None,
        probe_reasoning: None,
        reasoning: models::direct_reasoning(&transport.config, model),
        context: transport.config.context_tokens,
        completion: transport.config.output_tokens,
        prompt_price: "unknown".into(),
        completion_price: "unknown".into(),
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
        prompt_budget: limits.context.saturating_sub(limits.completion).saturating_sub(1024).min(64000),
        completion_budget: limits.completion,
        prompt_price: limits.prompt_price,
        completion_price: limits.completion_price,
    })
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
        prompt_budget: limits.context.saturating_sub(limits.completion).saturating_sub(1024).min(64000),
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
    fn reasoning_prefers_medium_then_low_and_preserves_unsupported_models() {
        let mut data=metadata();
        data["data"][0]["supported_parameters"].as_array_mut().unwrap().push(json!("reasoning"));
        for (capabilities,expected) in [
            (json!({"supported_efforts":["high","medium","low"],"supports_max_tokens":true}),json!({"effort":"medium"})),
            (json!({"supported_efforts":["high","low"]}),json!({"effort":"low"})),
            (json!({"supported_efforts":null}),json!({"effort":"medium"})),
            (json!({"supported_efforts":["high"]}),Value::Null),
            (json!({}),Value::Null),
        ] {
            data["data"][0]["reasoning"]=capabilities;
            assert_eq!(model_limits(&data,"vendor/model").unwrap().reasoning.unwrap_or(Value::Null),expected);
        }
        use super::super::profiles::{ApiConfig,Protocol};
        let mut config=ApiConfig {protocol:Protocol::Compatible,endpoint:"https://api.openai.com/v1/chat/completions".into(),..Default::default()};
        assert_eq!(models::direct_reasoning(&config,"gpt-5-2025-08-07"),Some(json!({"effort":"medium"})));
        assert!(models::direct_reasoning(&config,"gpt-5-chat-latest").is_none());
        assert!(models::direct_reasoning(&config,"gpt-4.1").is_none());
        config.endpoint="https://api.xiaomimimo.com/v1/chat/completions".into();
        assert!(models::direct_reasoning(&config,"mimo-v2.6-flash").is_none());
        assert!(models::direct_reasoning(&config,"gpt-5").is_none());
    }

    #[test]
    fn editor_execution_respects_saved_thinking_choice() {
        use super::super::profiles::{ApiConfig,Protocol,Thinking};
        let mut config=ApiConfig {protocol:Protocol::Compatible,endpoint:"https://api.xiaomimimo.com/v1/chat/completions".into(),..Default::default()};
        let original=json!({"model":"mimo-v2.6-flash","messages":[],"tools":[{"type":"function","function":{"name":"get_clips"}}],"max_tokens":128000,"stream":true});
        for (thinking,mode) in [(Thinking::Off,"disabled"),(Thinking::Low,"enabled"),(Thinking::Medium,"enabled"),(Thinking::High,"enabled")] {
            config.thinking=thinking;
            let model="mimo-v2.6-flash";
            let mut body=original.clone();editor_controls(&config,model,&mut body);
            let wire=super::super::adapters::request(config.protocol,&body).unwrap();
            assert_eq!(wire["thinking"],json!({"type":mode}));
            assert_eq!(wire["tools"],original["tools"]);
            assert_eq!(wire["max_tokens"],128000);
            assert!(wire.get("reasoning_effort").is_none());
        }
        config.thinking=Thinking::ProviderDefault;
        for (endpoint,model) in [
            ("https://api.openai.com/v1/chat/completions","mimo-v2.6-flash"),
            ("https://api.xiaomimimo.com.evil.test/v1/chat/completions","mimo-v2.6-flash"),
            ("https://api.xiaomimimo.com/v1/chat/completions","another-model"),
        ] {
            let mut other=config.clone();other.endpoint=endpoint.into();
            let mut body=original.clone();editor_controls(&other,model,&mut body);
            assert_eq!(body,original);
        }
        for (protocol,endpoint) in [(Protocol::OpenAi,"https://api.openai.com/v1/chat/completions"),(Protocol::Compatible,"https://other-provider.test/chat"),(Protocol::Anthropic,"https://api.anthropic.com/v1/messages"),(Protocol::OpenRouter,"https://openrouter.ai/api/v1/chat/completions")] {
            for thinking in [Thinking::Low,Thinking::Medium,Thinking::High,Thinking::Off] {
                let mut config=config.clone();config.protocol=protocol;config.endpoint=endpoint.into();config.thinking=thinking;
                let mut body=original.clone();editor_controls(&config,"test-model",&mut body);
                let wire=super::super::adapters::request(protocol,&body).unwrap();
                let effort=thinking.effort().unwrap();
                match protocol {
                    Protocol::OpenAi|Protocol::Compatible=>assert_eq!(wire["reasoning_effort"],effort),
                    Protocol::Anthropic=>if thinking==Thinking::Off {assert_eq!(wire["thinking"]["type"],"disabled")}else{assert_eq!(wire["output_config"]["effort"],effort);assert_eq!(wire["thinking"]["type"],"adaptive")},
                    Protocol::OpenRouter=>if thinking==Thinking::Off {assert_eq!(wire["reasoning"]["enabled"],false)}else{assert_eq!(wire["reasoning"]["effort"],effort)},
                }
            }
        }
    }

    #[tokio::test]
    async fn editor_execution_body_timeout_is_not_misreported_as_connection_failure() {
        use std::io::Write;
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address=listener.local_addr().unwrap();
        let server=std::thread::spawn(move||{
            let (mut socket,_)=listener.accept().unwrap();let _=read_request(&mut socket);
            let chunk="data: {\"model\":\"vendor/model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"},\"finish_reason\":null}]}\n\n";
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 10000\r\nConnection: close\r\n\r\n{chunk}").unwrap();
            socket.flush().unwrap();
            std::thread::sleep(Duration::from_millis(300));
        });
        let received=Arc::new(AtomicBool::new(false));let seen=received.clone();
        let mut transport=mock_transport(address);
        transport.client=Client::builder().no_proxy().timeout(Duration::from_millis(150)).build().unwrap();
        transport.stream_text(Arc::new(move|text|{if text=="hello"{seen.store(true,Ordering::Release);}}));
        let response=transport.send(&ApiKey::new("synthetic-local-test-key".into()).unwrap(),"/api/v1/chat/completions",Some(&json!({"model":"vendor/model","messages":[]})),&AtomicBool::new(false)).await;
        assert!(received.load(Ordering::Acquire),"Exercise timeout after response headers and first streamed content");
        assert_eq!(response.unwrap_err(),AiError::Timeout);
        server.join().unwrap();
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
            tool_sink: None,
            round_sink:None,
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
