//! Explicit opt-in probe, excluded from normal application builds. It reads
//! geometry, focus flags and HRESULTs only. No content, titles, input or images.
use super::super::*;
use super::{accessibility::AccessibilityReader, caret_worker::FocusKey, foreground_caret};
use crossbeam_channel::bounded;
use std::io::{self, Write};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};

pub fn run_caret_geometry_probe(seconds: u64) -> Result<()> {
    anyhow::ensure!((1..=30).contains(&seconds), "Duration must be 1–30 seconds");
    let (reports_tx, reports) = bounded::<String>(32);
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let started = Instant::now();
    let deadline = started + Duration::from_secs(seconds);
    let _worker = thread::Builder::new()
        .name("kelios-caret-probe".into())
        .spawn(move || {
            // Physical pixels on this thread only; no process/global DPI change.
            unsafe {
                let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            }
            let Some(reader) = AccessibilityReader::new() else {
                let _ = reports_tx.try_send("status=accessibility-initialization-failed".into());
                return;
            };
            while !worker_stop.load(Ordering::Acquire) && Instant::now() < deadline {
                let report = probe(&reader);
                let _ = reports_tx.try_send(format!(
                    "elapsed_ms={} {report}",
                    started.elapsed().as_millis()
                ));
                // This is diagnostic sampling only, not recording or preview FPS.
                thread::sleep(Duration::from_millis(100));
            }
        })?;
    // Even an unresponsive external provider cannot prevent probe shutdown.
    // No file writes and no joining a blocked provider on the calling thread.
    let outcome = (|| -> Result<()> {
        let mut output = io::stdout().lock();
        writeln!(
            output,
            "Caret probe: geometry only; duration={seconds}s; no text or images"
        )?;
        output.flush()?;
        while Instant::now() < deadline {
            match reports.recv_timeout(Duration::from_millis(200)) {
                Ok(report) => {
                    writeln!(output, "{report}")?;
                    output.flush()?;
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(())
    })();
    stop.store(true, Ordering::Release);
    outcome
}

fn probe(reader: &AccessibilityReader) -> String {
    unsafe {
        let window = GetForegroundWindow();
        let mut rect = RECT::default();
        if window.0.is_null() || GetWindowRect(window, &mut rect).is_err() {
            return "status=no-foreground-bounds".into();
        }
        let Some(bounds) = sources::rect_from_win32(rect) else {
            return "status=invalid-foreground-bounds".into();
        };
        let target = CaptureTarget::Window {
            handle: window.0 as isize,
            bounds,
        };
        let Some(key) = FocusKey::current(&target, bounds) else {
            return "status=foreground-ineligible".into();
        };
        let native = foreground_caret(&target, bounds);
        let query_started = Instant::now();
        let details = reader.range_details(key);
        let custom_caret = super::legacy_caret::rectangle(key);
        match reader.probe(key) {
            Ok(position) => format!(
                "native={native:?} accessibility={position:?} custom_caret={custom_caret:?} query_ms={} details={details:?}",
                query_started.elapsed().as_millis()
            ),
            Err(reason) => format!(
                "native={native:?} accessibility=unavailable custom_caret={custom_caret:?} rejected={} hresult={:?} query_ms={}",
                reason.stage,
                reason.hresult,
                query_started.elapsed().as_millis()
            ),
        }
    }
}
