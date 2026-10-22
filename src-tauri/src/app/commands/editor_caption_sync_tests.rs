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
