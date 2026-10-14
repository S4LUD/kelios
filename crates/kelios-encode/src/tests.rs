use super::ffmpeg::{parse_ffmpeg_dimensions, parse_ffmpeg_duration, parse_ffmpeg_fps};

#[test]
fn outlined_text_has_tight_bounds_and_rasterizes_above_1024_pixels() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="160"><text x="80" y="100" font-family="Arial" font-size="60" fill="white">Title</text></svg>"#;
    let (outlined, [x,y,w,h]) = super::outline_element_svg(svg).unwrap();
    assert!(!outlined.contains("<text"), "Portable vector must contain glyph paths, not a font dependency");
    assert!(x > 0 && y > 0 && w < 10_000 && h < 10_000);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("vector-at-output-size.png");
    super::render_svg_asset_at_width(outlined.as_bytes(), &path, 2400).unwrap();
    let pixels = resvg::tiny_skia::Pixmap::load_png(&path).unwrap();
    assert_eq!(pixels.width(), 2400);
    assert_eq!(pixels.height(), 960);
    assert!(pixels.pixels().iter().any(|pixel| pixel.alpha() > 0));
}

#[test]
fn parses_ffmpeg_recording_metadata() {
    let description = "Duration: 01:02:03.50, start: 0.000000, bitrate: 1000 kb/s\n  Stream #0:0: Video: h264, yuv420p, 1920x1080, 59.94 fps, 60 tbr\n  Stream #0:1: Audio: aac, 48000 Hz";
    assert_eq!(parse_ffmpeg_duration(description), Some(3_723.5));
    assert_eq!(parse_ffmpeg_fps(description), Some(60));
    assert_eq!(parse_ffmpeg_dimensions(description), Some((1920, 1080)));
}

#[test]
fn parses_refresh_rates_above_the_previous_recording_cap() {
    let description = "Stream #0:0: Video: h264, yuv420p, 1920x1080, 360 fps, 360 tbr";
    assert_eq!(parse_ffmpeg_fps(description), Some(360));
}

#[test]
fn rendered_text_element_contains_visible_pixels() {
    let path = std::env::temp_dir().join(format!(
        "kelios-text-render-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100"><text x="10" y="70" font-family="Arial, sans-serif" font-size="60" fill="white">Title</text></svg>"#;
    super::render_svg_asset(svg, &path).unwrap();
    let image = resvg::tiny_skia::Pixmap::load_png(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(image.pixels().iter().any(|pixel| pixel.alpha() > 0));
}
