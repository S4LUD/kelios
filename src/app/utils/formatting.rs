use super::*;

pub(super) fn fmt_duration(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub(super) fn fmt_media_duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

pub(super) fn fmt_file_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * MIB;
    if bytes as f64 >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB)
    } else {
        format!("{:.1} MB", bytes as f64 / MIB)
    }
}

pub(super) fn displayed_audio_level(amplitude: f32) -> f32 {
    if amplitude <= 0.000_001 {
        0.0
    } else {
        ((20.0 * amplitude.clamp(0.000_001, 1.0).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
    }
}

pub(super) const TIMELINE_ZOOM_LEVELS: [f64; 13] = [
    1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1_024.0, 2_048.0, 4_096.0,
];

pub(super) fn nice_timeline_interval(raw_seconds: f64) -> f64 {
    let raw_seconds = raw_seconds.max(0.001);
    let magnitude = 10.0f64.powf(raw_seconds.log10().floor());
    let normalized = raw_seconds / magnitude;
    let step = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    (step * magnitude).max(0.001)
}

pub(super) fn fmt_timeline_time(seconds: f64, show_milliseconds: bool) -> String {
    let total_milliseconds = (seconds.max(0.0) * 1_000.0).round() as u64;
    let total_seconds = total_milliseconds / 1_000;
    let hours = total_seconds / 3_600;
    let minutes = total_seconds / 60 % 60;
    let seconds = total_seconds % 60;
    if show_milliseconds {
        let milliseconds = total_milliseconds % 1_000;
        if hours > 0 {
            format!("{hours:02}:{minutes:02}:{seconds:02}.{milliseconds:03}")
        } else {
            format!("{minutes:02}:{seconds:02}.{milliseconds:03}")
        }
    } else if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub(super) fn snap_timeline_seconds(
    seconds: f64,
    duration_seconds: f64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> f64 {
    if frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return (seconds * 1_000.0).round() / 1_000.0;
    }
    let frames_per_second = frame_rate_numerator as f64 / frame_rate_denominator as f64;
    ((seconds * frames_per_second).round() / frames_per_second).clamp(0.0, duration_seconds)
}

pub(super) fn timeline_track_class(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Screen => "screen",
        TrackKind::Media => "media",
        TrackKind::Camera => "camera",
        TrackKind::Audio => "audio",
        TrackKind::Microphone => "microphone",
        TrackKind::SystemAudio => "system-audio",
        TrackKind::Captions => "captions",
        TrackKind::SoundEffects => "sound-effects",
        TrackKind::Stickers => "stickers",
        TrackKind::GeneratedVoice => "generated-voice",
        TrackKind::Annotations => "annotations",
    }
}

pub(super) fn waveform_svg_path(
    waveform: &AudioWaveform,
    clip: &TimelineClip,
    ticks_per_second: u32,
) -> String {
    waveform_svg_path_between(waveform, clip, ticks_per_second, 0.0, 1000.0)
}

pub(super) fn waveform_svg_path_between(
    waveform: &AudioWaveform,
    clip: &TimelineClip,
    ticks_per_second: u32,
    left: f32,
    right: f32,
) -> String {
    waveform_svg_path_bounded(waveform, clip, ticks_per_second, (left, right), 900)
}

pub(super) fn waveform_svg_path_bounded(
    waveform: &AudioWaveform,
    clip: &TimelineClip,
    ticks_per_second: u32,
    (left, right): (f32, f32),
    max_draw_points: usize,
) -> String {
    use std::fmt::Write as _;

    if waveform.peaks.is_empty() || waveform.points_per_second == 0 || ticks_per_second == 0 {
        return String::new();
    }
    let start = (clip.source_start_ticks as u128 * waveform.points_per_second as u128
        / ticks_per_second as u128) as usize;
    let requested_end = ((clip
        .source_start_ticks
        .saturating_add(clip.source_duration_ticks())) as u128
        * waveform.points_per_second as u128
        / ticks_per_second as u128) as usize;
    let start = start.min(waveform.peaks.len() - 1);
    let end = requested_end.max(start + 1).min(waveform.peaks.len());
    let visible = &waveform.peaks[start..end];
    let bucket_size = visible.len().div_ceil(max_draw_points.max(2)).max(1);
    let mut display = Vec::with_capacity(visible.len().div_ceil(bucket_size));
    for bucket in visible.chunks(bucket_size) {
        let minimum = bucket.iter().map(|peak| peak.0).min().unwrap_or(0);
        let maximum = bucket.iter().map(|peak| peak.1).max().unwrap_or(0);
        display.push((minimum, maximum));
    }
    if display.is_empty() {
        return String::new();
    }

    let x_scale = if display.len() > 1 {
        (right - left) / (display.len() - 1) as f32
    } else {
        0.0
    };
    let y = |sample: i16| 50.0 - sample as f32 / i16::MAX as f32 * 46.0;
    let mut path = String::with_capacity(display.len() * 26);
    for (index, (_, maximum)) in display.iter().enumerate() {
        let command = if index == 0 { 'M' } else { 'L' };
        let _ = write!(
            path,
            "{command}{:.2},{:.2}",
            left + index as f32 * x_scale,
            y(*maximum)
        );
    }
    for (index, (minimum, _)) in display.iter().enumerate().rev() {
        let _ = write!(
            path,
            "L{:.2},{:.2}",
            left + index as f32 * x_scale,
            y(*minimum)
        );
    }
    path.push('Z');
    path
}
