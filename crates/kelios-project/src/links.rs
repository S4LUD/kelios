use super::*;

impl ProjectManifest {
    pub(crate) fn linked_caption_edits(&self,operation:&EditOperation)->Result<Option<Vec<EditOperation>>,ProjectEditError> {
        let (segment_id,start,end,text)=match operation {
            EditOperation::SetCaptionTiming {segment_id,start_ticks,end_ticks}=>(segment_id,*start_ticks,*end_ticks,None),
            EditOperation::UpdateCaption {transcript_id,segment_id,text,start_ticks,end_ticks}=>
                (segment_id,*start_ticks,*end_ticks,Some((transcript_id,text))),
            _=>return Ok(None),
        };
        let ids=self.expand_linked_ids(&[format!("caption-segment:{segment_id}")]);
        if ids.len()<2 {return Ok(None);}
        let old=self.transcripts.iter().flat_map(|track|&track.segments).find(|segment|&segment.id==segment_id)
            .ok_or(ProjectEditError::TranscriptSegmentNotFound)?;
        if (start,end)==(old.start_ticks,old.end_ticks) {return Ok(None);}
        if start>=end {return Err(ProjectEditError::InvalidTranscriptText);}
        let delta=|a:u64,b:u64|i64::try_from(i128::from(a)-i128::from(b)).map_err(|_|ProjectEditError::ArithmeticOverflow);
        let mut edits=Vec::new();
        if let Some((transcript_id,text))=text {edits.push(EditOperation::SetTranscriptSegmentText {
            transcript_id:transcript_id.clone(),segment_id:segment_id.clone(),text:text.clone()});}
        let mode=if end==old.end_ticks {SelectionTransform::TrimStart}else{SelectionTransform::Move};
        let movement=delta(start,old.start_ticks)?;
        if movement!=0 {edits.push(EditOperation::TransformSelection {ids:ids.clone(),mode,delta_ticks:movement});}
        if mode==SelectionTransform::Move {
            let resize=delta(end-start,old.end_ticks-old.start_ticks)?;
            if resize!=0 {edits.push(EditOperation::TransformSelection {ids,mode:SelectionTransform::TrimEnd,delta_ticks:resize});}
        }
        Ok(Some(edits))
    }
    /// Groups are disjoint, so expansion is deterministic and needs no graph walk.
    pub fn expand_linked_ids(&self, ids: &[String]) -> Vec<String> {
        let mut result = ids.to_vec();
        for group in &self.linked_clips {
            if group.iter().any(|id| ids.contains(id)) {
                result.extend(group.iter().cloned());
            }
        }
        result.sort();
        result.dedup();
        result
    }

    pub fn clips_are_linked(&self, ids: &[String]) -> bool {
        self.linked_clips.iter().any(|group| group.iter().any(|id| ids.contains(id)))
    }

    pub(crate) fn edit_clip_links(&mut self, ids: Vec<String>, link: bool) -> Result<(), ProjectEditError> {
        let available = self.selectable_timeline_ids().into_iter().collect::<HashSet<_>>();
        let unique = ids.iter().collect::<HashSet<_>>();
        if ids.is_empty() || ids.len() > 512 || unique.len() != ids.len()
            || ids.iter().any(|id| !available.contains(id)) {
            return Err(ProjectEditError::ClipNotFound);
        }
        let expanded = self.expand_linked_ids(&ids);
        if link && (expanded.len() < 2 || expanded.len() > 512) {
            return Err(ProjectEditError::EditOutsideBounds);
        }
        self.linked_clips.retain(|group| !group.iter().any(|id| ids.contains(id)));
        if link { self.linked_clips.push(expanded); }
        Ok(())
    }

    pub(crate) fn prune_clip_links(&mut self) {
        if self.linked_clips.is_empty() {return;}
        let available = self.selectable_timeline_ids().into_iter().collect::<HashSet<_>>();
        for group in &mut self.linked_clips { group.retain(|id| available.contains(id)); }
        self.linked_clips.retain(|group| group.len() >= 2);
    }

    pub(crate) fn validate_clip_links(&self) -> Result<(), ProjectValidationError> {
        if self.linked_clips.is_empty() {return Ok(());}
        let available = self.selectable_timeline_ids().into_iter().collect::<HashSet<_>>();
        let mut used = HashSet::new();
        if self.linked_clips.len() > 10_000 || self.linked_clips.iter().any(|group|
            group.len() < 2 || group.len() > 512 || group.iter().any(|id|
                !available.contains(id) || !used.insert(id))) {
            return Err(ProjectValidationError::InvalidClipLinks);
        }
        Ok(())
    }

