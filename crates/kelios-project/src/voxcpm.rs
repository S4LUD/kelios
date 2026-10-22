//! Options shared by the UI and native offline worker; never stored in a project.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum VoxCpmMode { #[default] Narration, Design, Clone, Ultimate }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoxCpmOptions {
    pub mode: VoxCpmMode,
    #[serde(default)] pub description: String,
    #[serde(default)] pub reference_id: Option<String>,
    #[serde(default)] pub reference_text: String,
    #[serde(default)] pub consent: bool,
}
impl VoxCpmOptions {
    pub const DESCRIPTION_MAX_CHARS: usize = 500;
    pub const REFERENCE_MAX_CHARS: usize = 4000;
    pub fn validate_description(description:&str)->Result<(),String> {
        if description.chars().count()>Self::DESCRIPTION_MAX_CHARS {
            return Err("Shorten the voice description or delivery guidance to 500 characters or fewer.".into());
        }
        if description.chars().any(|c|c.is_control() || matches!(c,'('|')')) {
            return Err("Remove line breaks, tabs, parentheses and other control characters from the voice description or delivery guidance.".into());
        }
        Ok(())
    }
    pub fn validate_reference_text(text:&str)->Result<(),String> {
        if text.chars().count()>Self::REFERENCE_MAX_CHARS {
            return Err("Shorten the reference transcript to 4,000 characters or fewer.".into());
        }
        if text.chars().any(|c|c.is_control() && !c.is_whitespace()) {
            return Err("Remove unsupported control characters from the reference transcript.".into());
        }
        Ok(())
    }
    pub fn validate(&self)->Result<(),String> {
        use VoxCpmMode::*;
        Self::validate_description(&self.description)?;
        Self::validate_reference_text(&self.reference_text)?;
        if self.mode==Design && self.description.trim().is_empty() {return Err("Describe the voice you want to create.".into());}
        if matches!(self.mode,Clone|Ultimate) {
            if !self.consent {return Err("Confirm that you own this voice or have permission to clone it.".into());}
            if self.reference_id.as_ref().is_none_or(|id|id.len()!=36 || !id.chars().all(|c|c.is_ascii_hexdigit() || c=='-')) {
                return Err("Choose a local voice reference clip.".into());
            }
        } else if self.reference_id.is_some() {return Err("Reference audio is only used in cloning modes.".into());}
        if self.mode==Ultimate && self.reference_text.trim().is_empty() {return Err("Enter the exact words spoken in the reference clip.".into());}
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn guidance_limits_count_unicode_and_report_actionable_reasons() {
        assert!(VoxCpmOptions::validate_description(&"声".repeat(500)).is_ok());
        assert!(VoxCpmOptions::validate_description(&"声".repeat(501)).unwrap_err().contains("500 characters"));
        for text in ["Warm\nGentle","Warm\r\nGentle","Warm\tGentle","Warm (gentle)","Warm\0"] {
            assert!(VoxCpmOptions::validate_description(text).unwrap_err().contains("Remove"));
            let options=VoxCpmOptions{mode:VoxCpmMode::Design,description:text.into(),..Default::default()};
            assert_eq!(options.validate(),VoxCpmOptions::validate_description(text));
        }
        assert!(VoxCpmOptions::validate_description("Warm, gentle storyteller, slower pace").is_ok());
        assert!(VoxCpmOptions::validate_reference_text(&"声".repeat(4000)).is_ok());
        assert!(VoxCpmOptions::validate_reference_text(&"声".repeat(4001)).unwrap_err().contains("4,000"));
        assert!(VoxCpmOptions::validate_reference_text("First sentence.\nSecond sentence.").is_ok());
        assert!(VoxCpmOptions::validate_reference_text("invalid\0").is_err());
    }
    #[test] fn modes_require_explicit_reference_consent_and_transcript() {
        assert!(VoxCpmOptions::default().validate().is_ok());
        let mut o=VoxCpmOptions{mode:VoxCpmMode::Ultimate,..Default::default()};
        assert!(o.validate().is_err());
        o.reference_id=Some("12345678-1234-1234-1234-123456789abc".into());o.consent=true;
        assert!(o.validate().is_err());o.reference_text="Kamusta ka?".into();assert!(o.validate().is_ok());
        o.mode=VoxCpmMode::Design;o.reference_id=None;assert!(o.validate().is_err());
        o.description="Warm, gentle storyteller".into();assert!(o.validate().is_ok());
    }
}
