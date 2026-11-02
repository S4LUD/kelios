use super::*;
fn fixture()->(ProjectManifest,String,String,Vec<TranscriptWord>) {
    let mut p=ProjectManifest::new("words",8.0,30);
    p.assets.push(ProjectAsset{id:"speech".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:false,relative_path:"speech.wav".into(),duration_ticks:8_000_000,waveform:None});
    p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"speech".into(),timeline_start_ticks:0,as_element:false}).unwrap();
    p.apply_edit(EditOperation::AddCaption{start_ticks:0,end_ticks:4_000_000,text:"Hello, world!".into()}).unwrap();
    let id=p.transcripts[0].segments[0].id.clone();let track=p.tracks[0].id.clone();
    let words=vec![TranscriptWord{id:"a".into(),text:"hello".into(),start_ticks:500_000,end_ticks:1_000_000},TranscriptWord{id:"b".into(),text:"world".into(),start_ticks:2_000_000,end_ticks:2_500_000}];
    (p,track,id,words)
}
#[test] fn measured_words_highlight_only_during_speech_and_keep_punctuation() {
    let (mut p,track,id,words)=fixture();
    assert_eq!(p.caption_sync_state(&p.transcripts[0].segments[0]),CaptionSyncState::Estimated);
    p.sync_caption_words(&track,&words).unwrap();
    let segment=p.transcripts[0].segments[0].clone();
    assert_eq!(p.active_caption_word(&segment,600_000),None);
    p.apply_edit(EditOperation::SetCaptionHighlight{enabled:true,color_rgb:0xffd65a}).unwrap();
    assert_eq!(p.caption_sync_state(&segment),CaptionSyncState::Aligned);
    assert_eq!(p.active_caption_word(&segment,500_000),Some((0,6)));
    for ticks in [0,499_999,1_000_000,1_500_000,2_500_000,4_000_000] {assert_eq!(p.active_caption_word(&segment,ticks),None);}
    assert_eq!(p.active_caption_word(&segment,2_100_000),Some((7,13)));
    assert_eq!(p.caption_word_sync[&id].text,"Hello, world!");
    let saved=encode_manifest(&p).unwrap();assert_eq!(decode_manifest(&saved,"words").unwrap(),p);
}
#[test] fn display_extension_does_not_stretch_words_and_audio_edits_map_source_clock() {
    let (mut p,track,id,words)=fixture();p.sync_caption_words(&track,&words).unwrap();
    p.apply_edit(EditOperation::SetCaptionTiming{segment_id:id.clone(),start_ticks:0,end_ticks:6_000_000}).unwrap();
    assert_eq!(p.caption_word_intervals(&p.transcripts[0].segments[0])[1].2,2_000_000);
    let clip=p.tracks[0].clips[0].id.clone();
    p.apply_edit(EditOperation::TrimStart{clip_id:clip.clone(),delta_ticks:1_500_000}).unwrap();
    assert_eq!(p.caption_word_intervals(&p.transcripts[0].segments[0]).len(),1);
    // Imported audio does not expose a per-clip speed action yet. Exercise the
    // same rational source mapping used when a whole-track retime updates it.
    p.tracks[0].clips[0].duration_ticks/=2;p.tracks[0].clips[0].speed_milli=2000;
    let interval=p.caption_word_intervals(&p.transcripts[0].segments[0])[0];
    assert_eq!((interval.2,interval.3),(1_750_000,2_000_000));
    p.apply_edit(EditOperation::Move{clip_id:clip,delta_ticks:1_000_000}).unwrap();
    assert_eq!(p.caption_word_intervals(&p.transcripts[0].segments[0])[0].2,2_750_000);
}

