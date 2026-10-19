use super::*;
use windows::Win32::{
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo},
};

mod accessibility;
mod caret_worker;
mod selection;
#[cfg(feature = "caret-diagnostics")]
pub(super) mod diagnostics;
#[cfg(feature = "caret-diagnostics")]
mod legacy_caret;

const TYPING_RECENCY_MS: u64 = 500;

#[derive(Default)]
pub(super) struct CaretReader {
    fallback: caret_worker::CaretWorker,
    selection: selection::CaretSelection,
}

impl CaretReader {
    pub(super) fn clear(&mut self) {
        self.fallback.clear();
        self.selection = Default::default();
    }

    pub(super) fn query(&mut self, target: &CaptureTarget, bounds: CaptureRect) -> Option<(f32, f32)> {
        let Some(key) = caret_worker::FocusKey::current(target, bounds) else {
            self.clear();
            return None;
        };
        // Native caret rectangles can belong to a hidden/internal text input.
        // Keep probing the focused provider even while native geometry exists.
        let native = foreground_caret(target, bounds);
        let accessible = self.fallback.query(key);
        self.selection.select(key, native, accessible, Instant::now())
    }
}

#[derive(Default)]
pub(super) struct TypingTracker {
    last_typing_ms: u64,
    focus: Option<(f32, f32)>,
}

impl TypingTracker {
    pub(super) fn update(
        &mut self,
        now: u64,
        typing: bool,
        allowed: bool,
        query: impl FnOnce() -> Option<(f32, f32)>,
    ) -> (Option<(f32, f32)>, bool) {
        if !allowed {
            self.last_typing_ms = 0;
            self.focus = None;
            return (None, false);
        }
        if typing {
            self.last_typing_ms = now.max(1);
        }
        // The caret may be published just after the keyboard poll. Briefly
        // follow geometry updates after input, but never track an idle caret.
        let recent = self.last_typing_ms > 0 && now.saturating_sub(self.last_typing_ms) <= TYPING_RECENCY_MS;
        let focus = if recent { query() } else { None };
        let moved = focus.is_some() && focus != self.focus;
        self.focus = focus;
        (focus, typing || (recent && moved))
    }
}

/// Read geometry only. No text, selection contents, accessibility tree or
/// cross-process synchronous messages are requested. Unsupported apps return
/// None and retain pointer-based typing focus.
pub(super) fn foreground_caret(target: &CaptureTarget, bounds: CaptureRect) -> Option<(f32, f32)> {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return None;
        }
        if let CaptureTarget::Window { handle, .. } = target {
            let captured = HWND(*handle as *mut std::ffi::c_void);
            if GetAncestor(foreground, GA_ROOT) != GetAncestor(captured, GA_ROOT) {
                return None;
            }
        }
        let mut process = 0;
        let thread = GetWindowThreadProcessId(foreground, Some(&mut process));
        if thread == 0 || process == GetCurrentProcessId() {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if info.hwndCaret.0.is_null()
            || info.hwndFocus.0.is_null()
            || !IsWindowVisible(info.hwndCaret).as_bool()
            || GetAncestor(info.hwndCaret, GA_ROOT) != GetAncestor(foreground, GA_ROOT)
        {
            return None;
        }
        let rect = info.rcCaret;
        // A zero-width insertion caret is valid, a zero-height/malformed rect
        // is not. Do not require GUI_CARETBLINKING: blink must not move focus.
        if rect.bottom <= rect.top || rect.right < rect.left {
            return None;
        }
        let mut point = POINT {
            x: ((i64::from(rect.left) + i64::from(rect.right)) / 2) as i32,
            y: ((i64::from(rect.top) + i64::from(rect.bottom)) / 2) as i32,
        };
        if !ClientToScreen(info.hwndCaret, &mut point).as_bool() {
            return None;
        }
        relative_position(point, bounds)
    }
}

fn relative_position(point: POINT, bounds: CaptureRect) -> Option<(f32, f32)> {
    let x = i64::from(point.x) - i64::from(bounds.x);
    let y = i64::from(point.y) - i64::from(bounds.y);
    (x >= 0 && y >= 0 && x < i64::from(bounds.width) && y < i64::from(bounds.height))
        .then_some((x as f32, y as f32))
}

pub(super) fn intersects_capture(rect: RECT, bounds: CaptureRect) -> bool {
    bounds.width > 0
        && bounds.height > 0
        && rect.right > rect.left
        && rect.bottom > rect.top
        && i64::from(rect.left) < i64::from(bounds.x) + i64::from(bounds.width)
        && i64::from(rect.top) < i64::from(bounds.y) + i64::from(bounds.height)
        && i64::from(rect.right) > i64::from(bounds.x)
        && i64::from(rect.bottom) > i64::from(bounds.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_caret_updates_and_held_input_follow_without_tracking_idle_or_owned_windows() {
        let mut tracker = TypingTracker::default();
        assert_eq!(
            tracker.update(100, false, true, || panic!("No idle caret query")),
            (None, false)
        );
        assert_eq!(tracker.update(120, true, true, || None), (None, true));
        assert_eq!(
            tracker.update(140, false, true, || Some((10.0, 20.0))),
            (Some((10.0, 20.0)), true)
        );
        assert_eq!(
            tracker.update(160, false, true, || Some((10.0, 20.0))),
            (Some((10.0, 20.0)), false)
        );
        assert_eq!(tracker.update(180, false, true, || None), (None, false));
        assert_eq!(
            tracker.update(700, false, true, || panic!("Expired input")),
            (None, false)
        );
        assert_eq!(
            tracker.update(720, true, false, || panic!("Recorder UI excluded")),
            (None, false)
        );
        for now in (800..3000).step_by(20) {
            assert!(tracker.update(now, true, true, || Some((10.0, 20.0))).1);
        }
    }
    #[test]
    fn caret_coordinates_are_capture_relative_and_never_clamped_from_another_screen() {
        let bounds = CaptureRect {
            x: -1920,
            y: 100,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            relative_position(POINT { x: -960, y: 640 }, bounds),
            Some((960.0, 540.0))
        );
        assert_eq!(relative_position(POINT { x: 0, y: 640 }, bounds), None);
        assert_eq!(relative_position(POINT { x: -1921, y: 640 }, bounds), None);
        assert_eq!(relative_position(POINT { x: -960, y: 99 }, bounds), None);
        assert_eq!(relative_position(POINT { x: -960, y: 1180 }, bounds), None);
        assert!(intersects_capture(
            RECT {
                left: -1000,
                top: 200,
                right: -500,
                bottom: 800
            },
            bounds
        ));
        assert!(!intersects_capture(
            RECT {
                left: 0,
                top: 200,
                right: 500,
                bottom: 800
            },
            bounds
        ));
        assert!(!intersects_capture(
            RECT {
                left: -2000,
                top: 200,
                right: -1920,
                bottom: 800
            },
            bounds
        ));
    }
}
