mod adapters;
mod editing_instructions;
pub mod transcription;
mod streaming;
pub mod credentials;
pub mod diagnostics;
pub mod planner;
pub mod profiles;
pub mod provider;

use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiError {
    SecureStore,
    Configuration,
    TokenLimits,
    Preferences,
    InvalidKey,
    Credits,
    UnsupportedModel,
    PrivacyRoute,
    RouteUnavailable,
    Truncated,
    Connection,
    Timeout,
    Canceled,
    Busy,
    Malformed,
    IncompleteStream,
    InvalidToolResponse,
    EmptyResponse,
    ToolArguments,
    ToolUnavailable,
    ToolLimit,
    TooLarge,
    Budget,
    Refused,
}
impl AiError {
    /// Connection-test wording must not leak into an actual editing request.
    pub fn request_message(self) -> &'static str {
        match self {
            Self::Timeout => "The AI provider request timed out before completing its response. No project edits were applied.",
            Self::Connection => "The AI provider connection failed before its response completed. No project edits were applied.",
            Self::Canceled => "The AI request was canceled. No project edits were applied.",
            Self::ToolLimit => "The model kept using tools without finishing the request. No project edits were applied. Try again or choose another model.",
            Self::Malformed => "The model returned an incomplete or invalid response, so the request could not finish. No project edits were applied.",
            _ => self.message(),
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::SecureStore => "secure_store",
            Self::Configuration => "configuration",
            Self::TokenLimits => "token_limits",
            Self::Preferences => "preferences",
            Self::InvalidKey => "invalid_key",
            Self::Credits => "credits",
            Self::UnsupportedModel => "unsupported_model",
            Self::PrivacyRoute => "privacy_route",
            Self::RouteUnavailable => "route_unavailable",
            Self::Truncated => "truncated",
            Self::Connection => "connection",
            Self::Timeout => "timeout",
            Self::Canceled => "canceled",
            Self::Busy => "busy",
            Self::Malformed => "malformed",
            Self::IncompleteStream => "incomplete_stream",
            Self::InvalidToolResponse => "invalid_tool_response",
            Self::EmptyResponse => "empty_response",
            Self::ToolArguments => "tool_arguments",
            Self::ToolUnavailable => "tool_unavailable",
            Self::ToolLimit => "tool_limit",
            Self::TooLarge => "too_large",
            Self::Budget => "budget",
            Self::Refused => "refused",
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::IncompleteStream => "The provider closed the response stream before its completion event. No project edits were applied.",
            Self::InvalidToolResponse => "The model returned an invalid tool-call structure. No project edits were applied.",
            Self::EmptyResponse => "The model ended its response without an answer or tool call. No project edits were applied.",
            Self::SecureStore => {
                "Windows Credential Manager is unavailable. No plaintext fallback was used."
            }
            Self::Configuration => {
                "Enter a valid HTTPS inference endpoint, model ID and API key before testing."
            }
            Self::TokenLimits => "Invalid token limits. Context must be at least 4,096 tokens, output at least 128 tokens and smaller than context. Use whole numbers within JavaScript's safe integer range.",
            Self::Preferences => {
                "Could not read or save the model preference. A key already saved in Credential Manager is unchanged; retry saving the model."
            }
            Self::InvalidKey => "The provider rejected this API key. Replace it and test again.",
            Self::Credits => {
                "The provider could not authorize usage. Check account credits or key limits."
            }
            Self::UnsupportedModel => {
                "This model is unavailable or does not support the required text/tool-call contract."
            }
            Self::PrivacyRoute => {
                "The provider found no route matching your account data/privacy policy. Check your provider account settings."
            }
            Self::RouteUnavailable => {
                "No available endpoint or model route matched this request. Check the endpoint, model availability and account settings."
            }
            Self::Truncated => {
                "The model exhausted its output budget before completing the response. No edits were applied."
            }
            Self::Connection => "AI provider connection failed. No editor changes were applied.",
            Self::Timeout => {
                "Connection test timed out. Already accepted requests may still incur provider charges."
            }
            Self::Canceled => "Connection test canceled. Already sent requests cannot be recalled.",
            Self::Busy => "An AI request is already running.",
            Self::Malformed => {
                "The provider returned an incomplete or invalid response."
            }
            Self::ToolArguments => "The model supplied invalid editor-tool arguments. No changes were applied.",
            Self::ToolUnavailable => "The model called an unavailable editor tool. No changes were applied.",
            Self::ToolLimit => "The model could not produce a valid edit within this request’s tool limits.",
            Self::TooLarge => "The provider response exceeded the native size limit.",
            Self::Budget => {
                "The model's context, token or pricing limits could not be verified safely."
            }
            Self::Refused => {
                "The model refused the request or requested an unavailable capability. No edits were applied."
            }
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingPolicy {
    #[default]
    Strict,
    Standard,
}
impl RoutingPolicy {
    pub fn parameters(self) -> serde_json::Value {
        match self {
            Self::Strict => {
                serde_json::json!({"require_parameters":true,"data_collection":"deny","zdr":true,"allow_fallbacks":true})
            }
            Self::Standard => serde_json::json!({}),
        }
    }
}
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionPreferences {
    pub model: String,
    #[serde(default)]
    pub routing_policy: RoutingPolicy,
}
#[derive(Clone, Serialize)]
pub struct Qualification {
    pub image_input: Option<bool>,
    pub reasoning: Option<serde_json::Value>,
    pub routing_policy: RoutingPolicy,
    pub model: String,
    pub providers: Vec<String>,
    pub context_length: u64,
    pub prompt_budget: u64,
    pub completion_budget: u64,
    pub prompt_price: String,
    pub completion_price: String,
}
pub struct RunningTest {
    pub id: String,
    pub cancel: Arc<AtomicBool>,
    pub started: bool,
    pub created: Instant,
}
#[derive(Default)]
pub struct AiRuntime {
    pub profiles: Vec<profiles::Profile>,
    pub active_profile: Option<String>,
    pub config: profiles::ApiConfig,
    pub routing_policy: RoutingPolicy,
    pub loaded: bool,
    pub model: String,
    pub has_key: bool,
    pub generation: u64,
    pub running: Option<RunningTest>,
    pub qualified: Option<(Qualification, Instant)>,
    pub last_error: Option<AiError>,
}
impl AiRuntime {
    pub fn credential_target(&self) -> String {
        self.profiles
            .iter()
            .find(|p| Some(&p.id) == self.active_profile.as_ref())
            .map(profiles::Profile::credential_target)
            .unwrap_or_else(|| credentials::TARGET.into())
    }
    pub fn invalidate(&mut self) {
        if let Some(test) = self.running.take() {
            test.cancel.store(true, Ordering::Release);
        }
        self.qualified = None;
        self.last_error = None;
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_default_to_strict_and_unknown_modes_are_rejected() {
        let prefs: ConnectionPreferences =
            serde_json::from_value(serde_json::json!({"model":"vendor/model"})).unwrap();
        assert_eq!(prefs.routing_policy, RoutingPolicy::Strict);
        assert!(
            serde_json::from_value::<ConnectionPreferences>(
                serde_json::json!({"model":"vendor/model","routing_policy":"anything"})
            )
            .is_err()
        );
    }
    #[test]
    fn configuration_invalidation_cancels_owned_work_and_never_persists_qualification() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut runtime = AiRuntime {
            model: "vendor/model".into(),
            has_key: true,
            running: Some(RunningTest {
                id: "owned".into(),
                cancel: cancel.clone(),
                started: true,
                created: Instant::now(),
            }),
            ..Default::default()
        };
        runtime.invalidate();
        assert!(cancel.load(Ordering::Acquire));
        assert!(runtime.running.is_none());
        assert!(runtime.qualified.is_none());
        assert_eq!(runtime.status().state, "configured");
        let prefs = ConnectionPreferences {
            routing_policy: RoutingPolicy::Strict,
            model: "vendor/model".into(),
        };
        assert_eq!(
            serde_json::to_value(prefs).unwrap(),
            serde_json::json!({"model":"vendor/model","routing_policy":"strict"})
        );
    }
    #[test]
    fn stale_qualification_never_claims_a_ready_connection_and_preferences_reject_secrets() {
        let q = Qualification {
            image_input:None,
            routing_policy: RoutingPolicy::Strict,
            reasoning: None,
            model: "vendor/model".into(),
            providers: vec!["Mock".into()],
            context_length: 32000,
            prompt_budget: 16000,
            completion_budget: 4096,
            prompt_price: "0.1".into(),
            completion_price: "0.1".into(),
        };
        let mut runtime = AiRuntime {
            model: q.model.clone(),
            has_key: true,
            qualified: Some((
                q,
                std::time::Instant::now() - std::time::Duration::from_secs(3601),
            )),
            ..Default::default()
        };
        assert_eq!(runtime.status().state, "configured");
        assert!(runtime.status().qualification.is_none());
        runtime.has_key = false;
        assert_eq!(runtime.status().state, "not_configured");
        assert!(
            serde_json::from_value::<ConnectionPreferences>(
                serde_json::json!({"model":"vendor/model","api_key":"never persist"})
            )
            .is_err()
        );
    }
}

#[derive(Serialize)]
pub struct ConnectionStatus {
    pub profiles: Vec<profiles::Profile>,
    pub active_profile: Option<String>,
    pub config: profiles::ApiConfig,
    pub routing_policy: RoutingPolicy,
    pub model: String,
    pub has_key: bool,
    pub state: &'static str,
    pub message: &'static str,
    pub qualification: Option<Qualification>,
}
impl AiRuntime {
    pub fn status(&self) -> ConnectionStatus {
        // A capability probe is not permanent model qualification.
        let qualified = self.qualified.as_ref().filter(|(q, at)| {
            at.elapsed().as_secs() < 3600 && q.routing_policy == self.routing_policy
        });
        let (state, message) = if self.running.is_some() {
            (
                "verifying",
                "Verifying key, model and a two-round tool call…",
            )
        } else if let Some(error) = self.last_error {
            ("error", error.message())
        } else if !self.has_key || self.model.is_empty() {
            (
                "not_configured",
                "Add a model profile with an endpoint and API key.",
            )
        } else if qualified.is_some() {
            (
                "connection_verified",
                "Connection probe passed. Editor changes always require your review and Apply.",
            )
        } else {
            ("configured", "Model saved. Send a message to use it.")
        };
        ConnectionStatus {
            profiles: self.profiles.clone(),
            active_profile: self.active_profile.clone(),
            config: self.config.clone(),
            routing_policy: self.routing_policy,
            model: self.model.clone(),
            has_key: self.has_key,
            state,
            message,
            qualification: qualified.map(|(q, _)| q.clone()),
        }
    }
}