#[test] fn measured_speech_is_available_outside_an_estimated_caption_display_window() {
    let (mut p,track,id,words)=fixture();p.sync_caption_words(&track,&words).unwrap();
    p.apply_edit(EditOperation::SetCaptionTiming{segment_id:id,start_ticks:750_000,end_ticks:2_250_000}).unwrap();
    let segment=&p.transcripts[0].segments[0];
    let speech=p.caption_speech_word_intervals(segment);
    let display=p.caption_word_intervals(segment);
    assert_eq!((speech[0].2,speech[0].3),(500_000,1_000_000));
    assert_eq!((speech[1].2,speech[1].3),(2_000_000,2_500_000));
    assert_eq!((display[0].2,display[1].3),(750_000,2_250_000));
}
#[test] fn mismatches_and_unsupported_languages_do_not_publish_partial_results() {
    let (mut p,track,_,mut words)=fixture();let before=p.clone();
    words[1].text="different".into();assert!(p.sync_caption_words(&track,&words).is_err());assert_eq!(p,before);
    for language in ["ja","ru","tl"] {
        p.transcripts[0].language=language.into();assert!(p.sync_caption_words(&track,&words).unwrap_err().contains("English"));
    }
}
#[test] fn splitting_linked_audio_requires_resync_and_deleted_captions_drop_metadata() {
    let (mut p,track,id,words)=fixture();p.sync_caption_words(&track,&words).unwrap();
    let clip=p.tracks[0].clips[0].id.clone();
    p.apply_edit(EditOperation::Split{clip_id:clip,timeline_ticks:1_500_000}).unwrap();
    assert_eq!(p.caption_sync_state(&p.transcripts[0].segments[0]),CaptionSyncState::Outdated);
    p.apply_edit(EditOperation::RemoveCaption{segment_id:id}).unwrap();assert!(p.caption_word_sync.is_empty());
}
#[test] fn preview_and_ass_share_centisecond_boundaries() {
    let (mut p,track,_,mut words)=fixture();words[0].start_ticks=509_999;words[0].end_ticks=1_009_999;
    p.sync_caption_words(&track,&words).unwrap();p.caption_highlight.enabled=true;
    assert_eq!(p.active_caption_word(&p.transcripts[0].segments[0],500_000),Some((0,6)));
    assert_eq!(p.active_caption_word(&p.transcripts[0].segments[0],1_000_000),None);
}
#[test] fn corrected_text_or_missing_audio_is_outdated_not_estimated() {
    let (mut p,track,_,words)=fixture();p.sync_caption_words(&track,&words).unwrap();
    let mut segment=p.transcripts[0].segments[0].clone();segment.words[0].text="Changed".into();
    assert_eq!(p.caption_sync_state(&segment),CaptionSyncState::Outdated);
    assert!(p.caption_word_intervals(&segment).is_empty());
    p.tracks.clear();assert_eq!(p.caption_sync_state(&p.transcripts[0].segments[0]),CaptionSyncState::Outdated);
}
#[test] fn unicode_boundaries_and_color_are_validated() {
    let (mut p,track,id,words)=fixture();p.sync_caption_words(&track,&words).unwrap();
    p.caption_word_sync.get_mut(&id).unwrap().words[0].text_end=100;
    assert!(p.validate().is_err());
    let (mut p,_,_,_)=fixture();let before=p.clone();assert!(p.apply_edit(EditOperation::SetCaptionHighlight{enabled:true,color_rgb:0x1000000}).is_err());assert_eq!(p,before);
}
#[test] fn old_projects_default_to_plain_captions_and_failed_batch_keeps_existing_sync() {
    let (mut p,track,_,words)=fixture();
    let mut old=serde_json::to_value(&p).unwrap();old["schema_version"]=29.into();
    old.as_object_mut().unwrap().remove("caption_highlight");old.as_object_mut().unwrap().remove("caption_word_sync");
    let loaded=decode_manifest(&serde_json::to_vec(&old).unwrap(),"words").unwrap();
    assert!(!loaded.caption_highlight.enabled);assert!(loaded.caption_word_sync.is_empty());
    p.sync_caption_words(&track,&words).unwrap();
    p.apply_edit(EditOperation::AddCaption{start_ticks:4_000_000,end_ticks:6_000_000,text:"Again".into()}).unwrap();
    let before=p.clone();assert!(p.sync_caption_words(&track,&words).is_err());assert_eq!(p,before);
}
#[test] fn muted_audio_does_not_highlight_unheard_words() {
    let (mut p,track,_,words)=fixture();p.sync_caption_words(&track,&words).unwrap();p.caption_highlight.enabled=true;
    p.tracks[0].muted=true;assert!(p.caption_word_intervals(&p.transcripts[0].segments[0]).is_empty());
    p.tracks[0].muted=false;p.tracks[0].clips[0].audio.muted=true;
    assert!(p.caption_word_intervals(&p.transcripts[0].segments[0]).is_empty());
}

#[test] fn punctuation_boundaries_keep_caption_text_and_match_separately_spoken_words() {
    let (mut p,track,id,_)=fixture();
    let text="It—even now—doesn't stop.";
    p.apply_edit(EditOperation::SetTranscriptSegmentText{transcript_id:p.transcripts[0].id.clone(),segment_id:id.clone(),text:text.into()}).unwrap();
    let words=["It","even","now","doesn't","stop"].into_iter().enumerate().map(|(i,text)|TranscriptWord {
        id:format!("heard-{i}"),text:text.into(),start_ticks:100_000+i as u64*500_000,end_ticks:400_000+i as u64*500_000,
    }).collect::<Vec<_>>();
    assert_eq!(p.sync_caption_words(&track,&words).unwrap(),5);
    assert_eq!(p.transcripts[0].segments[0].text(),text);
    assert_eq!(p.caption_word_sync[&id].text,text);p.validate().unwrap();
    assert_eq!(&text[p.caption_word_sync[&id].words[0].text_start..p.caption_word_sync[&id].words[0].text_end],"It—");
}

