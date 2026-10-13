//! Provider-neutral timestamped transcription contract, OpenAI-compatible wire
//! adapter. Claude Messages has no assumed audio-transcription endpoint.
use super::{
    AiError,
    credentials::ApiKey,
    profiles::{ApiConfig, Protocol},
    provider,
};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

fn endpoint(config: &ApiConfig) -> Result<String, AiError> {
    config.validate()?;
    if config.protocol == Protocol::Anthropic {
        return Err(AiError::UnsupportedModel);
    }
    let mut url = reqwest::Url::parse(&config.endpoint).map_err(|_| AiError::Configuration)?;
    let path = url
        .path()
        .strip_suffix("/chat/completions")
        .ok_or(AiError::Configuration)?;
    let path = format!("{path}/audio/transcriptions");
    url.set_path(&path);
    Ok(url.to_string())
}
fn multipart(model: &str, wav: &[u8], boundary: &str) -> Result<Vec<u8>, AiError> {
    provider::validate_model(model)?;
    if wav.len() < 44
        || wav.len() > 3_840_044
        || !wav.starts_with(b"RIFF")
        || &wav[8..12] != b"WAVE"
    {
        return Err(AiError::TooLarge);
    }
    let mut data = Vec::new();
    for (name, value) in [
        ("model", model),
        ("response_format", "verbose_json"),
        ("timestamp_granularities[]", "word"),
    ] {
        data.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    data.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"approved-range.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    data.extend_from_slice(wav);
    data.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Ok(data)
}
pub fn reconcile(
    value: &Value,
    source_start: u64,
    source_end: u64,
    ticks: u32,
) -> Result<Value, AiError> {
    let words = value["words"]
        .as_array()
        .filter(|w| w.len() <= 2000)
        .ok_or(AiError::UnsupportedModel)?;
    let mut mapped = Vec::new();
    let mut previous = 0.0;
    let mut bytes = 0usize;
    for word in words {
        let text = word["word"]
            .as_str()
            .filter(|text| !text.trim().is_empty() && !text.chars().any(|c| c.is_control()))
            .ok_or(AiError::Malformed)?;
        bytes += text.len();
        if bytes > 16384 {
            return Err(AiError::TooLarge);
        }
        let start = word["start"].as_f64().ok_or(AiError::Malformed)?;
        let end = word["end"].as_f64().ok_or(AiError::Malformed)?;
        if !start.is_finite() || !end.is_finite() || start < previous || end <= start || start < 0.0
        {
            return Err(AiError::Malformed);
        }
        let a = source_start
            .checked_add((start * f64::from(ticks)).round() as u64)
            .ok_or(AiError::Malformed)?;
        let b = source_start
            .checked_add((end * f64::from(ticks)).round() as u64)
            .ok_or(AiError::Malformed)?;
        if a >= b || b > source_end {
            return Err(AiError::Malformed);
        }
        previous = end;
        mapped.push(json!({"text":text,"source_start":a.to_string(),"source_end":b.to_string()}));
    }
    Ok(
        json!({"kind":"provider_transcription","words":mapped,"alignment":"provider_reported_not_human_verified","limitations":"ASR may hallucinate or mistime words. Not evidence of a mistake; review text and timings before cuts."}),
    )
}
pub async fn transcribe(
    config: &ApiConfig,
    key: &ApiKey,
    model: &str,
    wav: Vec<u8>,
    start: u64,
    end: u64,
    ticks: u32,
    cancel: &AtomicBool,
) -> Result<Value, AiError> {
    let url = endpoint(config)?;
    let boundary = format!("kelios-{}", uuid::Uuid::new_v4());
    let payload = multipart(model, &wav, &boundary)?;
    let client = provider::client()?;
    let mut response = provider::cancelable(
        async {
            client
                .post(url)
                .bearer_auth(key.expose())
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(payload)
                .send()
                .await
                .map_err(|_| AiError::Connection)
        },
        cancel,
    )
    .await?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            401 => AiError::InvalidKey,
            402 => AiError::Credits,
            400 | 404 | 415 | 422 => AiError::UnsupportedModel,
            _ => AiError::Connection,
        });
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = provider::cancelable(
        async { response.chunk().await.map_err(|_| AiError::Connection) },
        cancel,
    )
    .await?
    {
        if bytes.len() + chunk.len() > 512 * 1024 {
            return Err(AiError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| AiError::Malformed)?;
    reconcile(&value, start, end, ticks)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps_are_bounded_and_explicitly_inferred() {
        let good = json!({"words":[{"word":"hello","start":0.0,"end":0.5}]});
        let mapped = reconcile(&good, 1_000_000, 2_000_000, 1_000_000).unwrap();
        assert_eq!(mapped["words"][0]["source_start"], "1000000");
        assert_eq!(mapped["alignment"], "provider_reported_not_human_verified");
        assert!(reconcile(&good, 0, 100_000, 1_000_000).is_err());
        assert!(reconcile(&json!({"text":"no timings"}), 0, 1_000_000, 1_000_000).is_err());
    }
    #[test]
    fn claude_audio_is_not_assumed_supported() {
        let mut config = ApiConfig::default();
        config.protocol = Protocol::Anthropic;
        config.endpoint = "https://api.anthropic.com/v1/messages".into();
        assert!(matches!(endpoint(&config), Err(AiError::UnsupportedModel)));
    }
    #[test]
    fn explicit_empty_word_list_is_silence_not_an_invented_caption() {
        assert_eq!(reconcile(&json!({"words":[]}),0,1000000,1000000).unwrap()["words"],json!([]));
        assert!(reconcile(&json!({"text":"unsupported untimed response"}),0,1000000,1000000).is_err());
    }
}
