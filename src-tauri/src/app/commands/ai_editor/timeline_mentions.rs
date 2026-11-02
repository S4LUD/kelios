use super::*;

/// User-selected references, never file paths, evidence grants or edit authority.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TimelineMention {
    pub(super) id: String,
    pub(super) label: String,
}

pub(super) fn valid(items: &[TimelineMention]) -> bool {
    let mut seen = std::collections::HashSet::new();
    items.len() <= 16
        && items.iter().all(|item| {
            !item.id.is_empty()
                && item.id.len() <= 512
                && !item.label.trim().is_empty()
                && item.label.chars().count() <= 160
                && item.label.len() <= 640
                && !item.id.chars().any(char::is_control)
                && !item.label.chars().any(char::is_control)
                && !item.label.contains(['\\', '/'])
                && seen.insert(&item.id)
        })
}

pub(super) fn resolve(
    project: &ProjectManifest,
    items: &[TimelineMention],
) -> Result<serde_json::Value, String> {
    if !valid(items) {
        return Err("Invalid timeline attachments. Attach up to 16 distinct items.".into());
    }
    let mut resolved = Vec::new();
    for item in items {
        if let Some((track, clip)) = project.tracks.iter().find_map(|track| {
            track
                .clips
                .iter()
                .find(|clip| clip.id == item.id)
                .map(|clip| (track, clip))
        }) {
            let mut ordered = track.clips.iter().collect::<Vec<_>>();
            ordered.sort_by_key(|clip| (clip.timeline_start_ticks, clip.id.as_str()));
            resolved.push(serde_json::json!({"reference":item.label,"kind":"clip","id":clip.id,"track_id":track.id,"track_kind":track.kind,
                "timeline_ordinal":ordered.iter().position(|c|c.id==clip.id).unwrap()+1,"asset_id":clip.asset_id,
                "asset_kind":project.assets.iter().find(|a|a.id==clip.asset_id).map(|a|a.kind),
                "start_ticks":clip.timeline_start_ticks.to_string(),"end_ticks":clip.timeline_start_ticks.saturating_add(clip.duration_ticks).to_string()}));
        } else if let Some((transcript, segment)) =
            item.id.strip_prefix("caption-segment:").and_then(|id| {
                project
                    .transcripts
                    .iter()
                    .find_map(|t| t.segments.iter().find(|s| s.id == id).map(|s| (t, s)))
            })
        {
            resolved.push(serde_json::json!({"reference":item.label,"kind":"caption","id":item.id,"transcript":transcript.id,"segment":segment.id,
                "source_track_id":transcript.source_track_id,"start_ticks":segment.start_ticks.to_string(),"end_ticks":segment.end_ticks.to_string()}));
        } else {
            return Err(format!("Attached item ‘{}’ is no longer on the timeline. Remove or replace the attachment.",item.label));
        }
    }
    Ok(serde_json::json!(resolved))
}

#[cfg(test)]
mod timeline_mention_tests {
    use super::*;
    #[test]
    fn exact_attachment_ids_survive_duplicate_labels_moves_and_reject_removed_or_library_items() {
        let mut project = ProjectManifest::new("private-project", 6.0, 30);
        project.add_recording_track(TrackKind::Screen, "private-source.mp4");
        let mut second = project.tracks[0].clips[0].clone();
        second.id = "second".into();
        second.timeline_start_ticks = 3_000_000;
        project.tracks[0].clips.push(second);
        let refs = vec![
            TimelineMention {
                id: project.tracks[0].clips[0].id.clone(),
                label: "same.png".into(),
            },
            TimelineMention {
                id: "second".into(),
                label: "same.png".into(),
            },
        ];
        let result = resolve(&project, &refs).unwrap();
        assert_ne!(result[0]["id"], result[1]["id"]);
        assert!(
            !result.to_string().contains("private-source")
                && !result.to_string().contains("private-project")
        );
        project.tracks[0].clips[1].timeline_start_ticks = 1_000_000;
        assert_eq!(
            resolve(&project, &refs).unwrap()[1]["start_ticks"],
            "1000000"
        );
        project.tracks[0].clips.pop();
        assert!(resolve(&project, &refs).is_err());
        assert!(resolve(
            &project,
            &[TimelineMention {
                id: project.assets[0].id.clone(),
                label: "library".into()
            }]
        )
        .is_err());
        assert!(!valid(&[refs[0].clone(), refs[0].clone()]));
        assert!(serde_json::from_value::<TimelineMention>(
            serde_json::json!({"id":"x","label":"x","path":"C:/secret","approved":true})
        )
        .is_err());
    }
    #[test]
    fn caption_attachments_expose_identity_and_timing_without_sending_caption_text() {
        let mut project = ProjectManifest::new("private", 6.0, 30);
        project.transcripts.push(TranscriptTrack {
            id: "captions".into(),
            language: "en".into(),
            source_track_id: None,
            segments: vec![TranscriptSegment {
                id: "line".into(),
                start_ticks: 1_000_000,
                end_ticks: 2_000_000,
                linked_media: false,
                words: vec![TranscriptWord {
                    id: "word".into(),
                    text: "PRIVATE_CAPTION".into(),
                    start_ticks: 1_000_000,
                    end_ticks: 2_000_000,
                }],
            }],
        });
        let result = resolve(
            &project,
            &[TimelineMention {
                id: "caption-segment:line".into(),
                label: "Caption 1".into(),
            }],
        )
        .unwrap();
        assert_eq!(result[0]["segment"], "line");
        assert_eq!(result[0]["start_ticks"], "1000000");
        assert!(!result.to_string().contains("PRIVATE_CAPTION"));
    }
}
