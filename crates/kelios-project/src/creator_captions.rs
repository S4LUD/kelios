//! Whole-track transcription planning in source time, with words reconciled
//! into the edited timeline. No provider, credentials or project mutation.
use super::*;

#[derive(Clone, Debug)]
pub struct CaptionChunk {
    pub clip: TimelineClip,
    pub start: u64,
    pub end: u64,
}
pub fn caption_chunks(
    project: &ProjectManifest,
    track_id: &str,
) -> Result<Vec<CaptionChunk>, String> {
    project.validate().map_err(|e| e.to_string())?;
    let track = project
        .tracks
        .iter()
        .find(|t| {
            t.id == track_id
                && matches!(
                    t.kind,
                    TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::GeneratedVoice
                        | TrackKind::Audio
                        | TrackKind::SoundEffects
                )
        })
        .ok_or("Choose an audio track.")?;
    if track.muted {
        return Err("Unmute the selected audio track before generating captions.".into());
    }
    let step = u64::from(project.timebase.ticks_per_second) * 120;
    let mut chunks = Vec::new();
    let mut clips = track.clips.clone();
    clips.sort_by_key(|clip| clip.timeline_start_ticks);
    for clip in clips {
        let end = clip
            .source_start_ticks
            .checked_add(clip.source_duration_ticks())
            .ok_or("Audio range overflow.")?;
        let mut start = clip.source_start_ticks;
        while start < end {
            let next = start.saturating_add(step).min(end);
            chunks.push(CaptionChunk {
                clip: clip.clone(),
                start,
                end: next,
            });
            start = next;
        }
    }
    if chunks.is_empty() {
        return Err("This audio track has no clips.".into());
    }
    Ok(chunks)
}
pub fn caption_word(
    chunk: &CaptionChunk,
    text: String,
    start: u64,
    end: u64,
    index: usize,
) -> Result<TranscriptWord, String> {
    if text.trim().is_empty()
        || text.chars().any(char::is_control)
        || start < chunk.start
        || end > chunk.end
        || end <= start
    {
        return Err("Invalid transcription word or timestamp.".into());
    }
    let a = chunk.clip.timeline_start_ticks
        + chunk
            .clip
            .timeline_offset_at(start - chunk.clip.source_start_ticks);
    let b = chunk.clip.timeline_start_ticks
        + chunk
            .clip
            .timeline_offset_at(end - chunk.clip.source_start_ticks);
    if b <= a {
        return Err("Transcription word is too short at this clip speed.".into());
    }
    Ok(TranscriptWord {
        id: format!("caption-word-{index}"),
        text,
        start_ticks: a,
        end_ticks: b,
    })
}
pub fn generated_captions(
    track_id: String,
    words: Vec<TranscriptWord>,
    ticks: u32,
) -> Result<TranscriptTrack, String> {
    if words.is_empty() {
        return Err("No timestamped speech was detected. Existing captions were kept.".into());
    }
    let mut segments: Vec<TranscriptSegment> = Vec::new();
    for word in words {
        if let Some(last) = segments.last_mut() {
            if word.start_ticks < last.end_ticks {
                return Err("Transcription contains overlapping word timestamps.".into());
            }
            let sentence_ended = last
                .words
                .last()
                .is_some_and(|w| w.text.ends_with(['.', '!', '?']));
            if last.words.len() < 8
                && !sentence_ended
                && word.end_ticks - last.start_ticks <= u64::from(ticks) * 4
                && word.start_ticks - last.end_ticks <= u64::from(ticks) / 2
            {
                last.end_ticks = word.end_ticks;
                last.words.push(word);
                continue;
            }
        }
        segments.push(TranscriptSegment {
            id: format!("caption-segment-{}", segments.len()),
            start_ticks: word.start_ticks,
            end_ticks: word.end_ticks,
            // Captions are not evidence of an editing mistake. Deleting them
            // must not silently remove the underlying recording.
            linked_media: false,
            words: vec![word],
        });
    }
    Ok(TranscriptTrack {
        id: "generated-captions".into(),
        language: "und".into(),
        source_track_id: Some(track_id),
        segments,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_clips_are_chunked_and_retimed_without_filling_deleted_gaps() {
        let mut p = ProjectManifest::new("long", 3900., 75);
        p.add_recording_track(TrackKind::Microphone, "mic.wav");
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        let chunks = caption_chunks(&p, "track-microphone").unwrap();
        assert_eq!(chunks.len(), 33);
        assert_eq!(chunks.last().unwrap().end, p.duration_ticks);
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: 2000,
        })
        .unwrap();
        let chunks = caption_chunks(&p, "track-microphone").unwrap();
        let word = caption_word(&chunks[0], "hello".into(), 1_000_000, 2_000_000, 0).unwrap();
        assert_eq!((word.start_ticks, word.end_ticks), (500_000, 1_000_000));
        let mut c = chunks[0].clone();
        c.clip.timeline_start_ticks = 10_000_000;
        c.clip.source_start_ticks = 5_000_000;
        c.start = 5_000_000;
        c.end = 6_000_000;
        let word = caption_word(&c, "cut".into(), 5_000_000, 6_000_000, 1).unwrap();
        assert_eq!(word.start_ticks, 10_000_000);
        assert!(caption_word(&c, "bad".into(), 4_000_000, 5_000_000, 2).is_err());
    }
    #[test]
    fn captions_are_reviewable_non_destructive_and_reject_bad_alignment() {
        let word = |id, start, end, text: &str| TranscriptWord {
            id: format!("w{id}"),
            text: text.into(),
            start_ticks: start,
            end_ticks: end,
        };
        let captions = generated_captions(
            "mic".into(),
            vec![
                word(0, 0, 500_000, "Hello."),
                word(1, 700_000, 900_000, "Next"),
            ],
            1_000_000,
        )
        .unwrap();
        assert_eq!(captions.segments.len(), 2);
        assert!(captions.segments.iter().all(|s| !s.linked_media));
        assert!(generated_captions("mic".into(), vec![], 1_000_000).is_err());
        assert!(
            generated_captions(
                "mic".into(),
                vec![word(0, 0, 500, "one"), word(1, 400, 600, "overlap")],
                1_000_000
            )
            .is_err()
        );
    }
}
