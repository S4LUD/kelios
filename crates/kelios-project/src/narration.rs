//! Stable, model-specific voice identities shared by the editor and worker.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
pub struct NarrationVoice {
    pub id: &'static str,
    pub name: &'static str,
    pub speaker: u8,
}

pub const NARRATION_VOICES: [NarrationVoice; 11] = [
    NarrationVoice {
        id: "af",
        name: "Blended · American female",
        speaker: 0,
    },
    NarrationVoice {
        id: "af_bella",
        name: "Bella · American female",
        speaker: 1,
    },
    NarrationVoice {
        id: "af_nicole",
        name: "Nicole · American female",
        speaker: 2,
    },
    NarrationVoice {
        id: "af_sarah",
        name: "Sarah · American female",
        speaker: 3,
    },
    NarrationVoice {
        id: "af_sky",
        name: "Sky · American female",
        speaker: 4,
    },
    NarrationVoice {
        id: "am_adam",
        name: "Adam · American male",
        speaker: 5,
    },
    NarrationVoice {
        id: "am_michael",
        name: "Michael · American male",
        speaker: 6,
    },
    NarrationVoice {
        id: "bf_emma",
        name: "Emma · British female",
        speaker: 7,
    },
    NarrationVoice {
        id: "bf_isabella",
        name: "Isabella · British female",
        speaker: 8,
    },
    NarrationVoice {
        id: "bm_george",
        name: "George · British male",
        speaker: 9,
    },
    NarrationVoice {
        id: "bm_lewis",
        name: "Lewis · British male",
        speaker: 10,
    },
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NarrationOptions {
    pub voice_id: String,
    pub speed_percent: u16,
}
impl Default for NarrationOptions {
    fn default() -> Self {
        Self {
            voice_id: "af_bella".into(),
            speed_percent: 100,
        }
    }
}
impl NarrationOptions {
    pub fn validate(&self) -> Result<u8, String> {
        if !(75..=150).contains(&self.speed_percent) {
            return Err("Choose a speaking speed between 0.75× and 1.5×.".into());
        }
        NARRATION_VOICES
            .iter()
            .find(|voice| voice.id == self.voice_id)
            .map(|voice| voice.speaker)
            .ok_or_else(|| "Choose one of the available English voices.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_matches_the_packaged_kokoro_speaker_order() {
        for (index, voice) in NARRATION_VOICES.iter().enumerate() {
            assert_eq!(
                NarrationOptions {
                    voice_id: voice.id.into(),
                    speed_percent: 100
                }
                .validate()
                .unwrap(),
                index as u8
            );
        }
        assert_eq!(NarrationOptions::default().validate().unwrap(), 1);
    }
    #[test]
    fn unsupported_voices_speeds_and_tone_fields_fail_closed() {
        assert!(
            NarrationOptions {
                voice_id: "../voice".into(),
                speed_percent: 100
            }
            .validate()
            .is_err()
        );
        for speed_percent in [0, 74, 151, u16::MAX] {
            assert!(
                NarrationOptions {
                    speed_percent,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            serde_json::from_str::<NarrationOptions>(
                r#"{"voice_id":"af_bella","speed_percent":100,"tone":"happy"}"#
            )
            .is_err()
        );
    }
}
