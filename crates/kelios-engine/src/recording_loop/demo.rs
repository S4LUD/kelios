use super::*;

pub(crate) fn spawn_demo_thread(
    schedule: Vec<(u64, usize)>,
    clock: MediaClock,
    tx: Sender<kelios_hotkeys::HotkeyEvent>,
    stop: Arc<AtomicBool>,
) -> Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("kelios-demo".into())
        .spawn(move || {
            for (at_ms, preset_index) in schedule {
                while !clock.is_started() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                while clock.elapsed() < Duration::from_millis(at_ms) {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let remaining = Duration::from_millis(at_ms).saturating_sub(clock.elapsed());
                    std::thread::sleep(remaining.min(Duration::from_millis(10)));
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                info!("demo toggle: preset index {preset_index} at t={at_ms}ms");
                let _ = tx.send(kelios_hotkeys::HotkeyEvent { preset_index });
            }
        })
        .context("failed to spawn demo thread")
}