#[test] fn neighboring_caption_boundary_jitter_does_not_assign_the_word_to_the_wrong_sentence() {
    let (mut p,track,id,_)=fixture();
    p.apply_edit(EditOperation::SetTranscriptSegmentText{transcript_id:p.transcripts[0].id.clone(),segment_id:id.clone(),text:"Hello".into()}).unwrap();
    p.apply_edit(EditOperation::SetCaptionTiming{segment_id:id,start_ticks:0,end_ticks:1_000_000}).unwrap();
    p.apply_edit(EditOperation::AddCaption{start_ticks:1_000_000,end_ticks:3_000_000,text:"world".into()}).unwrap();
    let words=vec![TranscriptWord{id:"a".into(),text:"hello".into(),start_ticks:980_000,end_ticks:1_080_000},
        TranscriptWord{id:"b".into(),text:"world".into(),start_ticks:1_200_000,end_ticks:1_500_000}];
    assert_eq!(p.sync_caption_words(&track,&words).unwrap(),2);p.validate().unwrap();
    let before=p.clone();let mut wrong=words;wrong[1].text="elsewhere".into();
    let error=p.sync_caption_words(&track,&wrong).unwrap_err();assert!(error.contains("Caption 2"));assert!(error.contains("elsewhere"));assert_eq!(p,before);
}

#[test] fn filler_vocalizations_and_minor_asr_substitutions_do_not_break_caption_sync() {
    let mut p=ProjectManifest::new("story",30.0,30);
    p.assets.push(ProjectAsset{id:"speech".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:true,relative_path:"speech.wav".into(),duration_ticks:30_000_000,waveform:None});
    p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"speech".into(),timeline_start_ticks:0,as_element:false}).unwrap();
    p.apply_edit(EditOperation::AddCaption{start_ticks:0,end_ticks:5_280_000,text:"The Treasure of Honesty".into()}).unwrap();
    p.apply_edit(EditOperation::AddCaption{start_ticks:5_280_000,end_ticks:8_160_000,text:"Chapter 1: Nico's Secret".into()}).unwrap();
    p.apply_edit(EditOperation::AddCaption{start_ticks:8_160_000,end_ticks:20_000_000,text:"Nico was a kind boy who loved playing with his friends.".into()}).unwrap();
    let track=p.tracks[0].id.clone();
    let raw=[
        ("The",370_000,600_000),("treasure",600_000,1_200_000),("of",1_200_000,1_500_000),("honesty.",1_500_000,3_250_000),
        ("Ah!",4_818_000,5_138_000),
        ("Chapter",5_458_000,6_018_000),("1.",6_178_000,6_338_000),("Nico's",6_578_000,7_218_000),("Secret.",7_458_000,7_912_000),
        ("Thuzi",8_300_000,8_800_000),("Insinghereza.",8_800_000,9_500_000),("Is",9_600_000,9_800_000),
        ("a",10_000_000,10_200_000),("kind",10_200_000,10_600_000),("boy",10_600_000,11_000_000),
        ("who",11_000_000,11_400_000),("loved",11_400_000,12_000_000),("playing",12_000_000,12_600_000),
        ("with",12_600_000,13_000_000),("his",13_000_000,13_400_000),("friends.",13_400_000,14_200_000),
    ];
    let words=raw.into_iter().enumerate().map(|(i,(text,start_ticks,end_ticks))|TranscriptWord {
        id:format!("w-{i}"),text:text.into(),start_ticks,end_ticks,
    }).collect::<Vec<_>>();
    assert_eq!(p.sync_caption_words(&track,&words).unwrap(),19);
    p.validate().unwrap();
    assert!(p.transcripts[0].segments.iter().all(|s|p.caption_sync_state(s)==CaptionSyncState::Aligned));
}

#[test]
#[ignore="Read-only local ASR/cue fixture; never writes the original project or audio"]
fn generated_story_words_sync_against_measured_local_recognition() {
    #[derive(Deserialize)]struct Fixture {duration_ticks:u64,cues:Vec<StoryCue>,words:Vec<TranscriptWord>}
    let path=std::env::var_os("KELIOS_SYNC_FIXTURE").expect("Set a local recognition fixture");
    let fixture:Fixture=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut p=ProjectManifest::new("local-sync",fixture.duration_ticks as f64/1_000_000.0,30);
    p.assets.push(ProjectAsset{id:"voice".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:true,
        relative_path:"voice.wav".into(),duration_ticks:fixture.duration_ticks,waveform:None});
    p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"voice".into(),timeline_start_ticks:0,as_element:false}).unwrap();
    let clip=p.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.asset_id=="voice").unwrap().id.clone();
    p.narration_guides.insert("voice".into(),fixture.cues);p.install_story_captions(&clip).unwrap();
    let track=p.transcripts[0].source_track_id.clone().unwrap();
    let count=p.sync_caption_words(&track,&fixture.words).unwrap();p.validate().unwrap();
    assert!(p.transcripts[0].segments.iter().all(|segment|p.caption_sync_state(segment)==CaptionSyncState::Aligned));
    println!("Synced {count} measured words across {} story captions",p.transcripts[0].segments.len());
}
