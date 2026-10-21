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
    pub fn validate(&self)->Result<(),String> {
        use VoxCpmMode::*;
        if self.description.chars().count()>500 || self.description.chars().any(|c|c.is_control() || matches!(c,'('|')')) {
            return Err("Use up to 500 characters for the voice description, without parentheses or line breaks.".into());
        }
        if self.reference_text.chars().count()>4000 || self.reference_text.chars().any(|c|c.is_control() && !c.is_whitespace()) {
            return Err("Use up to 4,000 characters for the reference transcript.".into());
        }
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
