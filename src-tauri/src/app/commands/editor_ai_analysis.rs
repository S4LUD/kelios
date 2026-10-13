// Read-only, local-only analysis. No provider upload or mutation authority.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorAnalysisRange {
    #[serde(default)]
    transcription_model: Option<String>,
    #[serde(default)]
    transcript_id: Option<String>,
    clip: String,
    start: String,
    end: String,
    modality: String,
}
#[derive(Clone)]
struct EditorAnalysisRequest {
    provider_generation: Option<u64>,
    revision: EditorRevision,
    range: EditorAnalysisRange,
    cancel: Arc<AtomicBool>,
    created: std::time::Instant,
    started: bool,
}
#[derive(Default)]
struct EditorAnalysisState {
    requests: std::collections::HashMap<String, EditorAnalysisRequest>,
    cache: std::collections::VecDeque<(String, serde_json::Value)>,
    completed: std::collections::HashMap<String, Arc<EditorAnalysisAttachment>>,
}
struct EditorAnalysisAttachment {
    claimed: AtomicBool,
    revision: EditorRevision,
    evidence: serde_json::Value,
    created: std::time::Instant,
    cancel: Arc<AtomicBool>,
    _lease: File,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorAnalysisGrant {
    evidence_id: String,
    send_frames: bool,
}
fn approved_editor_analysis(
    grant: &Option<EditorAnalysisGrant>,
    revision: &EditorRevision,
) -> Result<Option<Arc<EditorAnalysisAttachment>>, String> {
    let Some(grant) = grant else {
        return Ok(None);
    };
    let evidence = editor_analysis_state()
        .lock()
        .unwrap()
        .completed
        .get(&grant.evidence_id)
        .cloned()
        .ok_or("analysis expired or already attached; analyze the range again")?;
    if evidence.revision != *revision
        || evidence.created.elapsed().as_secs() >= 120
        || evidence.cancel.load(Ordering::Acquire)
        || (grant.send_frames && evidence.evidence["evidence"]["kind"] != "local_sampled_frames")
    {
        return Err("analysis approval is stale or has the wrong modality".into());
    }
    if evidence
        .claimed
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("analysis was already attached; analyze again".into());
    }
    Ok(Some(evidence))
}
fn analysis_planning_context(
    attachment: &EditorAnalysisAttachment,
    send_frames: bool,
) -> (serde_json::Value, Vec<serde_json::Value>) {
    let mut value = attachment.evidence.clone();
    let mut images = Vec::new();
    if let Some(windows) = value["evidence"]["windows"]
        .as_array()
        .filter(|windows| windows.len() > 32)
    {
        let count = windows.len();
        let samples = (0..32)
            .map(|index| windows[index * (count - 1) / 31].clone())
            .collect::<Vec<_>>();
        value["evidence"]["windows"] = serde_json::json!(samples);
        value["evidence"]["omitted_measurement_windows"] = serde_json::json!(count - 32);
        value["evidence"]["coverage"] =
            serde_json::json!("32 sampled 100ms measurements, not continuous silence analysis");
    }
    if value["evidence"]["kind"] == "stored_transcript" {
        if let Some(words) = value["evidence"]["words"]
            .as_array()
            .filter(|words| words.len() > 12)
        {
            let count = words.len();
            let preview = words[..12].to_vec();
            value["evidence"]["words"] = serde_json::json!(preview);
            value["evidence"]["omitted_words"] = serde_json::json!(count - 12);
            value["evidence"]["coverage"] = serde_json::json!(
                "Preview only; approved transcript range is available through paginated get_transcript reads"
            );
        }
    }
    if let Some(frames) = value["evidence"]["frames"].as_array_mut() {
        for frame in frames {
            if let Some(image) = frame.as_object_mut().and_then(|f| f.remove("data_url")) {
                if send_frames {
                    images.push(serde_json::json!({"type":"image_url","image_url":{"url":image,"detail":"low"}}));
                }
            }
        }
    }
    value["cloud_upload"] =
        serde_json::json!(send_frames || value["cloud_upload"].as_bool() == Some(true));
    (value, images)
}
fn editor_analysis_state() -> &'static Mutex<EditorAnalysisState> {
    static STATE: std::sync::OnceLock<Mutex<EditorAnalysisState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Default::default()))
}
fn invalidate_editor_analysis() {
    let mut local = editor_analysis_state().lock().unwrap();
    for request in local.requests.values() {
        request.cancel.store(true, Ordering::Release);
    }
    local.requests.clear();
    local.cache.clear();
    for evidence in local.completed.values() {
        evidence.cancel.store(true, Ordering::Release);
    }
    local.completed.clear();
}

