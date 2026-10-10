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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiConfig {
    pub protocol: Protocol,
    /// Full inference endpoint, never a URL supplied by a model/tool.
    pub endpoint: String,
    /// User-configured budget for APIs without a model capability catalog.
    pub context_tokens: u64,
    pub output_tokens: u64,
}
impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            protocol: Protocol::OpenRouter,
            endpoint: "https://openrouter.ai/api/v1/chat/completions".into(),
            context_tokens: 32768,
            output_tokens: 4096,
        }
    }
}
impl ApiConfig {
    pub fn validate(&self) -> Result<(), AiError> {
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
            || !(4096..=1_000_000).contains(&self.context_tokens)
            || !(128..=16384).contains(&self.output_tokens)
            || self.output_tokens >= self.context_tokens / 2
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
