use super::*;

pub(super) fn spawn_zoom_control(
    stop: &Arc<AtomicBool>,
    zoom_state: &Arc<Mutex<ZoomState>>,
    zoom_status: &ZoomStatus,
    clock: &MediaClock,
    toggle_rx: Receiver<kelios_hotkeys::HotkeyEvent>,
) -> Result<JoinHandle<()>> {
    // Control thread: preset toggles → zoom state.
    let control_stop = stop.clone();
    let control_zoom = zoom_state.clone();
    let control_status = zoom_status.clone();
    let control_clock = clock.clone();
    let control_join = std::thread::Builder::new()
        .name("kelios-zoom-ctl".into())
        .spawn(move || {
            while !control_stop.load(Ordering::Relaxed) {
                match toggle_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => {
                        let preset = &kelios_hotkeys::M0_PRESETS[event.preset_index];
                        let now = control_clock.elapsed().as_millis() as u64;
                        let mut zoom = control_zoom.lock().unwrap();
                        // Pressing the active preset's combo zooms out;
                        // pressing a different preset retargets to it.
                        let target =
                            if zoom.target_scale() > 1.0 && zoom.target_scale() == preset.scale {
                                1.0
                            } else {
                                preset.scale
                            };
                        zoom.set_target(target, now as f64);
                        control_status.active.store(target > 1.0, Ordering::Relaxed);
                        *control_status.preset_id.lock().unwrap() = if target > 1.0 {
                            preset.id.to_string()
                        } else {
                            String::from("-")
                        };
                        info!(
                            "zoom toggle: preset={} scale={:.2} on={} (t={now}ms)",
                            preset.id,
                            preset.scale,
                            target > 1.0
                        );
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })?;
    Ok(control_join)
}