    pub(crate) fn linked_timing_edit(&self, operation: EditOperation) -> EditOperation {
        if let EditOperation::DeleteSelection {ids}=&operation {
            if ids.len()<=512 && ids.iter().collect::<HashSet<_>>().len()==ids.len() {
                return EditOperation::DeleteSelection {ids:self.expand_linked_ids(ids)};
            }
        }
        let timing = match &operation {
            EditOperation::Move {clip_id, delta_ticks} => Some((clip_id, SelectionTransform::Move, Some(*delta_ticks))),
            EditOperation::TrimStart {clip_id, delta_ticks} => Some((clip_id, SelectionTransform::TrimStart, Some(*delta_ticks))),
            EditOperation::TrimEnd {clip_id, delta_ticks} => Some((clip_id, SelectionTransform::TrimEnd, delta_ticks.checked_neg())),
            _ => None,
        };
        if let Some((id, mode, Some(delta_ticks))) = timing {
            let ids = self.expand_linked_ids(&[id.clone()]);
            if ids.len() > 1 { return EditOperation::TransformSelection {ids, mode, delta_ticks}; }
        }
        if let EditOperation::TransformSelection {ids, mode, delta_ticks} = operation {
            if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
                return EditOperation::TransformSelection {ids, mode, delta_ticks};
            }
            EditOperation::TransformSelection {ids:self.expand_linked_ids(&ids), mode, delta_ticks}
        } else { operation }
    }

    // Reordering/resizing footage may move downstream clips without directly
    // targeting them. Move their linked companions by the same displacement.
    pub(crate) fn sync_displaced_clip_links(&mut self, previous: &Self) -> Result<(), ProjectEditError> {
        if previous.linked_clips.is_empty() {return Ok(());}
        let mut moves = std::collections::HashMap::new();
        let groups = previous.linked_clips.iter().filter(|group|self.linked_clips.contains(group)).cloned().collect::<Vec<_>>();
        for group in &groups {
            let old = previous.selection_timing_preview(group, SelectionTransform::Move, 0);
            let new = self.selection_timing_preview(group, SelectionTransform::Move, 0);
            let deltas = old.iter().filter_map(|(id,start,_)| {
                let (_, next, _) = new.iter().find(|(next,_,_)|next==id)?;
                (*next != *start).then_some(i128::from(*next) - i128::from(*start))
            }).collect::<HashSet<_>>();
            if deltas.len() > 1 { return Err(ProjectEditError::EditOutsideBounds); }
            let Some(delta) = deltas.into_iter().next() else {continue;};
            let delta = i64::try_from(delta).map_err(|_|ProjectEditError::ArithmeticOverflow)?;
            let unchanged = old.iter().filter_map(|(id,start,_)| {
                new.iter().any(|(next,next_start,_)|next==id && next_start==start).then_some(id.clone())
            }).collect::<Vec<_>>();
            for id in unchanged {moves.insert(id,delta);}
        }
        let shifted = |time:u64,delta:i64|u64::try_from(i128::from(time)+i128::from(delta))
            .map_err(|_|ProjectEditError::ArithmeticOverflow);
        // Apply all companions before checking collision, so adjacent linked
        // sections can move without colliding with each other's old position.
        for track in &mut self.tracks {
            let mut changed=false;
            for clip in &mut track.clips {if let Some(delta)=moves.get(&clip.id) {
                clip.timeline_start_ticks=shifted(clip.timeline_start_ticks,*delta)?;changed=true;
            }}
            if changed {
                track.clips.sort_by_key(|clip|clip.timeline_start_ticks);
                if track.clips.windows(2).any(|pair|pair[0].timeline_start_ticks.saturating_add(pair[0].duration_ticks)>pair[1].timeline_start_ticks) {
                    return Err(ProjectEditError::EditOutsideBounds);
                }
            }
        }
        for track in &mut self.transcripts {
            for segment in &mut track.segments {if let Some(delta)=moves.get(&format!("caption-segment:{}",segment.id)) {
                segment.start_ticks=shifted(segment.start_ticks,*delta)?;
                segment.end_ticks=shifted(segment.end_ticks,*delta)?;
                for word in &mut segment.words {
                    word.start_ticks=shifted(word.start_ticks,*delta)?;word.end_ticks=shifted(word.end_ticks,*delta)?;
                }
                segment.linked_media=false;
            }}
            track.segments.sort_by_key(|segment|segment.start_ticks);
        }
        Ok(())
    }
}
