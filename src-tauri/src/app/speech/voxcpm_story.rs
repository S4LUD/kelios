use super::*;

#[derive(Deserialize)]
struct CueFile {version:u32,sample_rate:u32,total_samples:u64,cues:Vec<SampleCue>}
#[derive(Deserialize)]
struct SampleCue {text:String,start_samples:u64,end_samples:u64}

pub fn story_installed(root:&Path)->bool {
    std::fs::read(root.join("bundle.json")).ok().filter(|bytes|bytes.len()<=2*1024*1024)
        .and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|value|value["story_protocol"].as_u64()==Some(2)) && super::super::packs::worker_update::current(root) && executable(root).is_file()
}
pub fn verify_story_runtime(root:&Path,cancel:&AtomicBool)->Result<(),String> {
    if cancel.load(Ordering::Acquire){return Err("Voice pack operation canceled.".into());}
    if !story_installed(root){return Err("Download the updated voice runtime first. Your installed model is reused.".into());}
    let (manifest,bytes)=read_manifest(root)?;
    let canonical=dunce::canonicalize(root).map_err(|_|"Story runtime is unavailable.")?;
    let mut files=Vec::new();
    for entry in manifest.files.iter().filter(|entry|!entry.path.starts_with("model/")) {
        let file=dunce::canonicalize(root.join(&entry.path)).map_err(|_|"Story runtime is incomplete.")?;
        if !file.starts_with(&canonical){return Err("Invalid story runtime path.".into());}
        files.push((file,entry.sha256.clone()));
    }
    verify_cached_entries(&canonical,"story",&bytes,&files,cancel)
}

pub fn generate_story(root:&Path,runtime:&Path,working:&Path,text:&str,options:&kelios_project::VoxCpmOptions,
    reference:Option<&Path>,ticks:u32,cancel:&AtomicBool)->Result<Vec<kelios_project::StoryCue>,String> {
    options.validate()?;
    verify_story_runtime(runtime,cancel)?;
    plan_status(working,0,0,"verifying")?;verify(root,cancel)?;
    let folder=working.join("story");std::fs::create_dir_all(&folder).map_err(|_|"Cannot prepare story narration.")?;
    let request=serde_json::json!({"version":2,"model":root.join("model"),"output":folder,
        "utterances":[{"text":text,"filename":"voice-0.wav"}],"options":options,"reference":reference});
    let input=folder.join("voxcpm-request.json");
    std::fs::write(&input,serde_json::to_vec(&request).map_err(|_|"Cannot prepare story request.")?).map_err(|_|"Cannot prepare story request.")?;
    plan_status(working,0,0,"generating")?;
    run_worker(runtime,&input,working,cancel,&folder.join("voxcpm-progress.txt"))
        .map_err(|e|if cancel.load(Ordering::Acquire){e}else{worker_error(&folder,e)})?;
    plan_status(working,0,0,"assembling")?;
    let output=folder.join("voice-0.wav");
    let (_,_,bytes)=longform::pcm(&output)?;
    let mut json=Vec::new();File::open(folder.join("story-cues.json")).map_err(|_|"Story timing guides are unavailable.")?.take(256*1024+1)
        .read_to_end(&mut json).map_err(|_|"Cannot read story timing guides.")?;
    if json.len()>256*1024 {return Err("Story timing guides are too large.".into());}
    let cues=validate_cues(&json,text,bytes/2,ticks)?;
    if cancel.load(Ordering::Acquire){return Err("Voice creation canceled.".into());}
    std::fs::copy(output,working.join("voice-0.wav")).map_err(|_|"Cannot prepare finished story audio.")?;
    plan_status(working,cues.len() as u64,cues.len() as u64,"complete")?;Ok(cues)
}

