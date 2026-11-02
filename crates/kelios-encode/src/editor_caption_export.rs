use anyhow::{Context, Result};
use kelios_project::{CaptionStyle, ProjectManifest};
use std::{fmt::Write as _, path::Path};

/// ASS keeps a long transcript out of the filter graph and gives preview and
/// export one predictable caption style on the final output canvas.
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
    let layout = kelios_project::caption_layout(f64::from(width), f64::from(height));
    let font_size = layout.font_size.max(1.0);
    let margin_v = layout.bottom_margin.round() as u32;
    let margin_h = layout.horizontal_margin.round() as u32;
    let (border_style, outline, shadow, back_color) = match project.caption_style {
        // libass BorderStyle 4 draws one event-wide rectangle using BackColour.
        // BorderStyle 3 uses OutlineColour and a zero outline makes the box
        // disappear. Shadow here controls padding, not a drop shadow.
        CaptionStyle::Box => (4, 0.0, font_size * 0.34, "&H47000000"),
        // Match the preview's .11em centered stroke: ASS outline expands
        // outwards, so use half that width. Fixed pixels overwhelm small text
        // and become too thin on large output canvases.
        CaptionStyle::Outline => (1, font_size * 0.055, 0.0, "&HFF000000"),
        CaptionStyle::Minimal => (1, 0.0, 2.0, "&HFF000000"),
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
        if !project.caption_highlight.enabled {
            writeln!(script, "Dialogue: 0,{start},{end},Default,,0,0,0,,{text}")?;
            continue;
        }
        let original=segment.text();let mut position=segment.start_ticks;
        for (a,b,begin,finish) in project.caption_word_intervals(segment) {
            if begin>position {write_caption_event(&mut script,project,position,begin,&text)?;}
            let rgb=project.caption_highlight.color_rgb;
            let bgr=((rgb&0xff)<<16)|(rgb&0xff00)|((rgb>>16)&0xff);
            let highlighted=format!("{}{{\\c&H{bgr:06X}&}}{}{{\\c&HFFFFFF&}}{}",ass_text(&original[..a]),ass_text(&original[a..b]),ass_text(&original[b..]));
            write_caption_event(&mut script,project,begin,finish,&highlighted)?;
            position=finish;
        }
        if position<segment.end_ticks {write_caption_event(&mut script,project,position,segment.end_ticks,&text)?;}
    }
    std::fs::write(directory.join("captions.ass"), script)
        .context("could not write caption script for export")?;
    Ok(true)
}

fn write_caption_event(script:&mut String,project:&ProjectManifest,start:u64,end:u64,text:&str)->Result<()> {
    let start=ass_time(start,project.timebase.ticks_per_second);let end=ass_time(end,project.timebase.ticks_per_second);
    if start!=end {writeln!(script,"Dialogue: 0,{start},{end},Default,,0,0,0,,{text}")?;}
    Ok(())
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
    fn word_highlights_render_only_measured_words_without_layout_jumps() {
        let dir=tempfile::tempdir().unwrap();
        let mut project=ProjectManifest::new("highlight",3.0,4);
        project.assets.push(kelios_project::ProjectAsset{id:"audio".into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated:false,relative_path:"audio.wav".into(),duration_ticks:3_000_000,waveform:None});
        project.apply_edit(kelios_project::EditOperation::AddAssetToTimeline{asset_id:"audio".into(),timeline_start_ticks:0,as_element:false}).unwrap();
        project.apply_edit(kelios_project::EditOperation::AddCaption{start_ticks:0,end_ticks:3_000_000,text:"Hello world".into()}).unwrap();
        let track=project.tracks[0].id.clone();
        let words=vec![kelios_project::TranscriptWord{id:"a".into(),text:"hello".into(),start_ticks:500_000,end_ticks:1_000_000},kelios_project::TranscriptWord{id:"b".into(),text:"world".into(),start_ticks:2_000_000,end_ticks:2_500_000}];
        project.sync_caption_words(&track,&words).unwrap();project.caption_highlight.enabled=true;
        for style in [CaptionStyle::Box,CaptionStyle::Outline,CaptionStyle::Minimal] {
            project.caption_style=style;
            prepare_caption_script(&project,(640,360),dir.path()).unwrap();
            assert!(crate::ffmpeg_command().current_dir(dir.path()).args(["-v","error","-y","-f","lavfi","-i","color=c=black:s=640x360:r=4:d=3","-vf","format=rgba,subtitles=captions.ass","-frames:v","12","-threads","1","frame-%02d.png"]).status().unwrap().success());
            let mut centers=Vec::new();let mut red_reference:Option<Vec<u8>>=None;
            for frame in 1..=12 {
                let pixels=tiny_skia::Pixmap::load_png(dir.path().join(format!("frame-{frame:02}.png"))).unwrap();
                if [1,3,9].contains(&frame) {if let Some(root)=std::env::var_os("KELIOS_CAPTION_QA_DIR") {
                    std::fs::create_dir_all(&root).unwrap();pixels.save_png(std::path::PathBuf::from(root).join(format!("{style:?}-{frame}.png"))).unwrap();
                }}
                let yellow=pixels.pixels().iter().enumerate().filter(|(_,pixel)|pixel.red()>180&&pixel.green()>150&&pixel.blue()<130).map(|(index,_)|index%640).collect::<Vec<_>>();
                let time=(frame-1)*250_000;
                let expected=project.active_caption_word(&project.transcripts[0].segments[0],time as u64);
                assert_eq!(!yellow.is_empty(),expected.is_some(),"{style:?}, time {time}");
                if !yellow.is_empty(){centers.push(yellow.iter().sum::<usize>()/yellow.len());}
                let red=pixels.pixels().iter().map(|pixel|pixel.red()).collect::<Vec<_>>();
                if let Some(reference)=&red_reference {
                    let difference=red.iter().zip(reference).map(|(a,b)|a.abs_diff(*b)).max().unwrap_or(0);
                    // RGB/YUV conversion introduces a few levels of rounding
                    // when white changes to yellow; moved glyphs differ by far more.
                    assert!(difference<=8,"{style:?}, frame {frame}: glyph/layout difference {difference}");
                }else{red_reference=Some(red);}
            }
            assert!(centers[0]<centers[2],"Highlight must advance to the second word");
        }
    }

    #[test]
    fn caption_text_cannot_inject_ass_styles_or_new_events() {
        assert_eq!(
            ass_text("Hello {\\b1}, world\nnext"),
            "Hello \\{\\\\b1\\}, world\\Nnext"
        );
        assert_eq!(ass_time(3_456_789, 1_000_000), "0:00:03.45");
    }
}
