const MAX_TRANSCRIPT_IMPORT_BYTES: u64 = 8 * 1024 * 1024;

fn parse_transcript_timestamp(value: &str) -> Result<u64, String> {
    let value = value.trim().replace(',', ".");
    let parts = value.split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&parts.len()) {
        return Err(format!("invalid transcript timestamp `{value}`"));
    }
    let (hours, minutes, seconds) = if parts.len() == 3 {
        (parts[0], parts[1], parts[2])
    } else {
        ("0", parts[0], parts[1])
    };
    let hours = hours
        .parse::<u64>()
        .map_err(|_| format!("invalid transcript timestamp `{value}`"))?;
    let minutes = minutes
        .parse::<u64>()
        .map_err(|_| format!("invalid transcript timestamp `{value}`"))?;
    let seconds = seconds
        .parse::<f64>()
        .map_err(|_| format!("invalid transcript timestamp `{value}`"))?;
    if minutes >= 60 || !seconds.is_finite() || !(0.0..60.0).contains(&seconds) {
        return Err(format!("invalid transcript timestamp `{value}`"));
    }
    Ok(((hours * 3_600 + minutes * 60) as f64 * 1_000_000.0 + seconds * 1_000_000.0)
        .round() as u64)
}

fn plain_transcript_text(lines: &[&str]) -> String {
    let joined = lines.join(" ");
    let mut text = String::with_capacity(joined.len());
    let mut in_tag = false;
    for character in joined.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn timed_words(
    segment_id: &str,
    text: &str,
    start_ticks: u64,
    end_ticks: u64,
) -> Vec<TranscriptWord> {
    let tokens = text.split_whitespace().collect::<Vec<_>>();
    let total_weight = tokens
        .iter()
        .map(|token| token.chars().count().max(1) as u64)
        .sum::<u64>()
        .max(1);
    let duration = end_ticks - start_ticks;
    let mut elapsed = 0u64;
    let count = tokens.len();
    tokens
        .into_iter()
        .enumerate()
        .map(|(index, token)| {
            let word_start = start_ticks + duration * elapsed / total_weight;
            elapsed += token.chars().count().max(1) as u64;
            let word_end = if index + 1 == count {
                end_ticks
            } else {
                start_ticks + duration * elapsed / total_weight
            };
            TranscriptWord {
                id: format!("{segment_id}-word-{}", index + 1),
                text: token.to_owned(),
                start_ticks: word_start,
                end_ticks: word_end.max(word_start.saturating_add(1)),
            }
        })
        .collect()
}

fn parse_timed_transcript(
    bytes: &[u8],
    duration_ticks: u64,
    source_track_id: Option<String>,
) -> Result<TranscriptTrack, String> {
    let source = std::str::from_utf8(bytes)
        .map_err(|_| String::from("transcript must be UTF-8 encoded"))?
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut segments = Vec::new();
    for block in source.split("\n\n") {
        let lines = block.lines().map(str::trim).collect::<Vec<_>>();
        if lines.is_empty()
            || lines[0].eq_ignore_ascii_case("WEBVTT")
            || lines[0].starts_with("NOTE")
            || lines[0].starts_with("STYLE")
            || lines[0].starts_with("REGION")
        {
            continue;
        }
        let Some(timing_index) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let timing = lines[timing_index].split("-->").collect::<Vec<_>>();
        if timing.len() != 2 {
            return Err(String::from("transcript contains an invalid cue timing"));
        }
        let start_ticks = parse_transcript_timestamp(timing[0])?;
        let end_value = timing[1].split_whitespace().next().unwrap_or_default();
        let end_ticks = parse_transcript_timestamp(end_value)?.min(duration_ticks);
        let text = plain_transcript_text(&lines[timing_index + 1..]);
        if text.is_empty() || start_ticks >= end_ticks || start_ticks >= duration_ticks {
            continue;
        }
        if segments
            .last()
            .is_some_and(|previous: &TranscriptSegment| previous.end_ticks > start_ticks)
        {
            return Err(String::from(
                "overlapping transcript cues are not supported yet",
            ));
        }
        let segment_id = format!("transcript-segment-{}", segments.len() + 1);
        segments.push(TranscriptSegment {
            id: segment_id.clone(),
            start_ticks,
            end_ticks,
            linked_media: source_track_id.is_some(),
            words: timed_words(&segment_id, &text, start_ticks, end_ticks),
        });
    }
    if segments.is_empty() {
        return Err(String::from("the selected file contains no usable timed cues"));
    }
    Ok(TranscriptTrack {
        id: String::from("transcript-source"),
        language: String::from("und"),
        source_track_id,
        segments,
    })
}

#[tauri::command]
async fn import_editor_transcript(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<OpResult<EditorEditResult>, String> {
    let current = {
        let _mutation = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(session) => session,
            None => return Ok(OpResult::err("no editor project is open")),
        }
    };
    let selected = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Timed transcript", &["srt", "vtt"])
            .pick_file()
    })
    .await
    .map_err(|error| format!("transcript dialog failed: {error}"))?;
    let Some(path) = selected else {
        return Ok(OpResult::err("transcript import was canceled"));
    };
    let _mutation = state.20.lock().unwrap();
    let active = state.10.lock().unwrap().clone();
    if let Some(active) = active {
        if let Err(error) = current.edit_revision.require_current(&active.edit_revision) {
            return Ok(OpResult::err(error));
        }
    } else { return Ok(OpResult::err("no editor project is open")); }
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return Ok(OpResult::err(error)),
    };
    let metadata = std::fs::metadata(&path)
        .map_err(|error| format!("could not inspect transcript: {error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_TRANSCRIPT_IMPORT_BYTES {
        return Ok(OpResult::err("transcript must be a file no larger than 8 MB"));
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "srt" | "vtt") {
        return Ok(OpResult::err("choose an SRT or VTT transcript"));
    }
    let bytes = std::fs::read(&path)
        .map_err(|error| format!("could not read transcript: {error}"))?;
    let source_track_id = current
        .project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Microphone)
        .or_else(|| {
            current.project.tracks.iter().find(|track| {
                matches!(track.kind, TrackKind::SystemAudio | TrackKind::GeneratedVoice)
            })
        })
        .map(|track| track.id.clone());
    let transcript = match parse_timed_transcript(
        &bytes,
        current.project.duration_ticks,
        source_track_id,
    ) {
        Ok(transcript) => transcript,
        Err(error) => return Ok(OpResult::err(error)),
    };
    let original = current.project;
    let mut edited = original.clone();
    edited.caption_word_sync.clear();
    edited
        .transcripts
        .retain(|existing| existing.id != transcript.id);
    edited.transcripts.push(transcript);
    if let Err(error) = edited.validate() {
        return Ok(OpResult::err(format!("imported transcript is invalid: {error}")));
    }
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_project(&app, &output_path, &edited) {
        return Ok(OpResult::err(error));
    }
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&current.output_path);
    history.push_undo(EditorHistoryEntry {
        project: original,
        label: String::from("Imported transcript"),
    });
    history.redo.clear();
    *state.10.lock().unwrap() = Some(make_revised_editor_session(&app, output_path, edited.clone(), revision));
    Ok(OpResult::ok(EditorEditResult {
        project: edited,
        can_undo: true,
        can_redo: false,
    }))
}

#[cfg(test)]
mod editor_transcript_tests {
    use super::*;

    #[test]
    fn parses_srt_cues_into_timed_words() {
        let source = b"1\n00:00:01,000 --> 00:00:02,500\nHello brave world\n\n2\n00:00:03,000 --> 00:00:04,000\nAgain\n";
        let transcript = parse_timed_transcript(
            source,
            5_000_000,
            Some(String::from("track-microphone")),
        )
        .unwrap();
        assert_eq!(transcript.segments.len(), 2);
        assert_eq!(transcript.segments[0].text(), "Hello brave world");
        assert_eq!(transcript.segments[0].start_ticks, 1_000_000);
        assert_eq!(transcript.segments[0].end_ticks, 2_500_000);
        assert_eq!(transcript.segments[0].words.len(), 3);
    }
}
