#[derive(Clone)]
struct PreparedVoice {
    filename: String,
    start: u64,
    duration: u64,
    waveform: Option<kelios_project::AudioWaveform>,
    guides:Vec<kelios_project::StoryCue>,
}
#[derive(Serialize)]
struct VoicePart {
    text: String,
    caption_number: Option<usize>,
    start: u64,
    end: Option<u64>,
    limit: Option<u64>,
}
#[derive(Clone)]
struct NarrationJob {
    recipe:Option<NarrationRecipe>,
    reference:Option<editor_narration_voxcpm::VoiceReference>,
    retry_key:String,
    id: String,
    revision: EditorRevision,
    timebase:u32,
    caption_snapshot:Option<kelios_project::TranscriptTrack>,
    started:std::time::Instant,
    device_label:String,
    output_path: String,
    caption_track: Option<String>,
    caption_segment: Option<String>,
    preview: bool,
    completed: Arc<AtomicU64>,
    total: u64,
    cancel: Arc<AtomicBool>,
    temporary: Arc<tempfile::TempDir>,
    outcome: Arc<Mutex<Option<Result<Vec<PreparedVoice>, String>>>>,
}
#[derive(Clone,Serialize)]
struct NarrationRecipe {
    text:String,start_ticks:u64,caption_track:Option<String>,caption_segment:Option<String>,
    story:bool,voice:kelios_project::NarrationOptions,voxcpm2:Option<kelios_project::VoxCpmOptions>,reference_name:Option<String>,
    create_captions:bool,
}
impl NarrationJob {
    fn can_retry(&self,key:&str)->bool {
        self.retry_key==key && !self.cancel.load(Ordering::Acquire)
            && self.outcome.lock().unwrap().as_ref().is_some_and(Result::is_err)
    }
}
fn narration_job_slot() -> &'static Mutex<Option<NarrationJob>> {
    static JOB: std::sync::OnceLock<Mutex<Option<NarrationJob>>> = std::sync::OnceLock::new();
    JOB.get_or_init(|| Mutex::new(None))
}
#[derive(Serialize)]
struct NarrationStatus {
    section_completed:u64,
    section_total:u64,
    phase:String,
    completed: u64,
    total: u64,
    state: String,
    error: Option<String>,
    device:String,
}
#[derive(Serialize)]
struct NarrationActivity {id:String,output_path:String,elapsed_seconds:u64,status:NarrationStatus,recipe:Option<NarrationRecipe>}
fn narration_status(job:&NarrationJob)->NarrationStatus {
    let outcome=job.outcome.lock().unwrap();
    let (state,error)=match outcome.as_ref(){None=>("running",None),Some(Ok(_))=>("ready",None),Some(Err(e))=>("failed",Some(e.clone()))};
    let (section_completed,section_total,phase)=local_speech::voxcpm::section_status(job.temporary.path()).unwrap_or((0,0,String::new()));
    let device=["story/execution.json","sections/execution.json"].into_iter().find_map(|path|
        std::fs::read(job.temporary.path().join(path)).ok().filter(|bytes|bytes.len()<4096)
            .and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value|value["label"].as_str().map(str::to_owned))).unwrap_or_else(||job.device_label.clone());
    NarrationStatus{section_completed,section_total,phase,completed:job.completed.load(Ordering::Acquire),total:job.total,state:state.into(),error,device}
}
#[tauri::command]
fn get_editor_narration_activity(window:tauri::WebviewWindow)->OpResult<Vec<NarrationActivity>> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    OpResult::ok(narration_job_slot().lock().unwrap().as_ref().filter(|job|!job.preview&&!job.cancel.load(Ordering::Acquire))
        .map(|job|NarrationActivity{id:job.id.clone(),output_path:job.output_path.clone(),elapsed_seconds:job.started.elapsed().as_secs(),status:narration_status(job),recipe:job.recipe.clone()}).into_iter().collect())
}
#[tauri::command]
async fn begin_editor_narration(
    text: String,
    start_ticks: u64,
    caption_track_id: Option<String>,
    caption_segment_id: Option<String>,
    expected_revision: EditorRevision,
    voice: Option<kelios_project::NarrationOptions>,
    preview: Option<bool>,
    voxcpm2: Option<kelios_project::VoxCpmOptions>,
    story:Option<bool>,
    create_captions:Option<bool>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(feature_policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    let voice = voice.unwrap_or_default();
    if let Err(error) = voice.validate() {
        return OpResult::err(error);
    }
    let preview = preview.unwrap_or(false);
    let story=story.unwrap_or(false);
    let create_captions=story && create_captions.unwrap_or(true);
    if story && (preview || voxcpm2.is_none() || caption_track_id.is_some()) {
        return OpResult::err("Choose VoxCPM2 and write a script for story narration.");
    }
    if preview && voxcpm2.is_some() {return OpResult::err("VoxCPM2 uses generated narration, not the Kokoro sample preview.");}
    if let Some(options)=voxcpm2.as_ref() {if let Err(e)=options.validate(){return OpResult::err(e);}}
    let reference=if let Some(id)=voxcpm2.as_ref().and_then(|o|o.reference_id.as_deref()) {
        match editor_narration_voxcpm::reference(id){Ok(r)=>Some(r),Err(e)=>return OpResult::err(e)}
    }else{None};
    let caption_track_id = if preview { None } else { caption_track_id };
    let caption_segment_id = if preview { None } else { caption_segment_id };
    if caption_segment_id.is_some() && caption_track_id.is_none() {
        return OpResult::err("Choose the caption track for this caption.");
    }
    let text = if preview {
        "Hello! I'm your narrator. This is how your voiceover will sound.".to_owned()
    } else {
        text
    };
    let start_ticks = if preview { 0 } else { start_ticks };
    if caption_track_id.is_none() && (text.trim().is_empty() || text.chars().count() > 4000) {
        return OpResult::err("Enter some text, up to 4,000 characters.");
    }
    if text.chars().any(|c|c.is_control()&&!c.is_whitespace()) {return OpResult::err("Remove unsupported control characters from the script.");}
    let state = app.state::<AppState>();
    let current = {
        let _guard = state.20.lock().unwrap();
        state.10.lock().unwrap().clone()
    };
    let Some(current) = current else {
        return OpResult::err("Open a project first.");
    };
    if let Err(e) = expected_revision.require_current(&current.edit_revision) {
        return OpResult::err(e);
    }
    if start_ticks > current.project.duration_ticks {
        return OpResult::err("Choose a position within the video.");
    }
    let script=text.clone();
    let parts = if let Some(id) = caption_track_id.as_ref() {
        let Some(transcript) = current.project.transcripts.iter().find(|t| &t.id == id) else {
            return OpResult::err("Generate captions first.");
        };
        if transcript.segments.is_empty() || transcript.segments.len() > 5000 {
            return OpResult::err("Choose a shorter set of captions.");
        }
        if caption_segment_id.as_ref().is_some_and(|id| !transcript.segments.iter().any(|segment| &segment.id==id)) {
            return OpResult::err("The selected caption no longer exists. Select it again.");
        }
        let mut parts = Vec::new();
        let mut letters = 0usize;
        let mut duration = 0u64;
        for (index, segment) in transcript.segments.iter().enumerate() {
            if caption_segment_id.as_ref().is_some_and(|id| &segment.id!=id) {continue;}
            let text = segment.text();
            let count = text.chars().count();
            letters = letters.saturating_add(count);
            duration = duration.saturating_add(segment.end_ticks - segment.start_ticks);
            if count == 0
                || count > 4000
                || letters > 400000
                || duration / u64::from(current.project.timebase.ticks_per_second) > 14400
            {
                return OpResult::err(
                    "These captions are too long. Create the voice in smaller sections.",
                );
            }
            parts.push(VoicePart {
                text,
                caption_number: Some(index + 1),
                start: segment.start_ticks,
                end: Some(segment.end_ticks),
                limit: match current.project.caption_voice_span_limit(id, index) {
                    Ok(limit) => Some(limit),
                    Err(error) => return OpResult::err(error),
                },
            });
        }
        parts
    } else {
        vec![VoicePart {
            text,
            caption_number: None,
            start: start_ticks,
            end: None,
            limit: None,
        }]
    };
    let root = match local_speech::packs::root(&app,"kokoro") {
        Ok(root) => root,
        Err(_) => return OpResult::err("Voice creation is unavailable."),
    };
    let vox_root=if voxcpm2.is_some(){match local_speech::voxcpm::root(&app){Ok(root)=>Some(root),Err(e)=>return OpResult::err(e)}}else{None};
    let device_runtime=if let Some(options)=voxcpm2.as_ref(){match local_speech::voxcpm::device_runtime(&app,options){Ok(root)=>root,Err(e)=>return OpResult::err(e)}}else{None};
    let story_runtime=if story {if let Some(runtime)=device_runtime.as_ref(){Some(runtime.clone())}else{match local_speech::packs::root(&app,"voxcpm2-story"){Ok(root)=>Some(root),Err(e)=>return OpResult::err(e)}}}else{None};
    let retry_key={
        use sha2::{Digest,Sha256};
        format!("{:x}",Sha256::digest(serde_json::json!({"parts":parts,"voice":voice,"voxcpm2":voxcpm2,
            "revision":expected_revision,"project":current.output_path,"preview":preview,
            "captionTrack":caption_track_id,"captionSegment":caption_segment_id,"story":story,"createCaptions":create_captions}).to_string().as_bytes()))
    };
    let mut temporary = match tempfile::Builder::new()
        .prefix("kelios-narration-")
        .tempdir()
    {
        Ok(t) => Arc::new(t),
        Err(_) => return OpResult::err("Could not prepare voice creation."),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = Arc::new(Mutex::new(None));
    let completed = Arc::new(AtomicU64::new(0));
    let id = uuid::Uuid::new_v4().to_string();
    let mut slot = narration_job_slot().lock().unwrap();
    if slot
        .as_ref()
        .is_some_and(|j| j.outcome.lock().unwrap().is_none())
    {
        return OpResult::err("Voice creation is already running.");
    }
    if slot.as_ref().is_some_and(|job|!job.preview&&!job.cancel.load(Ordering::Acquire)&&matches!(*job.outcome.lock().unwrap(),Some(Ok(_)))) {
        return OpResult::err("Your previous voiceover is ready. Add it to its project or discard it before starting another.");
    }
    // Reuse only this exact failed request, in this project revision. A changed
    // script, voice, timing or consent/reference ID never reuses old sections.
    if voxcpm2.is_some() {
        if let Some(old)=slot.as_ref().filter(|old|old.can_retry(&retry_key)) {
            temporary=old.temporary.clone();
        }
    }
    *slot = Some(NarrationJob {
        recipe:(!preview).then(||NarrationRecipe{text:script,start_ticks,caption_track:caption_track_id.clone(),caption_segment:caption_segment_id.clone(),story,create_captions,voice:voice.clone(),voxcpm2:voxcpm2.clone(),reference_name:reference.as_ref().map(|r|r.name.clone())}),
        reference:reference.clone(),
        retry_key,
        id: id.clone(),
        revision: expected_revision,
        timebase:current.project.timebase.ticks_per_second,
        caption_snapshot:caption_track_id.as_ref().and_then(|id|current.project.transcripts.iter().find(|t|&t.id==id)).cloned().map(|mut track|{if let Some(id)=caption_segment_id.as_ref(){track.segments.retain(|segment|&segment.id==id);}track}),
        started:std::time::Instant::now(),
        device_label:if device_runtime.is_some(){"Preparing processing device…".into()}else{"CPU".into()},
        output_path: current.output_path,
        caption_track: caption_track_id,
        caption_segment: caption_segment_id,
        preview,
        completed: completed.clone(),
        total: parts.len() as u64,
        cancel: cancel.clone(),
        temporary: temporary.clone(),
        outcome: outcome.clone(),
    });
    drop(slot);
    tauri::async_runtime::spawn_blocking(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let synth = if voxcpm2.is_none(){Some(local_speech::VoiceSynth::open_cancellable(root, &cancel)?)}else{None};
            let mut story_guides=Vec::new();
            if let Some(options)=voxcpm2.as_ref() {
                let utterances=parts.iter().enumerate().map(|(index,part)|local_speech::voxcpm::Utterance {
                    text:part.text.clone(),filename:if part.end.is_some(){format!("natural-{index}.wav")}else{format!("voice-{index}.wav")},
                }).collect();
                let reference_path=reference.as_ref().map(|r|r.temporary.path().join("reference.wav"));
                let root=vox_root.as_ref().ok_or("VoxCPM2 pack is unavailable.")?;
                if story {
                    story_guides=local_speech::voxcpm::generate_story(root,story_runtime.as_deref().ok_or("Story runtime is unavailable.")?,temporary.path(),&parts[0].text,options,reference_path.as_deref(),current.project.timebase.ticks_per_second,&cancel)?;
                } else {
                    if let Some(runtime)=device_runtime.as_ref(){local_speech::voxcpm::generate_with_runtime(root,runtime,temporary.path(),utterances,options,reference_path.as_deref(),&cancel)?;}
                    else {local_speech::voxcpm::generate(root,temporary.path(),utterances,options,reference_path.as_deref(),&cancel)?;}
                }
            }
            let mut voices = Vec::new();
            for (index, part) in parts.into_iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    return Err("Voice creation canceled.".into());
                }
                let filename = format!("voice-{index}.wav");
                let output = temporary.path().join(&filename);
                let natural = temporary.path().join(format!("natural-{index}.wav"));
                if let Some(synth)=synth.as_ref() {synth
                    .generate_with_options(
                        &part.text,
                        if part.end.is_some() {
                            &natural
                        } else {
                            &output
                        },
                        &cancel,
                        &voice,
                    )
                    .map_err(|e| {
                        if part.end.is_some() {
                            format!("Caption {}: {e}", part.caption_number.unwrap_or(index + 1))
                        } else {
                            e
                        }
                    })?;}
                let duration = if let Some(end) = part.end {
                    let ticks = f64::from(current.project.timebase.ticks_per_second);
                    let limit = part.limit.ok_or("Caption timing is unavailable.")?;
                    let duration = end - part.start;
                    if duration != limit {
                        return Err("Caption timing changed. Create the voice again.".into());
                    }
                    kelios_encode::fit_caption_voice(
                        &natural,
                        &output,
                        duration as f64 / ticks,
                        &cancel,
                    )
                    .map_err(|e| format!("Caption {}: {e}", part.caption_number.unwrap_or(index + 1)))?;
                    duration
                } else {
                    let probe = kelios_encode::probe_media(&output)
                        .map_err(|_| "Could not read the created voice.")?;
                    if !probe.has_audio
                        || !probe.duration_s.is_finite()
                        || !(0.01..=600.0).contains(&probe.duration_s)
                    {
                        return Err("Voice creation produced invalid audio.".into());
                    }
                    (probe.duration_s * f64::from(current.project.timebase.ticks_per_second))
                        .round() as u64
                };
                let waveform = kelios_encode::summarize_media_audio(&output).unwrap_or(None);
                voices.push(PreparedVoice {
                    filename,
                    start: part.start,
                    duration,
                    waveform,
                    guides:std::mem::take(&mut story_guides),
                });
                completed.fetch_add(1, Ordering::Release);
            }
            Ok(voices)
        }))
        .unwrap_or_else(|_| Err(String::from("Voice creation stopped. Your project was not changed.")));
        if let Err(err) = &result {
            record_release_error(err.as_str());
        }
        *outcome.lock().unwrap() = Some(result);
    });
    OpResult::ok(id)
}
#[tauri::command]
fn get_editor_narration_status(
    request_id: String,
    window: tauri::WebviewWindow,
) -> OpResult<NarrationStatus> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let slot = narration_job_slot().lock().unwrap();
    let Some(job) = slot.as_ref().filter(|j| j.id == request_id) else {
        return OpResult::err("Voice creation is unavailable.");
    };
    OpResult::ok(narration_status(job))
}
#[tauri::command]
fn cancel_editor_narration(request_id: String, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let mut slot = narration_job_slot().lock().unwrap();
    if let Some(job) = slot.as_mut().filter(|j| j.id == request_id) {
        job.cancel.store(true, Ordering::Release);
        job.reference=None;
    }
    OpResult::ok(())
}

