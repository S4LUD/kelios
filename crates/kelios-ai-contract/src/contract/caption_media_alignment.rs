use super::*;

fn token(text:&str)->String {
    text.chars().filter(|c|c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A phrase mapping contains no model-authored timing. Resolve every cut from
/// the same measured source intervals used by karaoke preview/export.
pub fn align_media_to_caption(project:&ProjectManifest,args:&CaptionMediaAlignment)->Result<ProjectManifest,String> {
    if args.items.is_empty()||args.items.len()>12{return Err("Choose 1–12 image clips to align.".into());}
    let track=project.tracks.iter().find(|t|t.id==args.track.0&&matches!(t.kind,TrackKind::Screen|TrackKind::Media)).ok_or("Choose the image media track.")?;
    let segment=project.transcripts.iter().find(|t|t.id==args.transcript.0).and_then(|t|t.segments.iter().find(|s|s.id==args.segment.0)).ok_or("Read the current caption segment before aligning media.")?;
    if project.caption_sync_state(segment)!=CaptionSyncState::Aligned{return Err("Word sync is required. Do not guess phrase boundaries.".into());}
    let text=segment.text();
    let measured=project.caption_speech_word_intervals(segment);
    let words=measured.iter().map(|&(a,b,_,_)|token(&text[a..b])).collect::<Vec<_>>();
    if words.is_empty(){return Err("Matching measured audio is muted or unavailable.".into());}
    let mut selected=std::collections::HashSet::new();
    let mut spans=Vec::new();
    let mut previous=None;
    for item in &args.items {
        if !selected.insert(item.clip.0.as_str()){return Err("Each image clip can be assigned only once.".into());}
        let clip=track.clips.iter().find(|c|c.id==item.clip.0).ok_or("A selected clip is not on the requested media track.")?;
        if !project.assets.iter().any(|a|a.id==clip.asset_id&&a.kind==AssetKind::Image&&!a.is_element){return Err("Phrase alignment currently supports existing image clips.".into());}
        if project.linked_clips.iter().any(|group|group.contains(&clip.id)){return Err("A selected image is linked. Unlink it before changing its phrase timing independently.".into());}
        let phrase=item.phrase.split_whitespace().map(token).filter(|v|!v.is_empty()).collect::<Vec<_>>();
        if phrase.is_empty()||phrase.len()>words.len(){return Err("The requested phrase was not found in this caption.".into());}
        let matches=words.windows(phrase.len()).enumerate().filter_map(|(i,w)|(w==phrase.as_slice()).then_some(i)).collect::<Vec<_>>();
        if matches.len()!=1{return Err("The phrase is missing or repeated in this caption. Use an unambiguous quoted phrase.".into());}
        let first=matches[0];let end=first+phrase.len();
        if let Some((previous_end,previous_start))=previous {
            if previous_end!=first||clip.timeline_start_ticks<=previous_start{return Err("Provide adjacent caption phrases and image clips in timeline order.".into());}
        }
        previous=Some((end,clip.timeline_start_ticks));
        let start=if first==0 {segment.start_ticks.min(measured[first].2)}else{measured[first].2};
        let finish=if end==words.len(){segment.end_ticks.max(measured[end-1].3)}else{measured[end-1].3};
        spans.push((clip.id.clone(),start,finish));
    }
    // Cut at the next phrase's measured onset; the preceding image covers the
    // comma/pause. No proportional allocation or blank internal frames.
    for i in 0..spans.len().saturating_sub(1){spans[i].2=spans[i+1].1;}
    for (_,start,end) in &spans {
        if start>=end{return Err("Measured phrase timing is empty or overlaps.".into());}
        if track.clips.iter().filter(|c|!selected.contains(c.id.as_str())).any(|c|
            c.timeline_start_ticks<*end&&c.timeline_start_ticks.saturating_add(c.duration_ticks)>*start) {
            return Err("The measured range overlaps an unrelated clip. No clips were removed; resolve the overlap before aligning.".into());
        }
    }
    let mut candidate=project.clone();
    let target=candidate.tracks.iter_mut().find(|t|t.id==args.track.0).unwrap();
    for (id,start,end) in spans {
        let clip=target.clips.iter_mut().find(|c|c.id==id).unwrap();
        clip.timeline_start_ticks=start;clip.duration_ticks=end-start;
    }
    candidate.validate().map_err(|_|"Measured alignment conflicts with the current clip or transition settings; nothing was changed.".to_owned())?;
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture()->(ProjectManifest,CaptionMediaAlignment) {
        let mut p=ProjectManifest::new("phrase-media",12.0,30);
        p.add_recording_track(TrackKind::Screen,"images.png");
        p.assets[0].kind=AssetKind::Image;
        let base=p.tracks[0].clips[0].clone();
        p.tracks[0].clips=[(0,500_000),(500_000,1_000_000),(1_000_000,4_000_000),(4_000_000,6_000_000),(6_000_000,9_200_000),(9_200_000,12_000_000)]
            .into_iter().enumerate().map(|(i,(start,end))|{let mut c=base.clone();c.id=format!("media-{}",i+1);c.timeline_start_ticks=start;c.duration_ticks=end-start;c}).collect();
        p.add_recording_track(TrackKind::Microphone,"voice.wav");
        p.apply_edit(EditOperation::AddCaption{start_ticks:1_000_000,end_ticks:8_000_000,text:"Nico plays outside, eats mangoes, helps mother.".into()}).unwrap();
        let voice=p.tracks.iter().find(|t|t.kind==TrackKind::Microphone).unwrap().id.clone();
        let measured=[("Nico",1_200_000,1_600_000),("plays",1_800_000,2_200_000),("outside",2_600_000,3_000_000),("eats",3_800_000,4_300_000),("mangoes",4_700_000,5_100_000),("helps",6_200_000,6_600_000),("mother",7_000_000,7_700_000)]
            .into_iter().enumerate().map(|(i,(text,start,end))|TranscriptWord{id:format!("spoken-{i}"),text:text.into(),start_ticks:start,end_ticks:end}).collect::<Vec<_>>();
        p.sync_caption_words(&voice,&measured).unwrap();
        let args=CaptionMediaAlignment {track:Entity(p.tracks[0].id.clone()),transcript:Entity(p.transcripts[0].id.clone()),segment:Entity(p.transcripts[0].segments[0].id.clone()),
            items:vec![MediaPhrase{clip:Entity("media-3".into()),phrase:"“Nico plays outside...”".into()},MediaPhrase{clip:Entity("media-4".into()),phrase:"...eats mangoes...".into()},MediaPhrase{clip:Entity("media-5".into()),phrase:"...helps mother.”".into()}]};
        p.validate().unwrap();
        (p,args)
    }
    #[test]
    fn phrase_alignment_measures_three_slots_without_deleting_or_rippling_anything_else() {
        let (p,args)=fixture();let candidate=align_media_to_caption(&p,&args).unwrap();
        let images=&candidate.tracks[0].clips;
        assert_eq!((images[2].timeline_start_ticks,images[2].duration_ticks),(1_000_000,2_800_000));
        assert_eq!((images[3].timeline_start_ticks,images[3].duration_ticks),(3_800_000,2_400_000));
        assert_eq!((images[4].timeline_start_ticks,images[4].duration_ticks),(6_200_000,1_800_000));
        assert_eq!(images.len(),p.tracks[0].clips.len());
        for i in [0,1,5]{assert_eq!(images[i],p.tracks[0].clips[i]);}
        assert_eq!(candidate.tracks[1],p.tracks[1]);
        assert_eq!(candidate.transcripts,p.transcripts);
        assert_eq!(candidate.assets,p.assets);
        assert_eq!(candidate.caption_word_sync,p.caption_word_sync);
        assert_eq!(p.tracks[0].clips[2].duration_ticks,3_000_000,"Input remains unchanged");
    }
    #[test]
    fn phrase_alignment_refuses_unsynced_missing_or_unrelated_overlapping_media() {
        let (p,args)=fixture();let original=p.clone();
        let mut unsynced=p.clone();unsynced.caption_word_sync.clear();
        assert!(align_media_to_caption(&unsynced,&args).unwrap_err().contains("Word sync"));
        let mut missing=args.clone();missing.items[1].phrase="pineapples".into();
        assert!(align_media_to_caption(&p,&missing).is_err());
        let mut overlap=args.clone();overlap.items.remove(1);overlap.items[0].phrase="Nico plays outside eats mangoes".into();
        assert!(align_media_to_caption(&p,&overlap).unwrap_err().contains("unrelated clip"));
        let mut linked=p.clone();linked.linked_clips=vec![vec!["media-3".into(),p.tracks[1].clips[0].id.clone()]];
        assert!(align_media_to_caption(&linked,&args).unwrap_err().contains("linked"));
        assert_eq!(p,original);
    }
}
