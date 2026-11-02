use super::{AiError, credentials};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    #[default]
    OpenRouter,
    OpenAi,
    Compatible,
    Anthropic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Thinking {
    #[default]
    #[serde(rename="default")]
    ProviderDefault,
    Off,
    Low,
    Medium,
    High,
}
impl Thinking {
    pub fn effort(self)->Option<&'static str> {
        match self {Self::ProviderDefault=>None,Self::Off=>Some("none"),Self::Low=>Some("low"),Self::Medium=>Some("medium"),Self::High=>Some("high")}
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiConfig {
    pub protocol: Protocol,
    /// Full inference endpoint, never a URL supplied by a model/tool.
    pub endpoint: String,
    /// User-configured budget for APIs without a model capability catalog.
    pub context_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub thinking: Thinking,
}
impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            protocol: Protocol::OpenRouter,
            endpoint: "https://openrouter.ai/api/v1/chat/completions".into(),
            context_tokens: 32768,
            output_tokens: 4096,
            thinking: Thinking::ProviderDefault,
        }
    }
}
impl ApiConfig {
    pub fn validate(&self) -> Result<(), AiError> {
        const MAX_SAFE_INTEGER:u64=9_007_199_254_740_991;
        if !(4096..=MAX_SAFE_INTEGER).contains(&self.context_tokens)
            || !(128..=MAX_SAFE_INTEGER).contains(&self.output_tokens)
            || self.output_tokens>=self.context_tokens {
            return Err(AiError::TokenLimits);
        }
        let url = reqwest::Url::parse(&self.endpoint).map_err(|_| AiError::Configuration)?;
        if self.endpoint.len() > 512
            || self.endpoint.trim() != self.endpoint
            || self.endpoint.chars().any(char::is_control)
            || url.scheme() != "https"
            || url.host_str().is_none()
            || url.host_str().is_some_and(|host| host.len() > 128)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || (self.protocol == Protocol::OpenRouter && self.endpoint != Self::default().endpoint)
        {
            return Err(AiError::Configuration);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub model: String,
    pub config: ApiConfig,
}
impl Profile {
    pub fn validate(&self) -> Result<(), AiError> {
        if (self.id != "legacy" && uuid::Uuid::parse_str(&self.id).is_err())
            || self.name.trim().is_empty()
            || self.name.len() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err(AiError::Configuration);
        }
        super::provider::validate_model(&self.model)?;
        self.config.validate()
    }
    pub fn credential_target(&self) -> String {
        if self.id == "legacy" {
            credentials::TARGET.into()
        } else {
            format!("Kelios/AI/Profile/{}/APIKey/v1", self.id)
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub active: Option<String>,
    pub profiles: Vec<Profile>,
}
impl Registry {
    pub fn validate(&self) -> Result<(), AiError> {
        if self.profiles.len() > 32 {
            return Err(AiError::Preferences);
        }
        let mut ids = std::collections::HashSet::new();
        for profile in &self.profiles {
            profile.validate()?;
            if !ids.insert(profile.id.clone()) {
                return Err(AiError::Preferences);
            }
        }
        if self.active.as_ref().is_some_and(|id| !ids.contains(id)) {
            return Err(AiError::Preferences);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thinking_choice_round_trips_and_old_profiles_keep_provider_default() {
        let old=serde_json::json!({"protocol":"compatible","endpoint":"https://api.xiaomimimo.com/v1/chat/completions","context_tokens":1000000,"output_tokens":128000});
        let original:ApiConfig=serde_json::from_value(old.clone()).unwrap();
        assert_eq!(original.thinking,Thinking::ProviderDefault);
        for thinking in [Thinking::ProviderDefault,Thinking::Off,Thinking::Low,Thinking::Medium,Thinking::High] {
            let mut config=original.clone();config.thinking=thinking;
            let saved=serde_json::to_vec(&config).unwrap();
            assert_eq!(serde_json::from_slice::<ApiConfig>(&saved).unwrap(),config);
        }
        let mut invalid=old;invalid["thinking"]=serde_json::json!("silently-force-max");
        assert!(serde_json::from_value::<ApiConfig>(invalid).is_err());
    }
    #[test]
    fn token_limits_accept_provider_capabilities_and_report_budget_errors_separately() {
        let mut config=ApiConfig {protocol:Protocol::Compatible,endpoint:"https://api.xiaomimimo.com/v1/chat/completions".into(),context_tokens:1_000_000,output_tokens:128_000,..Default::default()};
        assert!(config.validate().is_ok());
        let request=super::super::adapters::request(config.protocol,&serde_json::json!({"model":"mimo-v2.6-flash","messages":[],"max_tokens":config.output_tokens})).unwrap();
        assert_eq!(request["max_tokens"],128000);
        config.context_tokens=200000;assert!(config.validate().is_ok(),"Do not require output to be below half the context window");
        config.output_tokens=config.context_tokens;assert_eq!(config.validate(),Err(AiError::TokenLimits));
        assert!(!AiError::TokenLimits.message().contains("API key"));
        config.output_tokens=128000;config.endpoint="http://invalid.test".into();assert_eq!(config.validate(),Err(AiError::Configuration));
    }
    #[test]
    fn endpoints_are_explicit_https_without_embedded_secrets() {
        let mut config = ApiConfig::default();
        assert!(config.validate().is_ok());
        config.protocol = Protocol::Compatible;
        for endpoint in [
            "http://example.com/v1/chat/completions",
            "https://key@example.com/chat",
            "https://example.com/chat?key=secret",
            "https://example.com/chat#secret",
            "https://example.com/ch\nat",
        ] {
            config.endpoint = endpoint.into();
            assert!(config.validate().is_err());
        }
        config.endpoint = "https://api.xiaomimimo.com/v1/chat/completions".into();
        assert!(config.validate().is_ok());
    }
    #[test]
    fn profile_credentials_are_isolated() {
        let profile = |id: &str| Profile {
            id: id.into(),
            name: "Model".into(),
            model: "gpt-test".into(),
            config: ApiConfig::default(),
        };
        assert_ne!(
            profile("legacy").credential_target(),
            profile("e186172a-21a1-48fd-adf9-ff3721658827").credential_target()
        );
        assert!(
            Registry {
                active: Some("missing".into()),
                profiles: vec![]
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn registry_rejects_duplicate_ids_and_secret_fields() {
        let profile = Profile {
            id: "legacy".into(),
            name: "Model".into(),
            model: "claude-test".into(),
            config: Default::default(),
        };
        assert!(
            Registry {
                active: Some("legacy".into()),
                profiles: vec![profile.clone(), profile]
            }
            .validate()
            .is_err()
        );
        assert!(
            serde_json::from_value::<Registry>(
                serde_json::json!({"active":null,"profiles":[],"api_key":"secret"})
            )
            .is_err()
        );
        assert!(serde_json::from_value::<ApiConfig>(serde_json::json!({"protocol":"compatible","endpoint":"https://example.com/chat","context_tokens":32768,"output_tokens":4096,"api_key":"secret"})).is_err());
    }
}
