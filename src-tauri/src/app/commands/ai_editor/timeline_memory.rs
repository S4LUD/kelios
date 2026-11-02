//! One revision-scoped local inspection, shared by successive chat requests.
//! Only redacted metadata and permission-scoped read results enter this cache.
use super::*;
use kelios_project::CaptionSyncState;
use serde_json::{json, Value};
use std::sync::OnceLock;

const INLINE_BYTES: usize = 24 * 1024;
const REUSE_BYTES: usize = 16 * 1024;
const READ_CACHE_BYTES: usize = 2 * 1024 * 1024;

pub(super) struct TimelineMemory {
    revision: EditorRevision,
    sections: Vec<(&'static str, Vec<Value>)>,
    reads: Vec<(String, Value, bool, usize)>,
    read_bytes: usize,
}

// An old request may retain its Arc; its reads cannot mutate the new snapshot.
static CURRENT: OnceLock<Mutex<Option<Arc<Mutex<TimelineMemory>>>>> = OnceLock::new();

pub(super) fn acquire(
    project: &ProjectManifest,
    revision: &EditorRevision,
    cancel: &AtomicBool,
) -> Result<Arc<Mutex<TimelineMemory>>, String> {
    acquire_in(
        CURRENT.get_or_init(Default::default),
        project,
        revision,
        cancel,
    )
}
fn acquire_in(
    slot: &Mutex<Option<Arc<Mutex<TimelineMemory>>>>,
    project: &ProjectManifest,
    revision: &EditorRevision,
    cancel: &AtomicBool,
) -> Result<Arc<Mutex<TimelineMemory>>, String> {
    let mut current = slot.lock().unwrap();
    if let Some(memory) = current
        .as_ref()
        .filter(|m| m.lock().unwrap().revision == *revision)
    {
        return Ok(memory.clone());
    }
    let memory = Arc::new(Mutex::new(TimelineMemory::inspect(
        project,
        revision.clone(),
        cancel,
    )?));
    *current = Some(memory.clone());
    Ok(memory)
}

impl TimelineMemory {
    fn inspect(
        project: &ProjectManifest,
        revision: EditorRevision,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        let mut sections = Vec::new();
        // Reuse the executable redaction contract; do not serialize a raw manifest.
        for name in [
            "get_tracks",
            "get_clips",
            "get_assets",
            "get_narration_guides",
            "get_pauses",
            "get_links",
            "get_element_designs",
        ] {
            let mut items = Vec::new();
            let mut offset = 0;
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err("AI inspection canceled".into());
                }
                let mut limit = 50;
                let page = loop {
                    let call = kelios_ai_contract::validate_call(
                        name,
                        json!({"offset":offset,"limit":limit}),
                    )?;
                    match kelios_ai_contract::read(project, call, &Default::default()) {
                        Ok(page) => break page,
                        Err(_) if limit > 1 => limit /= 2,
                        Err(error) => return Err(error),
                    }
                };
                let batch = page["items"]
                    .as_array()
                    .ok_or("Invalid timeline inspection page")?;
                offset += batch.len();
                items.extend(batch.iter().cloned());
                if offset >= page["total"].as_u64().unwrap_or(0) as usize {
                    break;
                }
                if batch.is_empty() {
                    return Err("Incomplete timeline inspection".into());
                }
            }
            sections.push((name, items));
        }
        // Caption timing is structural. Text/word evidence stays an on-demand,
        // separately authorized read, including when a previous turn approved it.
        let captions = project.transcripts.iter().flat_map(|t| t.segments.iter().enumerate().map(move |(index,s)| {
            json!({"transcript":t.id,"segment":s.id,"timeline_ordinal":index+1,"source_track_id":t.source_track_id,
                "start_ticks":s.start_ticks.to_string(),"end_ticks":s.end_ticks.to_string(),
                "linked_media":s.linked_media,"word_count":s.words.len(),
                "word_sync":match project.caption_sync_state(s) {CaptionSyncState::Aligned=>"aligned",CaptionSyncState::Outdated=>"outdated",CaptionSyncState::Estimated=>"estimated"}})
        })).collect();
        sections.push(("get_caption_segments", captions));
        Ok(Self {
            revision,
            sections,
            reads: Vec::new(),
            read_bytes: 0,
        })
    }

    pub(super) fn context(
        &self,
        permission: &kelios_ai_contract::ReadPermission,
        caption_authorized: bool,
    ) -> Value {
        let mut remaining = INLINE_BYTES;
        let mut complete = true;
        let sections = self
            .sections
            .iter()
            .map(|(tool, rows)| {
                let mut items = Vec::new();
                for row in rows {
                    let bytes = row.to_string().len() + 1;
                    if bytes > remaining {
                        break;
                    }
                    remaining -= bytes;
                    items.push(row.clone());
                }
                let supplied = items.len();
                complete &= supplied == rows.len();
                json!({"tool":tool,"total":rows.len(),"items":items,"complete":supplied==rows.len(),
                "next_offset":if supplied<rows.len(){Some(supplied)}else{None}})
            })
            .collect::<Vec<_>>();
        let mut remaining = REUSE_BYTES;
        let reads = self
            .reads
            .iter()
            .rev()
            .filter_map(|(key, value, sensitive, bytes)| {
                if (*sensitive && !caption_authorized)
                    || value["arguments"]["scope"] == "library"
                    || !key.starts_with(&permission_key(permission))
                    || *bytes > remaining
                {
                    return None;
                }
                // Do not pay twice for metadata already present in full above.
                let covered = !*sensitive
                    && (value["tool"] == "get_project"
                        || sections.iter().any(|section| {
                            section["tool"] == value["tool"] && section["complete"] == true
                        }));
                if covered {
                    return None;
                }
                remaining -= bytes;
                Some(value.clone())
            })
            .collect::<Vec<_>>();
        json!({"revision":self.revision.revision,"clock":"base_project","inline_complete":complete,
            "sections":sections,"reusable_reads":reads,
            "limits":"Complete local structural inspection. Inline sections may be paginated; use each tool and next_offset for missing items. Caption text and measured words require their read tools. No images, audio samples, paths, names or library-only assets."})
    }

    pub(super) fn get(
        &self,
        call: &ai_connection::planner::ToolCall,
        permission: &kelios_ai_contract::ReadPermission,
    ) -> Option<Value> {
        if !cacheable(&call.name) {
            return None;
        }
        let key = read_key(call, permission);
        self.reads
            .iter()
            .find(|(id, _, _, _)| id == &key)
            .map(|(_, value, _, _)| value["result"].clone())
    }
    pub(super) fn remember(
        &mut self,
        call: &ai_connection::planner::ToolCall,
        permission: &kelios_ai_contract::ReadPermission,
        result: &Value,
    ) {
        if !cacheable(&call.name) {
            return;
        }
        let key = read_key(call, permission);
        if self.reads.iter().any(|(id, _, _, _)| id == &key) {
            return;
        }
        let value = json!({"tool":call.name,"arguments":call.arguments,"result":result});
        let bytes = value.to_string().len();
        if bytes > READ_CACHE_BYTES {
            return;
        }
        while self.read_bytes + bytes > READ_CACHE_BYTES {
            self.read_bytes -= self.reads.remove(0).3;
        }
        self.read_bytes += bytes;
        self.reads.push((
            key,
            value,
            matches!(
                call.name.as_str(),
                "get_caption_segments" | "get_narration_guides" | "get_transcript"
            ),
            bytes,
        ));
    }
}

