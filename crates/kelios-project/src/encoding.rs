use std::io::{self, Write};

// Shared by the recorder, editor, cache and recovery paths. Legacy pretty
// documents must remain readable; new saves use compact JSON without dropping
// waveform peaks, interaction events, timings or edits.
pub const MAX_PROJECT_MANIFEST_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_PROJECT_CACHE_BYTES: usize = MAX_PROJECT_MANIFEST_BYTES + 1024 * 1024;

pub fn serialize_bounded_json<T: serde::Serialize>(
    value: &T,
    maximum: usize,
) -> Result<Vec<u8>, serde_json::Error> {
    struct BoundedWriter {
        bytes: Vec<u8>,
        maximum: usize,
    }
    impl Write for BoundedWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > self.maximum.saturating_sub(self.bytes.len()) {
                return Err(io::Error::other(
                    "project metadata exceeds the supported size limit",
                ));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut writer = BoundedWriter {
        bytes: Vec::new(),
        maximum,
    };
    serde_json::to_writer(&mut writer, value)?;
    Ok(writer.bytes)
}

pub fn encode_manifest(project: &super::ProjectManifest) -> Result<Vec<u8>, serde_json::Error> {
    serialize_bounded_json(project, MAX_PROJECT_MANIFEST_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_serialization_preserves_data_and_fails_before_exceeding_cap() {
        let value = serde_json::json!({"text":"Unicode ✓","peaks":[[-32767,32767],[0,1]]});
        let expected = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            serialize_bounded_json(&value, expected.len()).unwrap(),
            expected
        );
        assert!(serialize_bounded_json(&value, expected.len() - 1).is_err());
        assert!(serialize_bounded_json(&value, 0).is_err());
    }
    #[test]
    fn full_length_waveform_and_interactions_survive_compact_roundtrip() {
        use crate::*;
        let mut project = ProjectManifest::new("long-recording", 65.0 * 60.0, 60);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::SystemAudio, "system-audio.wav");
        project.set_track_waveform(
            TrackKind::SystemAudio,
            AudioWaveform {
                points_per_second: 50,
                peaks: vec![WaveformPeak(-32767, 32767); 195000],
            },
        );
        project.interactions = (0..35_000)
            .map(|index| InteractionEvent {
                at_ticks: index * 100_000,
                kind: InteractionKind::CursorMove,
                x: 5000,
                y: 5000,
                cursor: CursorAppearance::Arrow,
            })
            .collect();
        let encoded = encode_manifest(&project).unwrap();
        assert_eq!(decode_manifest(&encoded, "legacy").unwrap(), project);
        let legacy = serde_json::to_vec_pretty(&project).unwrap();
        assert!(legacy.len() > 8 * 1024 * 1024);
        assert!(encoded.len() < legacy.len());
    }
}
