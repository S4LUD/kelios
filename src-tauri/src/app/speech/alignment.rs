use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct Recognition {
    text: String,
    tokens: Vec<String>,
    timestamps: Vec<f64>,
    #[serde(default)]
    durations: Vec<f64>,
}

/// The pinned VAD executable writes only its numeric segment ranges to stderr,
/// alongside diagnostic text. Validate every range against the actual PCM.
pub(super) fn speech_ranges(bytes: &[u8], samples: usize) -> Result<Vec<(usize, usize)>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid speech detection result.")?;
    let mut ranges = Vec::new();
    for line in text.lines() {
        let Some((a, b)) = line.trim().split_once(" -- ") else {
            continue;
        };
        let (Ok(start), Ok(end)) = (a.parse::<f64>(), b.parse::<f64>()) else {
            continue;
        };
        if !start.is_finite()
            || !end.is_finite()
            || start < 0.0
            || start >= end
            || end * 16000.0 > samples as f64 + 512.0
        {
            return Err("Invalid detected speech range.".into());
        }
        let start = (start * 16000.0).round() as usize;
        let end = ((end * 16000.0).round() as usize).min(samples);
        if end <= start
            || ranges.last().is_some_and(|&(_, previous)| start < previous)
            || ranges.len() >= 1000
        {
            return Err("Invalid or excessive speech regions.".into());
        }
        ranges.push((start, end));
    }
    Ok(ranges)
}

pub(super) fn aligned_words(
    bytes: &[u8],
    offset: u64,
    end: u64,
    ticks: u32,
) -> Result<Vec<Word>, String> {
    if ticks == 0 || end <= offset {
        return Err("Invalid transcription timebase.".into());
    }
    let result: Recognition =
        serde_json::from_slice(bytes).map_err(|_| "Invalid local transcription result.")?;
    if result.tokens.len() != result.timestamps.len()
        || result.tokens.len() != result.durations.len()
        || result.tokens.len() > 10000
    {
        return Err("The speech engine returned invalid token alignment.".into());
    }
    if result.tokens.is_empty() {
        return if result.text.trim().is_empty() {
            Ok(Vec::new())
        } else {
            Err("The speech engine did not return timestamps.".into())
        };
    }
    let duration = (end - offset) as f64 / f64::from(ticks);
    let mut groups: Vec<(String, f64, f64)> = Vec::new();
    let mut previous = 0.0;
    let mut boundary = false;
    for ((token, time), span) in result
        .tokens
        .iter()
        .zip(&result.timestamps)
        .zip(&result.durations)
    {
        if !time.is_finite()
            || !span.is_finite()
            || *time < previous
            || *time < 0.0
            || *span < 0.0
            || *span > duration
            || *time > duration + 0.5
            || token.is_empty()
            || token.chars().any(char::is_control)
            || token.starts_with('<')
        {
            return Err("Invalid speech token or timestamp. Existing captions were kept.".into());
        }
        previous = *time;
        let normalized = token.replace('▁', " ");
        let starts_word = normalized.starts_with(' ') || boundary;
        let text = normalized.trim();
        if text.is_empty() {
            boundary = true;
            continue;
        }
        let punctuation = !text.chars().any(char::is_alphanumeric);
        if punctuation {
            if let Some(last) = groups.last_mut() {
                last.0.push_str(text);
            }
            continue;
        }
        boundary = false;
        if *time >= duration {
            return Err("Speech word lies outside its audio region.".into());
        }
        let finish = (*time + *span).min(duration);
        if starts_word || groups.is_empty() {
            groups.push((text.into(), *time, finish));
        } else if let Some(last) = groups.last_mut() {
            last.0.push_str(text);
            last.2 = last.2.max(finish);
        }
    }
    let mut words = Vec::new();
    let mut unresolved = 0usize;
    for (i, (text, start, finish)) in groups.iter().enumerate() {
        let next = groups.get(i + 1).map_or(duration, |g| g.1);
        let a = offset + (*start * f64::from(ticks)).round() as u64;
        let b = (offset + (finish.min(next) * f64::from(ticks)).round() as u64).min(end);
        if b <= a {
            // The engine reported this word with no measurable length (for
            // example two words on one frame). Never invent a boundary for it,
            // but do not discard every other correctly measured word either.
            unresolved += 1;
            continue;
        }
        words.push(Word {
            text: text.clone(),
            start: a,
            end: b,
        });
    }
    if words.is_empty() && unresolved > 0 {
        return Err(
            "The speech engine could not resolve a word boundary. Existing captions were kept."
                .into(),
        );
    }
    Ok(words)
}