#[tauri::command]
async fn get_editor_narration_preview(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(error) = native_feature_access(&app)
        .await
        .require(feature_policy::Feature::CreatorTools)
    {
        return OpResult::err(error);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let prepare = || -> Result<String, String> {
            let job = narration_job_slot()
                .lock()
                .unwrap()
                .as_ref()
                .filter(|job| job.id == request_id)
                .cloned()
                .ok_or("Voice preview is unavailable.")?;
            let state = app.state::<AppState>();
            let current = {
                let _guard = state.20.lock().unwrap();
                state.10.lock().unwrap().clone()
            }
            .ok_or("Open the original project first.")?;
            if job.output_path != current.output_path {
                return Err("The project changed. Preview the voice again.".into());
            }
            job.revision.require_current(&current.edit_revision)?;
            let bytes = narration_preview_bytes(&job)?;
            use base64::Engine;
            Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
        };
        match prepare() {
            Ok(encoded) => OpResult::ok(encoded),
            Err(error) => OpResult::err(error),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not prepare the voice preview."))
}

fn narration_preview_bytes(job: &NarrationJob) -> Result<Vec<u8>, String> {
    if !job.preview || job.cancel.load(Ordering::Acquire) {
        return Err("Voice preview is unavailable.".into());
    }
    if !matches!(job.outcome.lock().unwrap().as_ref(),Some(Ok(parts)) if parts.len()==1 && parts[0].filename=="voice-0.wav")
    {
        return Err("Voice preview is not ready.".into());
    }
    use std::io::Read;
    let path = job.temporary.path().join("voice-0.wav");
    let file = std::fs::File::open(path).map_err(|_| "Could not read the voice preview.")?;
    let mut bytes = Vec::new();
    file.take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the voice preview.")?;
    if bytes.len() > 4 * 1024 * 1024
        || bytes.len() < 44
        || !bytes.starts_with(b"RIFF")
        || &bytes[8..12] != b"WAVE"
        || job.cancel.load(Ordering::Acquire)
    {
        return Err("Voice preview is unavailable or too long.".into());
    }
    Ok(bytes)
}
#[tauri::command]
async fn apply_editor_narration(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        editor_narration_application::apply_narration(request_id, app)
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not add the created voice."))
}

#[cfg(test)]
mod narration_preview_tests {
    use super::*;
    #[test]
    fn cached_retry_requires_identical_failed_uncanceled_request() {
        let sample=job(false);
        assert!(!sample.can_retry("preview-fixture"));
        *sample.outcome.lock().unwrap()=Some(Err("interrupted worker".into()));
        assert!(sample.can_retry("preview-fixture"));
        assert!(!sample.can_retry("changed-script-or-project-or-reference"));
        sample.cancel.store(true,Ordering::Release);assert!(!sample.can_retry("preview-fixture"));
        sample.cancel.store(false,Ordering::Release);*sample.outcome.lock().unwrap()=None;
        assert!(!sample.can_retry("preview-fixture"));
    }
    pub(super) fn job(preview: bool) -> NarrationJob {
        let temporary = Arc::new(tempfile::tempdir().unwrap());
        let mut wave = vec![0u8; 44];
        wave[..4].copy_from_slice(b"RIFF");
        wave[8..12].copy_from_slice(b"WAVE");
        std::fs::write(temporary.path().join("voice-0.wav"), wave).unwrap();
        NarrationJob {
            recipe:None,reference:None,
            retry_key:"preview-fixture".into(),
            id: "preview".into(),
            revision: EditorRevision::fresh(),
            timebase:1_000_000,caption_snapshot:None,started:std::time::Instant::now(),device_label:"CPU".into(),
            output_path: "local-project".into(),
            caption_track: None,
            caption_segment: None,
            preview,
            completed: Arc::new(AtomicU64::new(1)),
            total: 1,
            cancel: Arc::new(AtomicBool::new(false)),
            temporary,
            outcome: Arc::new(Mutex::new(Some(Ok(vec![PreparedVoice {
                filename: "voice-0.wav".into(),
                start: 0,
                duration: 1,
                waveform: None,
                guides:Vec::new(),
            }])))),
        }
    }
    #[test]
    fn only_ready_uncanceled_preview_jobs_expose_audio() {
        let sample = job(true);
        assert_eq!(narration_preview_bytes(&sample).unwrap().len(), 44);
        assert!(narration_preview_bytes(&job(false)).is_err());
        sample.cancel.store(true, Ordering::Release);
        assert!(narration_preview_bytes(&sample).is_err());
        let sample = job(true);
        *sample.outcome.lock().unwrap() = None;
        assert!(narration_preview_bytes(&sample).is_err());
        *sample.outcome.lock().unwrap() = Some(Err("failed".into()));
        assert!(narration_preview_bytes(&sample).is_err());
    }
    #[test]
    fn preview_payloads_are_size_bounded_and_wav_only() {
        let sample = job(true);
        let path = sample.temporary.path().join("voice-0.wav");
        std::fs::write(&path, vec![0; 4 * 1024 * 1024 + 1]).unwrap();
        assert!(narration_preview_bytes(&sample).is_err());
        std::fs::write(&path, b"not audio").unwrap();
        assert!(narration_preview_bytes(&sample).is_err());
        sample
            .outcome
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()[0]
            .filename = "../../elsewhere.wav".into();
        assert!(narration_preview_bytes(&sample).is_err());
    }
}
