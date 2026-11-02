//! Bundled editor playbooks. No paths, downloads, user-authored instructions or authority.
use super::*;
const VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditingSkill {
    TimelineEditing,
    CaptionAlignment,
    AudioCleanup,
    VisualEditing,
    Narration,
    ExportPreparation,
}
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditingSkillRead {
    pub skill: EditingSkill,
}

impl EditingSkill {
    fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::TimelineEditing => ("timeline_editing", "Trim, move, extend, link, split and pause timeline items without disturbing unrelated tracks.", include_str!("../skills/timeline-editing.md")),
            Self::CaptionAlignment => ("caption_alignment", "Align images to captions or measured spoken phrases; caption timing and word highlighting.", include_str!("../skills/caption-alignment.md")),
            Self::AudioCleanup => ("audio_cleanup", "Clean spoken audio using measured quiet gaps, gain, fades and existing enhancement workflows.", include_str!("../skills/audio-cleanup.md")),
            Self::VisualEditing => ("visual_editing", "Inspect exact frames and adjust canvas, framing, transitions, blur and visual style.", include_str!("../skills/visual-editing.md")),
            Self::Narration => ("narration", "Prepare narration, voice cloning and caption word-sync using existing local workflows.", include_str!("../skills/narration.md")),
            Self::ExportPreparation => ("export_preparation", "Prepare project output settings and offer the appropriate existing export workflow.", include_str!("../skills/export-preparation.md")),
        }
    }
}
pub fn editing_skill_catalog() -> Value {
    use EditingSkill::*;
    json!([
        TimelineEditing,
        CaptionAlignment,
        AudioCleanup,
        VisualEditing,
        Narration,
        ExportPreparation
    ]
    .map(|skill| {
        let (id, description, _) = skill.info();
        json!({"id":id,"version":VERSION,"description":description})
    }))
}
pub(super) fn load(skill: EditingSkill) -> Value {
    let (id, description, instructions) = skill.info();
    json!({"skill":id,"version":VERSION,"description":description,"instructions":instructions,"saved_project_changed":false})
}
