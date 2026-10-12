use super::*;

impl CaptureTarget {
    pub fn desktop_bounds(&self) -> CaptureRect {
        match self {
            Self::PrimaryDisplay => CaptureRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            Self::Display { bounds, .. }
            | Self::Window { bounds, .. }
            | Self::Region { region: bounds, .. } => *bounds,
        }
    }

    pub(super) fn bounds(&self) -> CaptureRect {
        self.desktop_bounds()
    }
}

pub(super) fn rect_from_tuple(rect: (i32, i32, i32, i32)) -> Result<CaptureRect> {
    rect_from_win32(RECT {
        left: rect.0,
        top: rect.1,
        right: rect.2,
        bottom: rect.3,
    })
    .context("capture target has no drawable area")
}

pub(super) fn monitor_rect(monitor: HMONITOR) -> Result<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
    if ok.as_bool() {
        let r: RECT = info.rcMonitor;
        Ok((r.left, r.top, r.right, r.bottom))
    } else {
        bail!("GetMonitorInfoW failed for primary monitor")
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "cursor worker receives explicit shared capture channels and controls"
)]
pub(super) fn spawn_cursor_thread(
    epoch: Instant,
    target: CaptureTarget,
    cursor: Arc<Mutex<CursorSample>>,
    clicks: ClickQueue,
    keyboard_activity_ms: Arc<AtomicU64>,
    suppressed: Arc<AtomicBool>,
    drawing_cursor: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("kelios-cursor".into())
        .spawn(move || {
            let period = Duration::from_millis(4); // 250 Hz
            let mut point = POINT::default();
            // Reference handles for the standard shapes: a process-local
            // custom cursor never equals these, and falls back to Arrow.
            let arrow = unsafe { LoadCursorW(None, IDC_ARROW) }.ok();
            let hand = unsafe { LoadCursorW(None, IDC_HAND) }.ok();
            let beam = unsafe { LoadCursorW(None, IDC_IBEAM) }.ok();
            // `updated_ms` means "when the mouse last MOVED": the sample is
            // only rewritten when the position actually changes. Shape
            // changes update `kind` alone and preserve the movement clock.
            let mut last_pos: Option<(i32, i32)> = None;
            let mut prev_lb = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            let mut prev_rb = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
            let mut primary_eligible = false;
            let mut dragging = false;
            let mut previous_keys = [false; 256];
            let mut last_keyboard_poll = Instant::now() - Duration::from_millis(20);
            let own_process_id = unsafe { GetCurrentProcessId() };
            while !stop.load(Ordering::Relaxed) {
                let base_kind = if suppressed.load(Ordering::Acquire) {
                    CursorKind::Hidden
                } else if drawing_cursor.load(Ordering::Acquire) {
                    CursorKind::Pencil
                } else {
                    cursor_kind(arrow, hand, beam)
                };
                // Rising-edge click detection for the ripple overlay.
                let lb = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
                let rb = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
                if last_keyboard_poll.elapsed() >= Duration::from_millis(20) {
                    if typing_key_pressed(&mut previous_keys)
                        && !foreground_is_owned_by_process(own_process_id)
                    {
                        keyboard_activity_ms
                            .store(epoch.elapsed().as_millis() as u64, Ordering::Release);
                    }
                    last_keyboard_poll = Instant::now();
                }
                unsafe {
                    if GetCursorPos(&mut point).is_ok() {
                        let moved = last_pos.is_some_and(|last| last != (point.x, point.y));
                        if !lb && !rb {
                            dragging = false;
                        } else if moved {
                            dragging = true;
                        }
                        let kind = if matches!(base_kind, CursorKind::Hidden | CursorKind::Pencil) {
                            base_kind
                        } else if point_is_owned_by_process(point, own_process_id) {
                            CursorKind::Hidden
                        } else if dragging {
                            CursorKind::Grabbing
                        } else {
                            base_kind
                        };
                        let bounds = match &target {
                            CaptureTarget::Window { handle, bounds } => {
                                let hwnd = HWND(*handle as *mut std::ffi::c_void);
                                let mut rect = RECT::default();
                                if GetWindowRect(hwnd, &mut rect).is_ok() {
                                    rect_from_win32(rect).unwrap_or(*bounds)
                                } else {
                                    *bounds
                                }
                            }
                            _ => target.bounds(),
                        };
                        let mut sample = cursor.lock().unwrap();
                        let inside = i64::from(point.x) >= i64::from(bounds.x)
                            && i64::from(point.y) >= i64::from(bounds.y)
                            && i64::from(point.x) < i64::from(bounds.x) + i64::from(bounds.width)
                            && i64::from(point.y) < i64::from(bounds.y) + i64::from(bounds.height);
                        sample.primary_down = update_drag_eligibility(&mut primary_eligible, lb, prev_lb,
                            inside && !matches!(kind, CursorKind::Hidden | CursorKind::Pencil));
                        if last_pos != Some((point.x, point.y)) {
                            sample.x = (point.x - bounds.x).clamp(0, bounds.width as i32) as f32;
                            sample.y = (point.y - bounds.y).clamp(0, bounds.height as i32) as f32;
                            // Zero is the cross-platform "no sample yet"
                            // sentinel. Preserve a cursor captured during the
                            // first millisecond as a valid initial sample.
                            sample.updated_ms = (epoch.elapsed().as_millis() as u64).max(1);
                            last_pos = Some((point.x, point.y));
                        }
                        if sample.kind != kind {
                            sample.kind = kind;
                        }
                        if ((lb && !prev_lb) || (rb && !prev_rb))
                            && !point_is_owned_by_process(point, own_process_id)
                        {
                            let (x, y) = (sample.x, sample.y);
                            drop(sample);
                            let mut q = clicks.lock().unwrap();
                            if q.len() >= 8 {
                                q.pop_front();
                            }
                            q.push_back(ClickEvent {
                                x,
                                y,
                                pressed_ms: epoch.elapsed().as_millis() as u64,
                                right: rb && !prev_rb,
                            });
                        }
                    } else {
                        // Losing pointer state must end a held gesture, not
                        // leave Smart Zoom stuck in dragging mode.
                        cursor.lock().unwrap().primary_down = false;
                        primary_eligible = false;
                    }
                }
                prev_lb = lb;
                prev_rb = rb;
                thread::sleep(period);
            }
        })
        .expect("failed to spawn cursor thread");
}

