use super::*;
#[derive(Serialize, Deserialize)]
struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}
pub(super) fn restore_bounds(window: &tauri::WebviewWindow) {
    let state = shared();
    let mut state = state.lock().unwrap();
    if state.bounds_restored {
        return;
    }
    state.bounds_restored = true;
    drop(state);
    let Ok(root) = store::directory(window.app_handle()) else {
        return;
    };
    let Ok(bytes) = std::fs::read(root.join("window.json")) else {
        return;
    };
    if bytes.len() > 2048 {
        return;
    }
    let Ok(bounds) = serde_json::from_slice::<Bounds>(&bytes) else {
        return;
    };
    let Some(monitor) = window
        .monitor_from_point(f64::from(bounds.x), f64::from(bounds.y))
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten())
    else {
        return;
    };
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let width = ((f64::from(bounds.width.clamp(320, 1200)) * scale) as u32).min(area.size.width);
    let height = ((f64::from(bounds.height.clamp(240, 1200)) * scale) as u32).min(area.size.height);
    let max_x = area.position.x + area.size.width.saturating_sub(width) as i32;
    let max_y = area.position.y + area.size.height.saturating_sub(height) as i32;
    let _ = window.set_size(tauri::PhysicalSize::new(width, height));
    let _ = window.set_position(tauri::PhysicalPosition::new(
        bounds.x.clamp(area.position.x, max_x),
        bounds.y.clamp(area.position.y, max_y),
    ));
}
pub(crate) fn persist_bounds(window: &tauri::Window) {
    static REVISION: AtomicU64 = AtomicU64::new(0);
    if !shared().lock().unwrap().visible {
        return;
    }
    let (Ok(position), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.outer_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    let Ok(root) = store::directory(window.app_handle()) else {
        return;
    };
    let bounds = Bounds {
        x: position.x,
        y: position.y,
        width: (f64::from(size.width) / scale) as u32,
        height: (f64::from(size.height) / scale) as u32,
    };
    let revision = REVISION.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        if REVISION.load(Ordering::Relaxed) != revision {
            return;
        }
        let result = (|| {
            use std::io::Write;
            std::fs::create_dir_all(&root)?;
            let mut file = tempfile::NamedTempFile::new_in(&root)?;
            serde_json::to_writer(file.as_file_mut(), &bounds)?;
            file.flush()?;
            file.persist(root.join("window.json"))?;
            Ok::<_, Box<dyn std::error::Error>>(())
        })();
        if let Err(error) = result {
            eprintln!("Could not save live transcript window position: {error}");
        }
    });
}