fn editor_analysis_mapping(
    project: &ProjectManifest,
    range: &EditorAnalysisRange,
) -> Result<(String, u64, u64), String> {
    let start = kelios_ai_contract::Ticks(range.start.clone()).value()?;
    let end = kelios_ai_contract::Ticks(range.end.clone()).value()?;
    if range.clip.len() > 256
        || range
            .transcript_id
            .as_ref()
            .is_some_and(|id| id.len() > 256)
        || range
            .transcription_model
            .as_ref()
            .is_some_and(|model| model.len() > 256)
    {
        return Err("analysis identifiers exceed limits".into());
    }
    let clip = project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|c| c.id == range.clip)
        .ok_or("analysis clip unavailable")?;
    if !matches!(
        range.modality.as_str(),
        "audio" | "frames" | "transcribe" | "transcript"
    ) || start >= end
        || start < clip.timeline_start_ticks
        || end
            > clip
                .timeline_start_ticks
                .saturating_add(clip.duration_ticks)
        || end > project.duration_ticks
    {
        return Err("analysis must stay inside one approved clip and timeline range".into());
    }
    let source_start = clip
        .source_start_ticks
        .checked_add(clip.source_offset_at(start - clip.timeline_start_ticks))
        .ok_or("analysis time overflow")?;
    let source_end = clip
        .source_start_ticks
        .checked_add(clip.source_offset_at(end - clip.timeline_start_ticks))
        .ok_or("analysis time overflow")?;
    if source_start >= source_end
        || source_end - source_start > u64::from(project.timebase.ticks_per_second) * 120
    {
        return Err("analysis source range exceeds 120 seconds or is empty".into());
    }
    let asset = project
        .assets
        .iter()
        .find(|a| a.id == clip.asset_id)
        .ok_or("analysis asset unavailable")?;
    if source_end > asset.duration_ticks
        || !match range.modality.as_str() {
            "frames" => asset.kind == AssetKind::Video,
            "audio" | "transcribe" | "transcript" => {
                matches!(asset.kind, AssetKind::Audio | AssetKind::Video)
            }
            _ => false,
        }
    {
        return Err("asset does not support the requested evidence range".into());
    }
    Ok((asset.id.clone(), source_start, source_end))
}

fn editor_analysis_guard(
    state: &AppState,
    revision: &EditorRevision,
    cancel: &AtomicBool,
) -> Result<EditorSession, String> {
    if cancel.load(Ordering::Acquire)
        || !state.18.lock().unwrap().editor_active
        || recording_blocks_editor_actions(&state)
        || state
            .14
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|task| task.outcome.lock().unwrap().is_none())
    {
        return Err("local analysis canceled or editor is recording/exporting".into());
    }
    let session = state.10.lock().unwrap().clone().ok_or("editor closed")?;
    revision.require_current(&session.edit_revision)?;
    Ok(session)
}

