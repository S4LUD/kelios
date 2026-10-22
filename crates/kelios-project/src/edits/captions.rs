use super::*;

impl ProjectManifest {
    pub(super) fn add_caption(
        &mut self,
        start_ticks: u64,
        end_ticks: u64,
        text: &str,
    ) -> Result<(), ProjectEditError> {
        let tokens = text.split_whitespace().collect::<Vec<_>>();
        if start_ticks >= end_ticks
            || end_ticks > self.duration_ticks
            || text.len() > 1_000
            || tokens.is_empty()
            || tokens.len() > 80
            || tokens.iter().any(|token| token.len() > 512)
            || end_ticks - start_ticks < tokens.len() as u64
        {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        if self.transcripts.is_empty() {
            self.transcripts.push(TranscriptTrack {
                id: String::from("manual-captions"),
                language: String::from("und"),
                source_track_id: None,
                segments: Vec::new(),
            });
        }
        let transcript = &mut self.transcripts[0];
        if transcript
            .segments
            .iter()
            .any(|segment| start_ticks < segment.end_ticks && end_ticks > segment.start_ticks)
        {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let segment_id = (1u64..)
            .map(|number| format!("caption-{number}"))
            .find(|id| {
                self.transcripts
                    .iter()
                    .all(|transcript| transcript.segments.iter().all(|segment| segment.id != *id))
            })
            .ok_or(ProjectEditError::InvalidTranscriptText)?;
        let duration = end_ticks - start_ticks;
        let count = tokens.len() as u64;
        let words = tokens
            .into_iter()
            .enumerate()
            .map(|(index, token)| {
                let index = index as u64;
                TranscriptWord {
                    id: format!("{segment_id}-word-{index}"),
                    text: token.to_owned(),
                    start_ticks: start_ticks
                        + (u128::from(duration) * u128::from(index) / u128::from(count)) as u64,
                    end_ticks: start_ticks
                        + (u128::from(duration) * u128::from(index + 1) / u128::from(count)) as u64,
                }
            })
            .collect();
        self.transcripts[0].segments.push(TranscriptSegment {
            id: segment_id,
            start_ticks,
            end_ticks,
            linked_media: false,
            words,
        });
        self.transcripts[0]
            .segments
            .sort_by_key(|segment| segment.start_ticks);
        self.captions_enabled = true;
        Ok(())
    }

    pub(super) fn remove_caption(&mut self, segment_id: &str) -> Result<(), ProjectEditError> {
        let index = self
            .transcripts
            .iter()
            .position(|t| t.segments.iter().any(|s| s.id == segment_id))
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        let transcript = &mut self.transcripts[index];
        let before = transcript.segments.len();
        transcript
            .segments
            .retain(|segment| segment.id != segment_id);
        if transcript.segments.len() == before {
            return Err(ProjectEditError::TranscriptSegmentNotFound);
        }
        if transcript.segments.is_empty() {
            self.transcripts.remove(index);
            if self.transcripts.is_empty() {
                self.captions_enabled = false;
            }
        }
        Ok(())
    }

    pub(super) fn set_caption_timing(
        &mut self,
        id: &str,
        start: u64,
        end: u64,
    ) -> Result<(), ProjectEditError> {
        if start >= end || end > self.duration_ticks {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let transcript = self
            .transcripts
            .iter_mut()
            .find(|t| t.segments.iter().any(|s| s.id == id))
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        if transcript
            .segments
            .iter()
            .any(|s| s.id != id && start < s.end_ticks && end > s.start_ticks)
        {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let segment = transcript.segments.iter_mut().find(|s| s.id == id).unwrap();
        let old_start = segment.start_ticks;
        let old_duration = segment.end_ticks - old_start;
        let duration = end - start;
        let map = |v: u64| {
            start + (((v - old_start) as u128 * duration as u128) / old_duration as u128) as u64
        };
        let mut words = segment.words.clone();
        for word in &mut words {
            word.start_ticks = map(word.start_ticks);
            word.end_ticks = map(word.end_ticks);
            if word.start_ticks >= word.end_ticks {
                return Err(ProjectEditError::InvalidTranscriptText);
            }
        }
        segment.start_ticks = start;
        segment.end_ticks = end;
        segment.words = words;
        segment.linked_media = false; // Caption timing never alters or cuts source media.
        transcript.segments.sort_by_key(|s| s.start_ticks);
        Ok(())
    }

    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_captions_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::SetCaptionsEnabled { enabled } => {
                if enabled && self.transcripts.is_empty() {
                    return Err(ProjectEditError::TranscriptNotFound);
                }
                self.captions_enabled = enabled;
            }
            EditOperation::SetCaptionStyle { style } => self.caption_style = style,
            EditOperation::SetCaptionHighlight {enabled,color_rgb} => {
                if color_rgb>0xffffff {return Err(ProjectEditError::InvalidTranscriptText);}
                self.caption_highlight=CaptionHighlight{enabled,color_rgb};
            }
            EditOperation::AddCaption {
                start_ticks,
                end_ticks,
                text,
            } => {
                self.add_caption(start_ticks, end_ticks, &text)?;
            }
            EditOperation::RemoveCaption { segment_id } => {
                self.remove_caption(&segment_id)?;
            }
            EditOperation::SetCaptionTiming {
                segment_id,
                start_ticks,
                end_ticks,
            } => {
                self.set_caption_timing(&segment_id, start_ticks, end_ticks)?;
            }
            EditOperation::UpdateCaption {
                transcript_id,
                segment_id,
                text,
                start_ticks,
                end_ticks,
            } => {
                self.set_transcript_segment_text(&transcript_id, &segment_id, &text)?;
                self.set_caption_timing(&segment_id, start_ticks, end_ticks)?;
            }

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
