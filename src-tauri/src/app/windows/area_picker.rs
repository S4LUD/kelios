#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AreaPickerRequest {
    active: bool,
    request_id: u64,
    display_width: u32,
    display_height: u32,
    initial_selection: Option<CaptureRegionSelection>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AreaPickerPoll {
    completed: bool,
    request_id: u64,
    selection: Option<CaptureRegionSelection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AreaPickerRect {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    viewport_width: f64,
    viewport_height: f64,
}

#[tauri::command]
fn begin_area_selection(
    display_id: Option<String>,
    initial_region: Option<CaptureRegionSelection>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<u64> {
    if recording_blocks_editor_actions(&state) {
        return OpResult::err("an area cannot be changed while recording");
    }

    let sources = kelios_engine::list_capture_sources();
    let requested = display_id.filter(|id| !id.is_empty());
    let display = requested
        .as_deref()
        .and_then(|id| {
            sources.iter().find(|source| {
                source.id == id && source.kind == kelios_engine::CaptureSourceKind::Display
            })
        })
        .or_else(|| {
            sources.iter().find(|source| {
                source.kind == kelios_engine::CaptureSourceKind::Display && source.primary
            })
        })
        .or_else(|| {
            sources
                .iter()
                .find(|source| source.kind == kelios_engine::CaptureSourceKind::Display)
        });
    let Some(display) = display else {
        return OpResult::err("no display is available for area selection");
    };
    let Some(overlay) = app.get_webview_window("area-selection-overlay") else {
        return OpResult::err("area selection window is unavailable");
    };

    let request_id = {
        let mut picker = state.19.lock().unwrap();
        picker.request_id = picker.request_id.wrapping_add(1).max(1);
        picker.display_id.clone_from(&display.id);
        picker.display_width = display.bounds.width;
        picker.display_height = display.bounds.height;
        picker.initial_selection = initial_region.filter(|region| {
            region.display_id == display.id
                && region.width >= 32
                && region.height >= 32
                && region
                    .x
                    .checked_add(region.width)
                    .is_some_and(|right| right <= display.bounds.width)
                && region
                    .y
                    .checked_add(region.height)
                    .is_some_and(|bottom| bottom <= display.bounds.height)
        });
        picker.outcome = None;
        picker.request_id
    };

    let _ = overlay.hide();
    let _ = overlay.set_ignore_cursor_events(false);
    if let Err(error) = overlay.set_position(tauri::PhysicalPosition::new(
        display.bounds.x,
        display.bounds.y,
    )) {
        cancel_area_selection(&app, &state);
        return OpResult::err(format!("could not position area selector: {error}"));
    }
    if let Err(error) = overlay.set_size(tauri::PhysicalSize::new(
        display.bounds.width,
        display.bounds.height,
    )) {
        cancel_area_selection(&app, &state);
        return OpResult::err(format!("could not size area selector: {error}"));
    }
    configure_floating_window(&overlay);
    if !require_window_capture_excluded(&overlay) {
        cancel_area_selection(&app, &state);
        return OpResult::err("could not exclude the area selector from capture");
    }
    if let Err(error) = overlay.show().and_then(|()| overlay.set_focus()) {
        cancel_area_selection(&app, &state);
        return OpResult::err(format!("could not show area selector: {error}"));
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.hide();
    }
    OpResult::ok(request_id)
}

#[tauri::command]
fn get_area_selection_request(state: State<AppState>) -> AreaPickerRequest {
    let picker = state.19.lock().unwrap();
    AreaPickerRequest {
        active: picker.request_id != 0 && picker.outcome.is_none(),
        request_id: picker.request_id,
        display_width: picker.display_width,
        display_height: picker.display_height,
        initial_selection: picker.initial_selection.clone(),
    }
}

#[tauri::command]
fn complete_area_selection(
    request_id: u64,
    rect: Option<AreaPickerRect>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    let selection = {
        let picker = state.19.lock().unwrap();
        if picker.request_id == 0 || picker.request_id != request_id || picker.outcome.is_some() {
            return OpResult::err("area selection request expired");
        }
        match rect {
            Some(rect) => match physical_area_selection(&picker, rect) {
                Ok(selection) => Some(selection),
                Err(error) => return OpResult::err(error),
            },
            None => None,
        }
    };

    if let Some(selection) = selection.as_ref() {
        if let Err(error) = kelios_engine::resolve_region_target(
            &selection.display_id,
            selection.x,
            selection.y,
            selection.width,
            selection.height,
        )
        {
            return OpResult::err(format!(
                "the selected area is no longer available: {error:#}"
            ));
        }
    }
    let keep_boundary = selection.is_some();
    state.19.lock().unwrap().outcome = Some(selection);
    if keep_boundary {
        if let Some(overlay) = app.get_webview_window("area-selection-overlay") {
            let _ = overlay.set_ignore_cursor_events(true);
        }
    } else {
        close_area_selection(&app);
    }
    OpResult::ok(())
}

#[tauri::command]
fn dismiss_area_selection_boundary(app: tauri::AppHandle) -> OpResult<()> {
    close_area_selection(&app);
    OpResult::ok(())
}

#[tauri::command]
fn take_area_selection_result(state: State<AppState>) -> AreaPickerPoll {
    let mut picker = state.19.lock().unwrap();
    match picker.outcome.take() {
        Some(selection) => AreaPickerPoll {
            completed: true,
            request_id: picker.request_id,
            selection,
        },
        None => AreaPickerPoll {
            completed: false,
            request_id: picker.request_id,
            selection: None,
        },
    }
}

fn physical_area_selection(
    picker: &AreaPickerState,
    rect: AreaPickerRect,
) -> Result<CaptureRegionSelection, String> {
    let values = [
        rect.left,
        rect.top,
        rect.width,
        rect.height,
        rect.viewport_width,
        rect.viewport_height,
    ];
    if values.iter().any(|value| !value.is_finite())
        || rect.viewport_width <= 0.0
        || rect.viewport_height <= 0.0
        || rect.width <= 0.0
        || rect.height <= 0.0
    {
        return Err(String::from("the selected area is invalid"));
    }

    let scale_x = f64::from(picker.display_width) / rect.viewport_width;
    let scale_y = f64::from(picker.display_height) / rect.viewport_height;
    let left = (rect.left.max(0.0) * scale_x).floor() as u32;
    let top = (rect.top.max(0.0) * scale_y).floor() as u32;
    let right = ((rect.left + rect.width).min(rect.viewport_width) * scale_x).ceil() as u32;
    let bottom = ((rect.top + rect.height).min(rect.viewport_height) * scale_y).ceil() as u32;
    let left = left.min(picker.display_width);
    let top = top.min(picker.display_height);
    let right = right.clamp(left, picker.display_width);
    let bottom = bottom.clamp(top, picker.display_height);
    let width = right.saturating_sub(left);
    let height = bottom.saturating_sub(top);
    if width < 32 || height < 32 {
        return Err(String::from("select an area at least 32 by 32 pixels"));
    }
    Ok(CaptureRegionSelection {
        display_id: picker.display_id.clone(),
        x: left,
        y: top,
        width,
        height,
    })
}

fn cancel_area_selection(app: &tauri::AppHandle, state: &State<AppState>) {
    state.19.lock().unwrap().outcome = Some(None);
    close_area_selection(app);
}

fn close_area_selection(app: &tauri::AppHandle) {
    if let Some(overlay) = app.get_webview_window("area-selection-overlay") {
        let _ = overlay.set_ignore_cursor_events(false);
        let _ = overlay.hide();
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.set_focus();
    }
}

#[cfg(test)]
mod area_picker_tests {
    use super::*;

    fn picker(width: u32, height: u32) -> AreaPickerState {
        AreaPickerState {
            request_id: 1,
            display_id: String::from("display:1"),
            display_width: width,
            display_height: height,
            initial_selection: None,
            outcome: None,
        }
    }

    #[test]
    fn converts_logical_selection_to_physical_pixels() {
        let selection = physical_area_selection(
            &picker(1920, 1080),
            AreaPickerRect {
                left: 100.0,
                top: 50.0,
                width: 500.0,
                height: 300.0,
                viewport_width: 1280.0,
                viewport_height: 720.0,
            },
        )
        .unwrap();
        assert_eq!((selection.x, selection.y), (150, 75));
        assert_eq!((selection.width, selection.height), (750, 450));
    }

    #[test]
    fn clamps_selection_to_display_edges() {
        let selection = physical_area_selection(
            &picker(1920, 1080),
            AreaPickerRect {
                left: 1200.0,
                top: 680.0,
                width: 200.0,
                height: 100.0,
                viewport_width: 1280.0,
                viewport_height: 720.0,
            },
        )
        .unwrap();
        assert_eq!((selection.x, selection.y), (1800, 1020));
        assert_eq!((selection.width, selection.height), (120, 60));
    }

    #[test]
    fn rejects_tiny_or_non_finite_selections() {
        let tiny = AreaPickerRect {
            left: 0.0,
            top: 0.0,
            width: 10.0,
            height: 10.0,
            viewport_width: 1920.0,
            viewport_height: 1080.0,
        };
        assert!(physical_area_selection(&picker(1920, 1080), tiny).is_err());
        let invalid = AreaPickerRect {
            left: f64::NAN,
            top: 0.0,
            width: 100.0,
            height: 100.0,
            viewport_width: 1920.0,
            viewport_height: 1080.0,
        };
        assert!(physical_area_selection(&picker(1920, 1080), invalid).is_err());
    }
}