#[tauri::command]
async fn begin_editor_local_analysis(
    approve_cloud_audio: Option<bool>,
    expected_revision: EditorRevision,
    range: EditorAnalysisRange,
    approve_local_analysis: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if range.modality == "transcribe" {
        if let Err(e) = native_feature_access(&app).await.require(licensing::policy::Feature::AiEditing) { return OpResult::err(e); }
    }
    let state = app.state::<AppState>();
    if !editor_proposal_caller_allowed(&window) || !approve_local_analysis {
        return OpResult::err(
            "explicit local analysis approval from the trusted editor is required",
        );
    }
    let provider_generation = if range.modality == "transcribe" {
        if approve_cloud_audio != Some(true) {
            return OpResult::err("explicit selected-range audio upload approval is required");
        }
        let Some(model) = range.transcription_model.as_deref() else {
            return OpResult::err("choose a transcription model");
        };
        if ai_connection::provider::validate_model(model).is_err() {
            return OpResult::err("invalid transcription model");
        }
        let runtime = state.24.lock().unwrap();
        if runtime.config.protocol == ai_connection::profiles::Protocol::Anthropic
            || !runtime.has_key
        {
            return OpResult::err(
                "select an OpenAI-compatible transcription provider with a key; Claude Messages audio is unsupported",
            );
        }
        Some(runtime.generation)
    } else {
        None
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let session = match editor_analysis_guard(&state, &expected_revision, &cancel) {
        Ok(s) => s,
        Err(e) => return OpResult::err(e),
    };
    if let Err(e) = editor_analysis_mapping(&session.project, &range) {
        return OpResult::err(e);
    }
    let mut local = editor_analysis_state().lock().unwrap();
    local.completed.retain(|_, e| {
        e.created.elapsed().as_secs() < 120
            && !e.cancel.load(Ordering::Acquire)
            && !(e.claimed.load(Ordering::Acquire) && Arc::strong_count(e) == 1)
    });
    if local.completed.len() >= 2 {
        return OpResult::err("clear or attach previous analysis first");
    }
    local.requests.retain(|_, request| {
        let valid =
            !request.cancel.load(Ordering::Acquire) && request.created.elapsed().as_secs() < 120;
        if !valid {
            request.cancel.store(true, Ordering::Release);
        }
        valid
    });
    if !local.requests.is_empty() {
        return OpResult::err("local analysis already pending");
    }
    let id = uuid::Uuid::new_v4().to_string();
    local.requests.insert(
        id.clone(),
        EditorAnalysisRequest {
            provider_generation,
            revision: expected_revision,
            range,
            cancel,
            created: std::time::Instant::now(),
            started: false,
        },
    );
    OpResult::ok(id)
}

#[tauri::command]
fn cancel_editor_local_analysis(request_id: String, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    if let Some(request) = editor_analysis_state()
        .lock()
        .unwrap()
        .requests
        .get(&request_id)
    {
        request.cancel.store(true, Ordering::Release);
    }
    if let Some(evidence) = editor_analysis_state()
        .lock()
        .unwrap()
        .completed
        .remove(&request_id)
    {
        evidence.cancel.store(true, Ordering::Release);
    }
    OpResult::ok(())
}

#[tauri::command]
async fn run_editor_local_analysis(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<serde_json::Value> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    let request = {
        let mut local = editor_analysis_state().lock().unwrap();
        let Some(request) = local.requests.get_mut(&request_id) else {
            return OpResult::err("analysis approval unavailable");
        };
        if request.started || request.created.elapsed().as_secs() >= 120 {
            return OpResult::err("analysis approval used or expired");
        }
        request.started = true;
        request.clone()
    };
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = worker.state();
        let session = editor_analysis_guard(&state, &request.revision, &request.cancel)?;
        let (asset_id, source_start, source_end) = editor_analysis_mapping(&session.project, &request.range)?;
        let output = Path::new(&session.output_path).canonicalize().map_err(|_| "project path unavailable")?;
        let root = if output.is_dir() { output.clone() } else { output.parent().ok_or("project root unavailable")?.to_owned() };
        let asset = session.project.assets.iter().find(|a| a.id == asset_id).ok_or("asset unavailable")?;
        let path = editor_scoped_path(&root, &asset.relative_path, false)?;
        let mut options = OpenOptions::new(); options.read(true);
        #[cfg(windows)] { use std::os::windows::fs::OpenOptionsExt; options.share_mode(1).custom_flags(0x00200000); }
        // Keep this read lease alive through hashing/decoding; Windows denies
        // write/delete replacement while FFmpeg consumes the same owned file.
        let mut lease = options.open(&path).map_err(|_| "analysis asset is busy or unavailable")?;
        let metadata = lease.metadata().map_err(|_| "analysis asset metadata unavailable")?;
        if editor_is_link(&metadata) || !metadata.is_file() { return Err("linked or invalid analysis asset".into()); }
        let started = std::time::Instant::now();
        let mut digest = Sha256::new(); let mut buffer = [0u8; 64 * 1024];
        loop {
            if request.cancel.load(Ordering::Acquire) || started.elapsed().as_secs() >= 30 {
                return Err("analysis input verification canceled or timed out".into());
            }
            let count = lease.read(&mut buffer).map_err(|_| "analysis input verification failed")?;
            if count == 0 { break; } digest.update(&buffer[..count]);
        }
        let hash = format!("{:x}", digest.finalize());
        let cache_key = editor_digest(&serde_json::to_vec(&(kelios_encode::ANALYSIS_VERSION,
            &request.revision.session_id, &request.revision.revision, &asset_id, &hash,
            &request.range.start, &request.range.end, source_start, source_end, &request.range.modality,
            &request.range.transcript_id, &request.range.transcription_model, request.provider_generation))
            .map_err(|_| "analysis key unavailable")?);
        let cached = editor_analysis_state().lock().unwrap().cache.iter().find(|(key, _)| key == &cache_key).map(|(_, value)| value.clone());
        let cached = cached.filter(|_| request.range.modality == "audio");
        let ticks = f64::from(session.project.timebase.ticks_per_second);
        let start = source_start as f64 / ticks; let duration = (source_end - source_start) as f64 / ticks;
        let mut evidence = if let Some(value) = cached { value["evidence"].clone() } else if request.range.modality == "transcribe" {
            let (config,key)={
                let runtime=state.24.lock().unwrap();
                if request.provider_generation!=Some(runtime.generation){return Err("transcription provider changed".into());}
                let key=ai_connection::credentials::read(&runtime.credential_target()).map_err(|_|"secure credential unavailable")?.ok_or("transcription key missing")?;
                (runtime.config.clone(),key)
            };
            let wav=kelios_encode::extract_analysis_audio_wav(&path,start,duration,&request.cancel).map_err(|_|"approved audio range could not be decoded")?;
            let actual_end=source_start.saturating_add(((wav.len()-44)/2) as u64*u64::from(session.project.timebase.ticks_per_second)/16000).min(source_end);
            tauri::async_runtime::block_on(ai_connection::transcription::transcribe(&config,&key,
                request.range.transcription_model.as_deref().ok_or("transcription model missing")?,wav,source_start,actual_end,session.project.timebase.ticks_per_second,&request.cancel))
                .map_err(|e|if e==ai_connection::AiError::UnsupportedModel {
                    "The selected transcription endpoint/model does not support word timestamps. Choose a compatible transcription model or import SRT/VTT.".to_owned()
                }else{e.message().to_owned()})?
        } else if request.range.modality=="transcript" {
            let transcript=session.project.transcripts.iter().find(|t|Some(&t.id)==request.range.transcript_id.as_ref()).ok_or("choose an imported transcript")?;
            let a=kelios_ai_contract::Ticks(request.range.start.clone()).value()?;
            let b=kelios_ai_contract::Ticks(request.range.end.clone()).value()?;
            let words=transcript.segments.iter().flat_map(|s|&s.words).filter(|w|w.start_ticks>=a&&w.end_ticks<=b)
                .take(2001).map(|w|serde_json::json!({"id":w.id,"text":w.text,"timeline_start":w.start_ticks.to_string(),"timeline_end":w.end_ticks.to_string()})).collect::<Vec<_>>();
            if words.is_empty()||words.len()>2000||serde_json::to_vec(&words).map_err(|_|"transcript unavailable")?.len()>64*1024{return Err("transcript range is empty or exceeds limits".into());}
            serde_json::json!({"kind":"stored_transcript","transcript_id":transcript.id,"words":words,"alignment":"imported_word_times_may_be_estimated"})
        } else if request.range.modality == "audio" {
            let evidence = kelios_encode::analyze_local_audio(&path, start, duration, &request.cancel)
                .map_err(|_| "local audio analysis failed, exceeded limits or was canceled")?;
            serde_json::json!({"kind":"local_amplitude_measurement","decoded_seconds":evidence.decoded_duration_seconds,
                "windows":evidence.windows.iter().map(|w| serde_json::json!({"source_start_seconds":w.source_start_seconds,
                    "source_end_seconds":w.source_end_seconds,"rms_dbfs":w.rms_dbfs,"peak_dbfs":w.peak_dbfs,
                    "low_amplitude":w.low_amplitude})).collect::<Vec<_>>(),
                "limitations":"Not speech, silence, mistake detection or LUFS. No cuts are recommended."})
        } else {
            let timestamps = (0..4).map(|index| start + duration * index as f64 / 4.0).collect::<Vec<_>>();
            let frames = kelios_encode::extract_local_frames(&path, start, duration, &timestamps, &request.cancel)
                .map_err(|_| "local frame extraction failed, exceeded limits or was canceled")?;
            use base64::Engine;
            serde_json::json!({"kind":"local_sampled_frames","frames":frames.iter().map(|f| serde_json::json!({
                "requested_source_seconds":f.requested_source_seconds,"decoded_source_seconds":f.decoded_source_seconds,"bytes":f.jpeg.len(),
                "data_url":format!("data:image/jpeg;base64,{}",base64::engine::general_purpose::STANDARD.encode(&f.jpeg))})).collect::<Vec<_>>(),
                "limitations":"Sparse source frames with range-checked decoded PTS. Not the rendered composite; camera/effects/annotations are absent."})
        };
        let clip=session.project.tracks.iter().flat_map(|t|&t.clips).find(|c|c.id==request.range.clip).ok_or("analysis clip changed")?;
        if let Some(frames)=evidence["frames"].as_array_mut() {
            for frame in frames {
                let source=(frame["decoded_source_seconds"].as_f64().ok_or("frame timestamp missing")?*ticks).round() as u64;
                frame["timeline_ticks"]=serde_json::json!((clip.timeline_start_ticks+clip.timeline_offset_at(source.saturating_sub(clip.source_start_ticks))).to_string());
            }
        }
        if let Some(windows)=evidence["windows"].as_array_mut() {
            for window in windows {
                for (source_key,timeline_key) in [("source_start_seconds","timeline_start"),("source_end_seconds","timeline_end")] {
                    let source=(window[source_key].as_f64().ok_or("audio timestamp missing")?*ticks).round() as u64;
                    window[timeline_key]=serde_json::json!((clip.timeline_start_ticks+clip.timeline_offset_at(source.saturating_sub(clip.source_start_ticks))).to_string());
                }
            }
        }
        if let Some(words)=evidence["words"].as_array_mut() {
            for word in words {
                if let (Some(a),Some(b))=(word["source_start"].as_str().and_then(|v|v.parse::<u64>().ok()),word["source_end"].as_str().and_then(|v|v.parse::<u64>().ok())) {
                    word["timeline_start"]=serde_json::json!((clip.timeline_start_ticks+clip.timeline_offset_at(a.saturating_sub(clip.source_start_ticks))).to_string());
                    word["timeline_end"]=serde_json::json!((clip.timeline_start_ticks+clip.timeline_offset_at(b.saturating_sub(clip.source_start_ticks))).to_string());
                }
            }
        }
        let _publication = state.20.lock().unwrap();
        editor_analysis_guard(&state, &request.revision, &request.cancel)?;
        let result = serde_json::json!({"version":kelios_encode::ANALYSIS_VERSION,"clip":request.range.clip,
            "revision":request.revision,
            "timeline_start":request.range.start,"timeline_end":request.range.end,
            "source_start":source_start.to_string(),"source_end":source_end.to_string(),
            "timebase":session.project.timebase,"evidence":evidence,"cloud_upload":request.range.modality=="transcribe"});
        let mut local = editor_analysis_state().lock().unwrap();
        if request.cancel.load(Ordering::Acquire) { return Err("local analysis canceled".into()); }
        if serde_json::to_vec(&result).map_err(|_| "analysis serialization failed")?.len() > 6 * 1024 * 1024 {
            return Err("analysis evidence exceeds cache limit".into());
        }
        if local.cache.len() >= 8 { local.cache.pop_front(); }
        let mut cached = result.clone();
        if let Some(frames) = cached["evidence"]["frames"].as_array_mut() {
            for frame in frames { if let Some(frame) = frame.as_object_mut() { frame.remove("data_url"); } }
        }
        local.cache.push_back((cache_key, cached));
        Ok::<_, String>((result, lease, request))
    }).await;
    editor_analysis_state()
        .lock()
        .unwrap()
        .requests
        .remove(&request_id);
    match result {
        Ok(Ok((mut value, lease, request))) => {
            let state: State<AppState> = app.state();
            let _publication = state.20.lock().unwrap();
            if let Err(e) = editor_analysis_guard(&state, &request.revision, &request.cancel) {
                return OpResult::err(e);
            }
            if request.cancel.load(Ordering::Acquire) {
                return OpResult::err("local analysis canceled");
            }
            value["evidence_id"] = serde_json::json!(request_id);
            editor_analysis_state().lock().unwrap().completed.insert(
                request_id,
                Arc::new(EditorAnalysisAttachment {
                    claimed: AtomicBool::new(false),
                    revision: request.revision,
                    evidence: value.clone(),
                    created: std::time::Instant::now(),
                    cancel: request.cancel,
                    _lease: lease,
                }),
            );
            OpResult::ok(value)
        }
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("local analysis worker failed"),
    }
}

