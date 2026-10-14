use anyhow::{Context, Result};
use kelios_project::{CaptionStyle, ProjectManifest};
use std::{fmt::Write as _, path::Path};

/// ASS keeps a long transcript out of the filter graph and gives preview and
/// export one predictable, source-resolution caption style.
pub(super) fn prepare_caption_script(
    project: &ProjectManifest,
    size: (u32, u32),
    directory: &Path,
) -> Result<bool> {
    if !project.captions_enabled {
        return Ok(false);
    }
    let Some(transcript) = project.transcripts.first() else {
        return Ok(false);
    };
    let (width, height) = size;
    let font_size = (height as f64 * 0.05).round().max(12.0) as u32;
    let margin_v = (height as f64 * 0.05).round() as u32;
    let margin_h = (width as f64 * 0.07).round() as u32;
    let (border_style, outline, shadow, back_color) = match project.caption_style {
        // libass BorderStyle 4 draws one event-wide rectangle using BackColour.
        // BorderStyle 3 uses OutlineColour and a zero outline makes the box
        // disappear. Shadow here controls padding, not a drop shadow.
        CaptionStyle::Box => (4, 0, (font_size as f64 * 0.34).round().max(1.0) as u32, "&H47000000"),
        CaptionStyle::Outline => (1, 3, 0, "&HFF000000"),
        CaptionStyle::Minimal => (1, 0, 2, "&HFF000000"),
    };
    let mut script = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {width}\nPlayResY: {height}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,{font_size},&H00FFFFFF,&H00FFFFFF,&H00000000,{back_color},-1,0,0,0,100,100,0,0,{border_style},{outline},{shadow},2,{margin_h},{margin_h},{margin_v},1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );
    for segment in &transcript.segments {
        let start = ass_time(segment.start_ticks, project.timebase.ticks_per_second);
        let end = ass_time(segment.end_ticks, project.timebase.ticks_per_second);
        let text = ass_text(&segment.text());
        if text.is_empty() || start == end {
            continue;
        }
        writeln!(script, "Dialogue: 0,{start},{end},Default,,0,0,0,,{text}")?;
    }
    std::fs::write(directory.join("captions.ass"), script)
        .context("could not write caption script for export")?;
    Ok(true)
}

fn ass_time(ticks: u64, ticks_per_second: u32) -> String {
    let centiseconds = ticks.saturating_mul(100) / u64::from(ticks_per_second.max(1));
    let hours = centiseconds / 360_000;
    let minutes = centiseconds / 6_000 % 60;
    let seconds = centiseconds / 100 % 60;
    let fraction = centiseconds % 100;
    format!("{hours}:{minutes:02}:{seconds:02}.{fraction:02}")
}

fn ass_text(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n')
        .flat_map(|ch| match ch {
            '\\' => "\\\\".chars().collect::<Vec<_>>(),
            '{' => "\\{".chars().collect(),
            '}' => "\\}".chars().collect(),
            '\n' => "\\N".chars().collect(),
            _ => vec![ch],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_text_cannot_inject_ass_styles_or_new_events() {
        assert_eq!(
            ass_text("Hello {\\b1}, world\nnext"),
            "Hello \\{\\\\b1\\}, world\\Nnext"
        );
        assert_eq!(ass_time(3_456_789, 1_000_000), "0:00:03.45");
    }
}
