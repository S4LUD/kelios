use super::*;

pub(super) struct CaptionToken {pub start:usize,pub end:usize,pub normalized:String}

/// Retain exact UTF-8 display spans while treating dashes/punctuation as word
/// boundaries. Apostrophes inside a word do not split contractions.
fn tokens(text:&str)->Vec<CaptionToken> {
    let chars=text.char_indices().collect::<Vec<_>>();
    let mut result:Vec<CaptionToken>=Vec::new();let mut inside=false;
    for (index,&(at,ch)) in chars.iter().enumerate() {
        if ch.is_alphanumeric() {
            if !inside {result.push(CaptionToken{start:if result.is_empty(){0}else{at},end:0,normalized:String::new()});}
            result.last_mut().unwrap().normalized.extend(ch.to_lowercase());inside=true;
        }else if !matches!(ch,'\''|'’') || !inside || chars.get(index+1).is_none_or(|(_,next)|!next.is_alphanumeric()) {
            inside=false;
        }
    }
    for index in 0..result.len() {
        let end=result.get(index+1).map_or(text.len(),|token|token.start);
        result[index].end=text[..end].trim_end().len();
    }
    result
}

/// Match the complete caption sequence, rather than assigning a boundary word
/// to a sentence using an uncertain midpoint. Every matched time remains ASR
/// measured; missing or additional speech still rejects the entire operation.
pub(super) fn matched_words<'a>(segments:&[TranscriptSegment],recognized:&'a[TranscriptWord],ticks:u32)
    ->Result<Vec<Vec<(CaptionToken,&'a TranscriptWord)>>,String> {
    if recognized.len()>100_000 || recognized.windows(2).any(|pair|pair[0].end_ticks>pair[1].start_ticks)
        || recognized.iter().any(|word|word.start_ticks>=word.end_ticks) {return Err("Invalid recognized word timing. Existing timing was kept.".into());}
    let padding=u64::from(ticks.max(1))/4;
    let mut segment_index=0;let mut selected=Vec::new();
    for word in recognized {
        let midpoint=word.start_ticks+(word.end_ticks-word.start_ticks)/2;
        while segments.get(segment_index).is_some_and(|segment|midpoint>=segment.end_ticks){segment_index+=1;}
        if segments.get(segment_index).is_some_and(|segment|midpoint>=segment.start_ticks){selected.push(word);}
    }
    let mut matched=Vec::new();let mut position=0;
    for (number,segment) in segments.iter().enumerate() {
        let text=segment.text();
        if text.chars().any(|ch|ch.is_alphabetic()&&!ch.is_ascii()){return Err("Word sync currently supports English audio and captions only.".into());}
        let mut group=Vec::new();
        for token in tokens(&text) {
            let word=selected.get(position).ok_or_else(||format!("Caption {}: matching speech is missing. Existing timing was kept.",number+1))?;
            let normalized=word.text.chars().filter(|ch|ch.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
            if token.normalized!=normalized {
                return Err(format!("Caption {}: expected \"{}\", heard \"{}\". Existing timing was kept.",number+1,
                    text[token.start..token.end].chars().take(40).collect::<String>(),word.text.chars().take(40).collect::<String>()));
            }
            // Sequence matching must not place a caption on unrelated speech
            // elsewhere in a long track, even when that text is repeated.
            let midpoint=word.start_ticks+(word.end_ticks-word.start_ticks)/2;
            if midpoint.saturating_add(padding)<segment.start_ticks || midpoint>=segment.end_ticks.saturating_add(padding) {
                return Err(format!("Caption {}: speech falls outside its caption time. Existing timing was kept.",number+1));
            }
            group.push((token,*word));position+=1;
        }
        if group.is_empty(){return Err(format!("Caption {} has no words to sync.",number+1));}
        matched.push(group);
    }
    if position!=selected.len(){return Err("The audio contains extra words within the caption time. Existing timing was kept.".into());}
    Ok(matched)
}
