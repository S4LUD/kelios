use super::*;

impl ProjectManifest {
    pub(super) fn remove_unlinked_transcript_words(
        &mut self,
        transcript_id: &str,
        word_ids: &[String],
    ) -> Result<(), ProjectEditError> {
        self.transcript_word_range(transcript_id, word_ids)?;
        let selected = word_ids.iter().map(String::as_str).collect::<HashSet<_>>();
        let transcript = self
            .transcripts
            .iter_mut()
            .find(|track| track.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        for segment in &mut transcript.segments {
            segment
                .words
                .retain(|word| !selected.contains(word.id.as_str()));
            if let (Some(first), Some(last)) = (segment.words.first(), segment.words.last()) {
                segment.start_ticks = first.start_ticks;
                segment.end_ticks = last.end_ticks;
            }
        }
        transcript
            .segments
            .retain(|segment| !segment.words.is_empty());
        if transcript.segments.is_empty() {
            self.transcripts.retain(|track| track.id != transcript_id);
            self.captions_enabled = false;
        }
        Ok(())
    }

    pub(super) fn transcript_words_linked(
        &self,
        transcript_id: &str,
        word_ids: &[String],
    ) -> Result<bool, ProjectEditError> {
        self.transcript_word_range(transcript_id, word_ids)?;
        let selected = word_ids.iter().map(String::as_str).collect::<HashSet<_>>();
        let transcript = self
            .transcripts
            .iter()
            .find(|track| track.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let mut linked = None;
        for segment in &transcript.segments {
            if segment
                .words
                .iter()
                .any(|word| selected.contains(word.id.as_str()))
            {
                if linked.is_some_and(|previous| previous != segment.linked_media) {
                    return Err(ProjectEditError::TranscriptWordsNotContiguous);
                }
                linked = Some(segment.linked_media);
            }
        }
        linked.ok_or(ProjectEditError::TranscriptWordsNotFound)
    }

    pub(super) fn set_transcript_segment_text(
        &mut self,
        transcript_id: &str,
        segment_id: &str,
        text: &str,
    ) -> Result<(), ProjectEditError> {
        let tokens = text.split_whitespace().collect::<Vec<_>>();
        if tokens.is_empty() || tokens.len() > 10_000 || text.len() > 100_000 {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let transcript_index = self
            .transcripts
            .iter()
            .position(|transcript| transcript.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let segment_index = self.transcripts[transcript_index]
            .segments
            .iter()
            .position(|segment| segment.id == segment_id)
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        let segment = &self.transcripts[transcript_index].segments[segment_index];
        let segment_id = segment.id.clone();
        let segment_start = segment.start_ticks;
        let segment_end = segment.end_ticks;
        let duration = segment_end.saturating_sub(segment_start);
        if duration < tokens.len() as u64 {
            return Err(ProjectEditError::InvalidTranscriptText);
        }
        let existing = segment.words.clone();
        // Correcting the same number of words preserves model-reported timing.
        if tokens.len() == existing.len() {
            for (word, token) in self.transcripts[transcript_index].segments[segment_index]
                .words
                .iter_mut()
                .zip(tokens)
            {
                word.text = token.to_owned();
            }
            return Ok(());
        }
        let existing_ids = self.transcripts[transcript_index]
            .segments
            .iter()
            .flat_map(|segment| segment.words.iter().map(|word| word.id.as_str()))
            .collect::<HashSet<_>>();
        let total_weight = tokens
            .iter()
            .map(|token| token.chars().count().max(1) as u64)
            .sum::<u64>();
        let mut elapsed_weight = 0u64;
        let token_count = tokens.len();
        let mut words = Vec::with_capacity(token_count);
        for (index, token) in tokens.into_iter().enumerate() {
            let start_ticks = segment_start + duration * elapsed_weight / total_weight;
            elapsed_weight += token.chars().count().max(1) as u64;
            let end_ticks = if index + 1 == token_count {
                segment_end
            } else {
                segment_start + duration * elapsed_weight / total_weight
            };
            let id = existing
                .get(index)
                .map(|word| word.id.clone())
                .unwrap_or_else(|| {
                    (index + 1..)
                        .map(|sequence| format!("{segment_id}-word-{sequence}"))
                        .find(|candidate| !existing_ids.contains(candidate.as_str()))
                        .expect("finite transcript cannot exhaust word IDs")
                });
            words.push(TranscriptWord {
                id,
                text: token.to_owned(),
                start_ticks,
                end_ticks,
            });
        }
        self.transcripts[transcript_index].segments[segment_index].words = words;
        Ok(())
    }

    pub(super) fn transcript_word_range(
        &self,
        transcript_id: &str,
        word_ids: &[String],
    ) -> Result<(u64, u64), ProjectEditError> {
        if word_ids.is_empty() {
            return Err(ProjectEditError::TranscriptWordsNotFound);
        }
        let requested = word_ids.iter().map(String::as_str).collect::<HashSet<_>>();
        if requested.len() != word_ids.len() {
            return Err(ProjectEditError::TranscriptWordsNotFound);
        }
        let transcript = self
            .transcripts
            .iter()
            .find(|transcript| transcript.id == transcript_id)
            .ok_or(ProjectEditError::TranscriptNotFound)?;
        let words = transcript
            .segments
            .iter()
            .flat_map(|segment| segment.words.iter())
            .collect::<Vec<_>>();
        let selected = words
            .iter()
            .enumerate()
            .filter(|(_, word)| requested.contains(word.id.as_str()))
            .collect::<Vec<_>>();
        if selected.len() != requested.len()
            || selected
                .windows(2)
                .any(|pair| pair[0].0.saturating_add(1) != pair[1].0)
        {
            return Err(ProjectEditError::TranscriptWordsNotContiguous);
        }
        let start_ticks = selected.first().unwrap().1.start_ticks;
        let end_ticks = selected.last().unwrap().1.end_ticks;
        if start_ticks >= end_ticks || end_ticks > self.duration_ticks {
            return Err(ProjectEditError::TranscriptWordsNotFound);
        }
        Ok((start_ticks, end_ticks))
    }

    /// Called only by the exhaustive internal edit dispatcher.
    pub(super) fn apply_transcripts_edit(
        &mut self,
        operation: EditOperation,
    ) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::SetTranscriptSegmentText {
                transcript_id,
                segment_id,
                text,
            } => self.set_transcript_segment_text(&transcript_id, &segment_id, &text)?,
            EditOperation::SetTranscriptWordText {
                transcript_id,
                word_id,
                text,
            } => {
                let text = text.trim();
                if text.is_empty() || text.len() > 512 || text.split_whitespace().count() != 1 {
                    return Err(ProjectEditError::InvalidTranscriptText);
                }
                let transcript = self
                    .transcripts
                    .iter_mut()
                    .find(|transcript| transcript.id == transcript_id)
                    .ok_or(ProjectEditError::TranscriptNotFound)?;
                let word = transcript
                    .segments
                    .iter_mut()
                    .flat_map(|segment| segment.words.iter_mut())
                    .find(|word| word.id == word_id)
                    .ok_or(ProjectEditError::TranscriptWordsNotFound)?;
                word.text = text.to_owned();
            }
            EditOperation::DeleteTranscriptWords {
                transcript_id,
                word_ids,
            } => {
                let linked = self.transcript_words_linked(&transcript_id, &word_ids)?;
                if linked {
                    let (start_ticks, end_ticks) =
                        self.transcript_word_range(&transcript_id, &word_ids)?;
                    self.delete_timeline_range(start_ticks, end_ticks)?;
                } else {
                    self.remove_unlinked_transcript_words(&transcript_id, &word_ids)?;
                }
            }

            _ => return Err(ProjectEditError::AdjustmentNotSupported),
        }
        Ok(())
    }
}
