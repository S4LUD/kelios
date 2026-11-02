use super::*;

#[test]
#[ignore="Requires the verified local English caption pack; no network, webcam or microphone"]
fn real_recognition_words_survive_caption_sync_save_and_seek() {
    let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/speech");
    let input=root.join("model/test_wavs/0.wav");let original=std::fs::read(&input).unwrap();
    let duration=(original.len()-44) as u64*1_000_000/32000;
    let recognizer=local_speech::Recognizer::open(root).unwrap();
    let words=recognizer.transcribe(&original,0,duration,1_000_000,&AtomicBool::new(false)).unwrap();
    assert!(words.len()>10);assert!(words.iter().any(|word|word.text.eq_ignore_ascii_case("Well,")));
    let measured=words.into_iter().enumerate().map(|(index,word)|TranscriptWord{id:format!("word-{index}"),text:word.text,start_ticks:word.start,end_ticks:word.end}).collect::<Vec<_>>();
    let mut project=ProjectManifest::new("real-sync",duration as f64/1_000_000.0,30);
    project.assets.push(ProjectAsset{id:"speech".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:false,relative_path:"speech.wav".into(),duration_ticks:duration,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"speech".into(),timeline_start_ticks:0,as_element:false}).unwrap();
    let track=project.tracks[0].id.clone();
    project.transcripts.push(kelios_project::generated_captions(track.clone(),measured.clone(),1_000_000).unwrap());
    project.captions_enabled=true;
    assert_eq!(project.sync_caption_words(&track,&measured).unwrap(),measured.len());
    project.caption_highlight.enabled=true;
    for segment in &project.transcripts[0].segments {
        for word in &segment.words {
            let (a,b)=project.active_caption_word(segment,word.start_ticks).unwrap();
            assert_eq!(&segment.text()[a..b],word.text);
            assert_eq!(project.active_caption_word(segment,segment.end_ticks),None);
        }
    }
    let saved=kelios_project::encode_manifest(&project).unwrap();
    assert_eq!(kelios_project::decode_manifest(&saved,"real-sync").unwrap(),project);
    assert_eq!(std::fs::read(input).unwrap(),original);
}

#[test]
#[ignore="Read-only verification of caption word sync against a local project directory"]
fn project_directory_caption_word_sync_succeeds() {
    let Some(project_dir)=std::env::var_os("KELIOS_CAPTION_TEST_PROJECT") else {return;};
    let project_dir=PathBuf::from(project_dir);
    let bytes=std::fs::read(project_dir.join("project.json")).unwrap();
    let mut project=kelios_project::decode_manifest(&bytes,"test").unwrap();
    let track_id=project.transcripts[0].source_track_id.clone().unwrap();
    let chunks=kelios_project::caption_chunks(&project,&track_id).unwrap();
    let speech_root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/speech");
    let cancel=AtomicBool::new(false);
    let recognizer=local_speech::Recognizer::open(speech_root).unwrap();
    let ticks=project.timebase.ticks_per_second;
    let mut words:Vec<TranscriptWord>=Vec::new();
    for chunk in chunks {
        let asset=project.assets.iter().find(|a|a.id==chunk.clip.asset_id).unwrap();
        let asset=project.original_audio_asset(&asset.id).unwrap();
        let path=project_dir.join(&asset.relative_path);
        let mut context=chunk.clone();
        context.start=chunk.start.saturating_sub(u64::from(ticks)*2).max(chunk.clip.source_start_ticks);
        context.end=chunk.end.saturating_add(u64::from(ticks)*2)
            .min(chunk.clip.source_start_ticks.saturating_add(chunk.clip.source_duration_ticks()));
        let wav=kelios_encode::extract_analysis_audio_wav(
            &path,
            context.start as f64/f64::from(ticks),
            (context.end-context.start) as f64/f64::from(ticks),
            &cancel,
        ).unwrap();
        let actual_end=context.start
            .saturating_add(((wav.len().saturating_sub(44))/2) as u64*u64::from(ticks)/16000)
            .min(context.end);
        context.end=actual_end;
        for word in recognizer.transcribe(&wav,context.start,actual_end,ticks,&cancel).unwrap() {
            let midpoint=word.start+(word.end-word.start)/2;
            if midpoint<chunk.start || midpoint>=chunk.end {continue;}
            let placed=kelios_project::caption_word(&context,word.text,word.start,word.end,words.len()).unwrap();
            if let Some(previous)=words.last_mut() {
                assert!(placed.start_ticks>previous.start_ticks);
                previous.end_ticks=previous.end_ticks.min(placed.start_ticks);
            }
            words.push(placed);
        }
    }
    let transcript=kelios_project::generated_captions(track_id.clone(),words,ticks).unwrap();
    let measured=transcript.segments.iter().flat_map(|s|s.words.clone()).collect::<Vec<_>>();
    let synced_count=project.sync_caption_words(&track_id,&measured).unwrap();
    project.validate().unwrap();
    assert!(project.transcripts[0].segments.iter().all(|s|project.caption_sync_state(s)==kelios_project::CaptionSyncState::Aligned));
    eprintln!("Successfully synced {synced_count} words across {} segments!",project.transcripts[0].segments.len());
}