fn validate_cues(json:&[u8],text:&str,samples:u64,ticks:u32)->Result<Vec<kelios_project::StoryCue>,String> {
    let file:CueFile=serde_json::from_slice(json).map_err(|_|"Invalid story timing guides.")?;
    if file.version!=1 || file.sample_rate!=48000 || file.total_samples!=samples || ticks==0
        || samples==0 || samples>48000*600 || file.cues.is_empty() || file.cues.len()>500 {
        return Err("Invalid story timing guides.".into());
    }
    let compact=|text:&str|text.chars().filter(|c|!c.is_whitespace()).collect::<String>();
    if compact(&file.cues.iter().map(|c|c.text.as_str()).collect::<String>())!=compact(text) {return Err("Story timing text does not match the script.".into());}
    let mut previous=0;let mut result=Vec::new();
    for cue in file.cues {
        if cue.text.trim().is_empty() || cue.text.chars().count()>240 || cue.start_samples!=previous
            || cue.start_samples>=cue.end_samples || cue.end_samples>samples {return Err("Invalid story timing guides.".into());}
        previous=cue.end_samples;
        let at=|samples|((u128::from(samples)*u128::from(ticks))/48000) as u64;
        result.push(kelios_project::StoryCue{text:cue.text,start_ticks:at(cue.start_samples),end_ticks:at(cue.end_samples)});
    }
    if previous!=samples {return Err("Incomplete story timing guides.".into());}Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guides_require_complete_matching_audio_and_script_without_estimated_timing() {
        let valid=serde_json::json!({"version":1,"sample_rate":48000,"total_samples":96000,
            "cues":[{"text":"Hello.","start_samples":0,"end_samples":48000},{"text":"世界。","start_samples":48000,"end_samples":96000}]});
        let bytes=serde_json::to_vec(&valid).unwrap();let cues=validate_cues(&bytes,"Hello.\n世界。",96000,1_000_000).unwrap();
        assert_eq!(cues[1].start_ticks,1_000_000);assert_eq!(cues[1].end_ticks,2_000_000);
        assert!(validate_cues(&bytes,"Wrong script",96000,1_000_000).is_err());
        assert!(validate_cues(&bytes,"Hello. 世界。",95000,1_000_000).is_err());
        let mut overlap=valid;overlap["cues"][1]["start_samples"]=1.into();
        assert!(validate_cues(&serde_json::to_vec(&overlap).unwrap(),"Hello. 世界。",96000,1_000_000).is_err());
    }
    #[test]
    #[ignore="Explicit acceptance of a real frozen-worker synthetic story output and staged runtime"]
    fn real_story_runtime_and_output() {
        let runtime=PathBuf::from(std::env::var_os("KELIOS_STORY_RUNTIME").expect("Set the staged story runtime"));
        let output=PathBuf::from(std::env::var_os("KELIOS_STORY_AUDIO").expect("Set the synthetic story output directory"));
        verify_story_runtime(&runtime,&AtomicBool::new(false)).unwrap();
        let (_,_,bytes)=longform::pcm(&output.join("voice-0.wav")).unwrap();
        let cues=validate_cues(&std::fs::read(output.join("story-cues.json")).unwrap(),"The little doll waved. Monika smiled.",bytes/2,1_000_000).unwrap();
        assert_eq!(cues.len(),2);assert_eq!(cues[0].end_ticks,cues[1].start_ticks);
        println!("Verified frozen story runtime integrity and real cloned PCM/cue contract: {} samples",bytes/2);
    }
    #[test]
    #[ignore="Explicit real frozen CUDA-runtime Auto-to-CPU fallback; uses synthetic reference and may take minutes"]
    fn real_device_fallback() {
        let runtime=PathBuf::from(std::env::var_os("KELIOS_STORY_RUNTIME").expect("Set the staged GPU runtime"));
        let root=PathBuf::from(std::env::var_os("KELIOS_TEST_VOX_PACK").expect("Set the existing model pack"));
        let reference=PathBuf::from(std::env::var_os("KELIOS_SYNTHETIC_REFERENCE").expect("Set a synthetic test reference"));
        assert!(gpu_installed(&runtime));assert!(probe_devices(&runtime).unwrap().iter().all(|gpu|gpu.index!=15));
        let parent=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/voice-device");
        let work=tempfile::Builder::new().prefix("fallback-acceptance-").tempdir_in(parent).unwrap().keep();
        let mut options=kelios_project::VoxCpmOptions{mode:kelios_project::VoxCpmMode::Clone,consent:true,
            reference_id:Some(uuid::Uuid::new_v4().to_string()),..Default::default()};
        options.execution.gpu_index=15;
        let started=Instant::now();
        let cues=generate_story(&root,&runtime,&work,"The little doll waved. Monika smiled.",&options,Some(&reference),1_000_000,&AtomicBool::new(false)).unwrap();
        let execution:serde_json::Value=serde_json::from_slice(&std::fs::read(work.join("story/execution.json")).unwrap()).unwrap();
        assert_eq!(execution["device"],"cpu");assert_eq!(execution["label"],"CPU · GPU attempt failed");
        assert!(work.join("story/voxcpm-cpu-request.json").is_file());assert_eq!(cues.len(),2);
        assert!(work.join("story/attempt-cpu-15/story-state.json").is_file());
        println!("Native Auto GPU-failure/fresh-CPU speech acceptance passed in {:.2}s: {}",started.elapsed().as_secs_f64(),work.display());
    }
    #[test]
    #[ignore="Explicit real packaged-worker cancellation; stops during startup and adds no audio"]
    fn real_background_worker_cancel() {
        let runtime=PathBuf::from(std::env::var_os("KELIOS_STORY_RUNTIME").expect("Set the qualified GPU runtime"));
        let root=PathBuf::from(std::env::var_os("KELIOS_TEST_VOX_PACK").expect("Set the existing model pack"));
        let work=tempfile::tempdir().unwrap();let input=work.path().join("request.json");
        let request=serde_json::json!({"version":2,"model":root.join("model"),"output":work.path(),
            "utterances":[{"text":"Hello.","filename":"voice-0.wav"}],"options":{"mode":"narration","execution":{"device":"cpu","gpu_index":0,"low_vram":true}}});
        std::fs::write(&input,serde_json::to_vec(&request).unwrap()).unwrap();
        let cancel=std::sync::Arc::new(AtomicBool::new(false));let signal=cancel.clone();
        let controller=std::thread::spawn(move||{std::thread::sleep(Duration::from_secs(2));signal.store(true,Ordering::Release);});
        let start=Instant::now();let result=run_worker(&runtime,&input,work.path(),&cancel,&work.path().join("voxcpm-progress.txt"));
        controller.join().unwrap();assert!(result.unwrap_err().contains("canceled"));
        assert!(start.elapsed()<Duration::from_secs(15));assert!(!work.path().join("voice-0.wav").exists());
    }
}
