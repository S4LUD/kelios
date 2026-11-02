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

fn normalize(text:&str)->String {
    text.chars().filter(|ch|ch.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Match the caption sequence within each segment's time window while
/// tolerating boundary jitter, filler vocalizations, and minor ASR
/// substitutions within multi-word sentences.
pub(super) fn matched_words(segments:&[TranscriptSegment],recognized:&[TranscriptWord],ticks:u32)
    ->Result<Vec<Vec<(CaptionToken,u64,u64)>>,String> {
    if recognized.len()>100_000 || recognized.windows(2).any(|pair|pair[0].end_ticks>pair[1].start_ticks)
        || recognized.iter().any(|word|word.start_ticks>=word.end_ticks) {return Err("Invalid recognized word timing. Existing timing was kept.".into());}
    let padding=u64::from(ticks.max(1))/4;
    let mut seg_tokens=Vec::with_capacity(segments.len());
    for (number,segment) in segments.iter().enumerate() {
        let text=segment.text();
        if text.chars().any(|ch|ch.is_alphabetic()&&!ch.is_ascii()){return Err("Word sync currently supports English audio and captions only.".into());}
        let toks=tokens(&text);
        if toks.is_empty(){return Err(format!("Caption {} has no words to sync.",number+1));}
        seg_tokens.push((text,toks));
    }
    let mut seg_words:Vec<Vec<&TranscriptWord>>=vec![Vec::new();segments.len()];
    let mut segment_index=0;
    for word in recognized {
        let midpoint=word.start_ticks+(word.end_ticks-word.start_ticks)/2;
        while segments.get(segment_index).is_some_and(|segment|midpoint>=segment.end_ticks){segment_index+=1;}
        if segments.get(segment_index).is_some_and(|segment|midpoint>=segment.start_ticks){seg_words[segment_index].push(word);}
    }
    // Resolve boundary jitter where a word at a segment edge slightly crosses into the neighbor.
    for idx in 0..segments.len().saturating_sub(1) {
        if let Some(&first_next)=seg_words[idx+1].first() {
            let midpoint=first_next.start_ticks+(first_next.end_ticks-first_next.start_ticks)/2;
            if midpoint<segments[idx].end_ticks.saturating_add(padding) {
                let norm=normalize(&first_next.text);
                let matches_prev_last=seg_tokens[idx].1.last().is_some_and(|t|t.normalized==norm);
                let prev_already_matched=seg_words[idx].last().is_some_and(|w|normalize(&w.text)==norm);
                if matches_prev_last && !prev_already_matched {
                    let word=seg_words[idx+1].remove(0);
                    seg_words[idx].push(word);
                    continue;
                }
            }
        }
        if let Some(&last_prev)=seg_words[idx].last() {
            let midpoint=last_prev.start_ticks+(last_prev.end_ticks-last_prev.start_ticks)/2;
            if midpoint.saturating_add(padding)>=segments[idx+1].start_ticks {
                let norm=normalize(&last_prev.text);
                let matches_next_first=seg_tokens[idx+1].1.first().is_some_and(|t|t.normalized==norm);
                let next_already_matched=seg_words[idx+1].first().is_some_and(|w|normalize(&w.text)==norm);
                if matches_next_first && !next_already_matched {
                    let word=seg_words[idx].pop().unwrap();
                    seg_words[idx+1].insert(0,word);
                }
            }
        }
    }
    let mut matched=Vec::with_capacity(segments.len());
    for (number,(segment,((text,toks),words))) in segments.iter().zip(seg_tokens.into_iter().zip(seg_words)).enumerate() {
        if words.is_empty() {
            return Err(format!("Caption {}: matching speech is missing. Existing timing was kept.",number+1));
        }
        for word in &words {
            let midpoint=word.start_ticks+(word.end_ticks-word.start_ticks)/2;
            if midpoint.saturating_add(padding)<segment.start_ticks || midpoint>=segment.end_ticks.saturating_add(padding) {
                return Err(format!("Caption {}: speech falls outside its caption time. Existing timing was kept.",number+1));
            }
        }
        let norm_words:Vec<String>=words.iter().map(|w|normalize(&w.text)).collect();
        let m=toks.len();let n=words.len();
        let mut dp=vec![vec![0usize;n+1];m+1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i][j]=if toks[i].normalized==norm_words[j] {
                    1+dp[i+1][j+1]
                } else {
                    dp[i+1][j].max(dp[i][j+1])
                };
            }
        }
        let matched_count=dp[0][0];
        let required=if m<=2 {m} else {(m*2).div_ceil(3)};
        if matched_count<required {
            let mismatch_idx=(0..m).find(|&i|norm_words.get(i)!=Some(&toks[i].normalized)).unwrap_or(0);
            let Some(heard)=words.get(mismatch_idx) else {
                return Err(format!("Caption {}: matching speech is missing. Existing timing was kept.",number+1));
            };
            return Err(format!("Caption {}: expected \"{}\", heard \"{}\". Existing timing was kept.",number+1,
                text[toks[mismatch_idx].start..toks[mismatch_idx].end].chars().take(40).collect::<String>(),
                heard.text.chars().take(40).collect::<String>()));
        }
        let mut anchors=Vec::with_capacity(matched_count);
        let (mut i,mut j)=(0,0);
        while i<m && j<n {
            if toks[i].normalized==norm_words[j] && dp[i][j]==1+dp[i+1][j+1] {
                anchors.push((i,j));i+=1;j+=1;
            } else if dp[i+1][j]>=dp[i][j+1] {
                i+=1;
            } else {
                j+=1;
            }
        }
        let mut timings=vec![(0u64,0u64);m];
        for &(ti,wi) in &anchors {
            timings[ti]=(words[wi].start_ticks,words[wi].end_ticks);
        }
        for k in 0..anchors.len()+1 {
            let t_start=if k==0 {0} else {anchors[k-1].0+1};
            let t_end=if k==anchors.len() {m} else {anchors[k].0};
            if t_start>=t_end {continue;}
            let w_start=if k==0 {0} else {anchors[k-1].1+1};
            let w_end=if k==anchors.len() {n} else {anchors[k].1};
            let count=t_end-t_start;
            if w_end>w_start && w_end-w_start==count {
                for idx in 0..count {
                    timings[t_start+idx]=(words[w_start+idx].start_ticks,words[w_start+idx].end_ticks);
                }
                continue;
            }
            let (mut span_start,mut span_end)=if w_end>w_start {
                (words[w_start].start_ticks,words[w_end-1].end_ticks)
            } else {
                let left=if t_start>0 {timings[t_start-1].1} else {segment.start_ticks.min(words[0].start_ticks)};
                let right=if t_end<m {timings[t_end].0} else {segment.end_ticks.max(words[n-1].end_ticks)};
                (left,right)
            };
            if span_end.saturating_sub(span_start)<count as u64 {
                if t_start>0 {
                    let (prev_s,prev_e)=timings[t_start-1];
                    let mid=prev_s+(prev_e-prev_s)/2;
                    timings[t_start-1].1=mid;
                    span_start=mid;
                    span_end=span_end.max(prev_e);
                } else if t_end<m {
                    let (next_s,next_e)=timings[t_end];
                    let mid=next_s+(next_e-next_s)/2;
                    timings[t_end].0=mid;
                    span_start=span_start.min(next_s);
                    span_end=mid;
                }
            }
            let duration=span_end.saturating_sub(span_start).max(count as u64);
            for idx in 0..count {
                let s=span_start+duration*idx as u64/count as u64;
                let e=span_start+duration*(idx+1) as u64/count as u64;
                timings[t_start+idx]=(s,e.max(s+1));
            }
        }
        matched.push(toks.into_iter().zip(timings).map(|(tok,(s,e))|(tok,s,e)).collect());
    }
    Ok(matched)
}