#[cfg(test)]
mod editor_analysis_tests {
    use super::*;
    #[test]
    fn planning_evidence_is_bounded_and_images_require_explicit_approval() {
        let fixture = |value| EditorAnalysisAttachment {
            claimed: AtomicBool::new(false),
            revision: EditorRevision::fresh(),
            evidence: value,
            created: std::time::Instant::now(),
            cancel: Arc::new(AtomicBool::new(false)),
            _lease: File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap(),
        };
        let frames = fixture(
            serde_json::json!({"evidence":{"kind":"local_sampled_frames","frames":[{"data_url":"data:image/jpeg;base64,/9j/2Q==","decoded_source_seconds":1.0}]}}),
        );
        let (metadata, images) = analysis_planning_context(&frames, false);
        assert!(images.is_empty());
        assert!(metadata["evidence"]["frames"][0].get("data_url").is_none());
        let (_, images) = analysis_planning_context(&frames, true);
        assert_eq!(images.len(), 1);
        let audio = fixture(
            serde_json::json!({"evidence":{"kind":"local_amplitude_measurement","windows":(0..1200).map(|i|serde_json::json!({"source_start_seconds":i as f64/10.0})).collect::<Vec<_>>()}}),
        );
        let (metadata, images) = analysis_planning_context(&audio, false);
        assert!(images.is_empty());
        assert_eq!(
            metadata["evidence"]["windows"].as_array().unwrap().len(),
            32
        );
        assert_eq!(metadata["evidence"]["omitted_measurement_windows"], 1168);
        assert!(serde_json::to_vec(&metadata).unwrap().len() < 8192);
    }
    fn range(start: &str, end: &str) -> EditorAnalysisRange {
        EditorAnalysisRange {
            transcription_model: None,
            transcript_id: None,
            clip: "clip-screen".into(),
            start: start.into(),
            end: end.into(),
            modality: "frames".into(),
        }
    }
    #[test]
    fn source_mapping_respects_speed_and_source_offsets() {
        let mut project = ProjectManifest::new("analysis", 10.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let mapped = editor_analysis_mapping(&project, &range("1000000", "2000000")).unwrap();
        assert_eq!((mapped.1, mapped.2), (1_000_000, 2_000_000));
        let clip = &mut project.tracks[0].clips[0];
        clip.duration_ticks = 5_000_000;
        clip.source_duration_ticks = Some(10_000_000);
        clip.speed_milli = 2000;
        project.duration_ticks = 5_000_000;
        let mapped = editor_analysis_mapping(&project, &range("1000000", "2000000")).unwrap();
        assert_eq!((mapped.1, mapped.2), (2_000_000, 4_000_000));
        project.tracks[0].clips[0].source_start_ticks = 1_000_000;
        let mapped = editor_analysis_mapping(&project, &range("1000000", "2000000")).unwrap();
        assert_eq!((mapped.1, mapped.2), (3_000_000, 5_000_000));
    }
    #[test]
    fn analysis_range_and_modality_fail_closed() {
        let mut project = ProjectManifest::new("analysis", 10.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        for request in [
            range("0", "10000001"),
            range("2000000", "1000000"),
            range("01", "1000000"),
        ] {
            assert!(editor_analysis_mapping(&project, &request).is_err());
        }
        project.tracks[0].clips[0].timeline_start_ticks = 1_000_000;
        assert!(editor_analysis_mapping(&project, &range("0", "2000000")).is_err());
        let mut unsupported = range("1000000", "2000000");
        unsupported.modality = "cloud".into();
        assert!(editor_analysis_mapping(&project, &unsupported).is_err());
    }
}
