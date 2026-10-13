//! kelios-spike — headless M0 feasibility harness.
//!
//! Records the primary monitor through the full engine pipeline with a
//! scripted zoom-toggle schedule, then prints pipeline stats. This is the
//! M0 acceptance vehicle: no UI needed.
//!
//! Usage:
//!   kelios-spike [--seconds N] [--fps N] [--out DIR] [--format mp4|mkv] [--live]
//!
//! Default mode is `--demo`: preset toggles fire automatically at fixed
//! times (F6 @10s, F7 @20s, Shift+F8 @30s — each releasing after 5s).
//! `--live` registers the real global hotkeys instead.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use kelios_engine::{EngineConfig, ToggleSource, start};

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_target(false)
        .init();

    let mut seconds: u64 = 40;
    let mut fps_arg: u32 = 0; // 0 = auto: pace at the device's refresh rate
    let mut out_dir = PathBuf::from("recordings");
    let mut format = kelios_engine::OutputFormat::Mp4;
    let mut live = false;
    let mut mic_device: Option<String> = None;
    let mut system_device: Option<String> = None;
    let mut camera: Option<String> = None;
    let mut pip_corner = String::from("br");
    let mut pip_size = String::from("m");
    let mut cam_prefer_encoded = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seconds" => seconds = args.next().unwrap().parse().unwrap(),
            "--fps" => fps_arg = args.next().unwrap().parse().unwrap(),
            "--out" => out_dir = PathBuf::from(args.next().unwrap()),
            "--mic-device" => mic_device = args.next(),
            "--system-device" => system_device = args.next(),
            "--camera" => camera = args.next(),
            "--cam-prefer-encoded" => cam_prefer_encoded = true,
            "--pip-size" => pip_size = args.next().unwrap(),
            "--pip-corner" => pip_corner = args.next().unwrap(),
            "--format" => {
                format = match args.next().unwrap().as_str() {
                    "mp4" => kelios_engine::OutputFormat::Mp4,
                    "mkv" => kelios_engine::OutputFormat::Mkv,
                    other => anyhow::bail!("unknown format: {other}"),
                }
            }
            "--live" => live = true,
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let fps = if fps_arg == 0 {
        kelios_engine::recommended_fps()
    } else {
        fps_arg
    };

    // Demo schedule: F6 on @10s / off @15s, F7 on @20s / off @25s,
    // Shift+F8 on @30s / off @35s (preset indices into M0_PRESETS).
    let demo_schedule = vec![
        (10_000, 0),
        (15_000, 0),
        (20_000, 1),
        (25_000, 1),
        (30_000, 2),
        (35_000, 2),
    ];
    let toggles = if live {
        ToggleSource::Hotkeys
    } else {
        ToggleSource::Demo(demo_schedule.clone())
    };

    let timestamp = chrono_stamp();
    let config = EngineConfig {
        fps,
        capture_target: kelios_engine::CaptureTarget::PrimaryDisplay,
        out_dir: out_dir.clone(),
        recording_name: format!("kelios-{timestamp}"),
        format,
        separate_media: false,
        live_preview: false,
        cursor_size_percent: kelios_project::default_cursor_size_percent(),
        auto_zoom: kelios_project::AutoZoomSettings {
            enabled: false,
            ..Default::default()
        },
        transition_ms: 250.0,
        follow_smoothing: 0.25,
        dead_zone_px: 20.0,
        // Capture both sources; missing devices degrade to video-only.
        audio_mic: true,
        audio_system: true,
        audio_system_gain: 1.0,
        audio_mic_gain: 1.0,
        audio_mic_device: mic_device,
        audio_system_device: system_device,
        voice_processing: kelios_engine::VoiceProcessing::Standard,
        noise_suppression: kelios_engine::NoiseSuppression::DeepFilterNet3,
        camera: camera.map(|c| kelios_engine::CameraConfig {
            device_id: if c == "default" { None } else { Some(c) },
            pip_width: match pip_size.as_str() {
                "s" => 240,
                "l" => 480,
                _ => 320,
            },
            prefer_encoded: cam_prefer_encoded,
            position: match pip_corner.as_str() {
                "tl" => kelios_focus::PipCorner::TopLeft,
                "tr" => kelios_focus::PipCorner::TopRight,
                "bl" => kelios_focus::PipCorner::BottomLeft,
                "auto" => kelios_focus::PipCorner::Auto,
                _ => kelios_focus::PipCorner::BottomRight,
            },
            mirror: false,
        }),
        external_camera: None,
        toggles,
    };

    println!(
        "Kelios M0 spike: {seconds}s @ {fps}fps → {}",
        out_dir.display()
    );
    println!(
        "hotkeys: {}",
        if live {
            "F6/F7/Shift+F8 global hotkeys"
        } else {
            "scripted demo toggles"
        }
    );

    let handle = start(config)?;
    let (w, h) = (0u64, 0u64); // source dims are logged by capture; stats printed below

    // Live status line every 2 seconds.
    let stop_printer = Arc::new(AtomicU64::new(0));
    let printer_epoch = handle.epoch;
    let printer_stop = stop_printer.clone();
    let printer_stats = handle.stats.clone();
    let printer_zoom = handle.zoom.clone();
    let printer = std::thread::spawn(move || {
        while printer_stop.load(Ordering::Relaxed) == 0 {
            std::thread::sleep(Duration::from_secs(2));
            if printer_stop.load(Ordering::Relaxed) != 0 {
                break;
            }
            let elapsed = printer_epoch.elapsed().as_secs();
            println!(
                "[{elapsed:3}s] captured={:<6} encoded={:<6} dropped(cap/tf)={}/{} zoom={:.2}x ({})",
                printer_stats.frames_captured.load(Ordering::Relaxed),
                printer_stats.frames_encoded.load(Ordering::Relaxed),
                printer_stats.frames_dropped_capture.load(Ordering::Relaxed),
                printer_stats
                    .frames_dropped_transform
                    .load(Ordering::Relaxed),
                *printer_zoom.scale.lock().unwrap(),
                printer_zoom.preset_id.lock().unwrap(),
            );
        }
    });

    std::thread::sleep(Duration::from_secs(seconds));
    stop_printer.store(1, Ordering::Relaxed);
    let _ = printer.join();
    let _ = (w, h);

    let started = Instant::now();
    let output = handle.stop()?;
    println!();
    println!(
        "recording finalized in {:.1}s",
        started.elapsed().as_secs_f64()
    );
    println!("  output:   {}", output.output_path.display());
    println!("  frames:   {}", output.frames_written);
    println!("  backend:  {}", output.backend);
    println!("  duration: {:.1}s", output.duration_s);
    Ok(())
}

fn chrono_stamp() -> String {
    // No chrono dep: milliseconds-since-epoch is unique enough for a name.
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    format!("{ms}")
}
