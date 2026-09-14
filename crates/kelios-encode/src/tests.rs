use super::ffmpeg::{parse_ffmpeg_dimensions, parse_ffmpeg_duration, parse_ffmpeg_fps};

#[test]
fn parses_ffmpeg_recording_metadata() {
    let description = "Duration: 01:02:03.50, start: 0.000000, bitrate: 1000 kb/s\n  Stream #0:0: Video: h264, yuv420p, 1920x1080, 59.94 fps, 60 tbr\n  Stream #0:1: Audio: aac, 48000 Hz";
    assert_eq!(parse_ffmpeg_duration(description), Some(3_723.5));
    assert_eq!(parse_ffmpeg_fps(description), Some(60));
    assert_eq!(parse_ffmpeg_dimensions(description), Some((1920, 1080)));
}