fn update_drag_eligibility(eligible: &mut bool, down: bool, was_down: bool, allowed: bool) -> bool {
    if !down || !allowed { *eligible = false; }
    else if !was_down { *eligible = true; }
    down && *eligible
}

#[cfg(test)]
mod drag_tests {
    use super::update_drag_eligibility;
    #[test]
    fn drag_requires_a_real_press_in_capture_and_cannot_restart_after_lost_state() {
        let mut eligible = false;
        assert!(!update_drag_eligibility(&mut eligible, true, true, true));
        assert!(!update_drag_eligibility(&mut eligible, false, true, true));
        assert!(update_drag_eligibility(&mut eligible, true, false, true));
        assert!(update_drag_eligibility(&mut eligible, true, true, true));
        assert!(!update_drag_eligibility(&mut eligible, true, true, false));
        assert!(!update_drag_eligibility(&mut eligible, true, true, true));
        assert!(!update_drag_eligibility(&mut eligible, false, true, true));
        assert!(!update_drag_eligibility(&mut eligible, true, false, false));
        assert!(!update_drag_eligibility(&mut eligible, true, true, true));
    }
}

/// Detects only that a text-producing/editing key had a rising edge. The
/// virtual-key identity is discarded immediately and never leaves this loop.
fn typing_key_pressed(previous: &mut [bool; 256]) -> bool {
    let mut pressed = false;
    for key in (8u8..=13)
        .chain(32..=32)
        .chain(48..=90)
        .chain(96..=111)
        .chain(186..=226)
    {
        let down = unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
        pressed |= down && !previous[usize::from(key)];
        previous[usize::from(key)] = down;
    }
    pressed
}

fn foreground_is_owned_by_process(process_id: u32) -> bool {
    unsafe {
        let window = GetForegroundWindow();
        if window.0.is_null() {
            return false;
        }
        let mut owner_process_id = 0u32;
        let _ = GetWindowThreadProcessId(window, Some(&mut owner_process_id));
        owner_process_id == process_id
    }
}

/// Returns true when the pointer is over a top-level window owned by this
/// process. WebView child windows may run in a separate renderer process, so
/// resolve to the root native window before comparing process IDs.
fn point_is_owned_by_process(point: POINT, process_id: u32) -> bool {
    unsafe {
        let child = WindowFromPoint(point);
        if child.0.is_null() {
            return false;
        }
        let root = GetAncestor(child, GA_ROOT);
        let window = if root.0.is_null() { child } else { root };
        let mut owner_process_id = 0u32;
        let _ = GetWindowThreadProcessId(window, Some(&mut owner_process_id));
        owner_process_id == process_id
    }
}

/// Classifies the current system cursor by handle.
///
/// Hidden (OS suppresses it, e.g. while typing) maps to `Hidden` so the
/// overlay draws nothing; anything unrecognized maps to `Arrow`.
fn cursor_kind(arrow: Option<HCURSOR>, hand: Option<HCURSOR>, beam: Option<HCURSOR>) -> CursorKind {
    let mut info = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetCursorInfo(&mut info) }.is_err() {
        return CursorKind::Arrow;
    }
    // CURSOR_SHOWING is the only documented flag: anything else means the
    // OS is hiding the cursor (e.g. while typing).
    if info.flags != CURSOR_SHOWING {
        return CursorKind::Hidden;
    }
    if info.hCursor.0.is_null() {
        return CursorKind::Hidden;
    }
    let current = Some(info.hCursor);
    if current == arrow {
        CursorKind::Arrow
    } else if current == hand {
        CursorKind::Hand
    } else if current == beam {
        CursorKind::IBeam
    } else {
        CursorKind::Arrow
    }
}