fn permission_key(permission: &kelios_ai_contract::ReadPermission) -> String {
    format!(
        "{}:{}|",
        permission.project_transcripts,
        json!(permission.transcript)
    )
}
fn read_key(
    call: &ai_connection::planner::ToolCall,
    permission: &kelios_ai_contract::ReadPermission,
) -> String {
    format!(
        "{}{}:{}",
        permission_key(permission),
        call.name,
        call.arguments
    )
}
fn cacheable(name: &str) -> bool {
    matches!(
        name,
        "get_project"
            | "get_tracks"
            | "get_clips"
            | "get_assets"
            | "get_caption_segments"
            | "get_narration_guides"
            | "get_transcript"
            | "get_links"
            | "get_pauses"
            | "get_element_designs"
            | "get_editing_skill"
    )
}

#[cfg(test)]
mod timeline_memory_tests {
    use super::*;

    fn project() -> ProjectManifest {
        let mut project = ProjectManifest::new("PRIVATE_PROJECT", 6.0, 30);
        project.add_recording_track(TrackKind::Screen, "PRIVATE_SOURCE.mp4");
        project.add_recording_track(TrackKind::Microphone, "PRIVATE_AUDIO.wav");
        let mut unused = project.assets[0].clone();
        unused.id = "unused-import".into();
        project.assets.push(unused);
        project
    }
    fn revision(session: &str, revision: &str) -> EditorRevision {
        EditorRevision {
            session_id: session.into(),
            revision: revision.into(),
        }
    }
    fn call(name: &str) -> ai_connection::planner::ToolCall {
        ai_connection::planner::ToolCall {
            name: name.into(),
            arguments: json!({"offset":0,"limit":5}),
        }
    }

    #[test]
    fn revision_cache_reuses_inspection_and_refreshes_manual_ai_undo_and_session_changes() {
        let slot = Mutex::new(None);
        let mut project = project();
        let cancel = AtomicBool::new(false);
        let first = acquire_in(&slot, &project, &revision("one", "0"), &cancel).unwrap();
        let again = acquire_in(&slot, &project, &revision("one", "0"), &cancel).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        let permission = kelios_ai_contract::ReadPermission::default();
        let page = call("get_clips");
        let read = kelios_ai_contract::read(
            &project,
            kelios_ai_contract::validate_call(&page.name, page.arguments.clone()).unwrap(),
            &permission,
        )
        .unwrap();
        first.lock().unwrap().remember(&page, &permission, &read);
        assert_eq!(again.lock().unwrap().get(&page, &permission), Some(read));
        assert_eq!(again.lock().unwrap().context(&permission,false)["reusable_reads"],json!([]),"Do not duplicate full clip metadata already supplied in the inspection");
        for rev in ["1", "2", "3"] {
            project.tracks[0].clips[0].timeline_start_ticks += 100_000;
            let next = acquire_in(&slot, &project, &revision("one", rev), &cancel).unwrap();
            assert!(!Arc::ptr_eq(&first, &next));
            assert!(next.lock().unwrap().get(&page, &permission).is_none());
            let context = next.lock().unwrap().context(&permission, false);
            let clips = context["sections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["tool"] == "get_clips")
                .unwrap();
            assert_eq!(
                clips["items"][0]["start_ticks"],
                project.tracks[0].clips[0].timeline_start_ticks.to_string()
            );
        }
        let opened = acquire_in(&slot, &project, &revision("two", "0"), &cancel).unwrap();
        assert!(opened.lock().unwrap().get(&page, &permission).is_none());
        let text = opened
            .lock()
            .unwrap()
            .context(&permission, false)
            .to_string();
        for secret in [
            "PRIVATE_PROJECT",
            "PRIVATE_SOURCE",
            "PRIVATE_AUDIO",
            "unused-import",
        ] {
            assert!(!text.contains(secret));
        }
    }

    #[test]
    fn revision_cache_does_not_reauthorize_cached_text_or_inline_library_assets() {
        let mut memory =
            TimelineMemory::inspect(&project(), revision("one", "0"), &AtomicBool::new(false))
                .unwrap();
        let permission = kelios_ai_contract::ReadPermission {
            project_transcripts: true,
            transcript: None,
        };
        let caption = call("get_caption_segments");
        memory.remember(
            &caption,
            &permission,
            &json!({"items":[{"text":"PRIVATE_CAPTION"}]}),
        );
        assert!(memory
            .context(&permission, true)
            .to_string()
            .contains("PRIVATE_CAPTION"));
        assert!(!memory
            .context(&permission, false)
            .to_string()
            .contains("PRIVATE_CAPTION"));
        assert!(!memory
            .context(&Default::default(), true)
            .to_string()
            .contains("PRIVATE_CAPTION"));
        assert!(memory.get(&caption, &Default::default()).is_none());
        let library = ai_connection::planner::ToolCall {
            name: "get_assets".into(),
            arguments: json!({"offset":0,"limit":5,"scope":"library"}),
        };
        memory.remember(
            &library,
            &permission,
            &json!({"items":[{"id":"unused-import"}]}),
        );
        assert!(!memory
            .context(&permission, true)
            .to_string()
            .contains("unused-import"));
        assert!(memory.get(&library, &permission).is_some());
    }

    #[test]
    fn revision_cache_keeps_large_inspection_complete_locally_with_explicit_continuations() {
        let mut project = project();
        let clip = project.tracks[0].clips[0].clone();
        for index in 1..180 {
            let mut clone = clip.clone();
            clone.id = format!("clip-{index}");
            clone.timeline_start_ticks = index * 10_000;
            project.tracks[0].clips.push(clone);
        }
        let memory =
            TimelineMemory::inspect(&project, revision("one", "0"), &AtomicBool::new(false))
                .unwrap();
        assert_eq!(
            memory
                .sections
                .iter()
                .find(|(tool, _)| *tool == "get_clips")
                .unwrap()
                .1
                .len(),
            181
        );
        let context = memory.context(&Default::default(), false);
        assert_eq!(context["inline_complete"], false);
        for section in context["sections"].as_array().unwrap() {
            if section["complete"] == false {
                assert_eq!(
                    section["next_offset"].as_u64().unwrap() as usize,
                    section["items"].as_array().unwrap().len()
                );
            }
        }
        assert!(
            TimelineMemory::inspect(&project, revision("one", "0"), &AtomicBool::new(true))
                .is_err()
        );
    }
}
