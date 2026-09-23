use super::*;

/// Capture configuration.
#[derive(Debug, Clone)]
pub struct CaptureConfig {
    /// Target emitted fps (frames above this rate are drained but not copied).
    pub fps: u32,
    /// Validated native source selected immediately before recording.
    pub target: CaptureTarget,
    /// Cursor sampling is required for recordings but not source thumbnails.
    pub capture_cursor: bool,
    /// Optional fixed output size for lightweight preview sessions.
    pub output_size: Option<(u32, u32)>,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            fps: 30,
            target: CaptureTarget::PrimaryDisplay,
            capture_cursor: true,
            output_size: None,
        }
    }
}

/// Rectangle in physical desktop pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A native WGC source. Raw handles are short-lived identifiers and are
/// always revalidated immediately before a recording starts.
#[derive(Debug, Clone)]
pub enum CaptureTarget {
    PrimaryDisplay,
    Display {
        handle: isize,
        bounds: CaptureRect,
    },
    Window {
        handle: isize,
        bounds: CaptureRect,
    },
    Region {
        display_handle: isize,
        display_bounds: CaptureRect,
        region: CaptureRect,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureSourceKind {
    Display,
    Window,
}

fn is_system_auxiliary_window(title: &str) -> bool {
    // WinUI creates visible top-level `PopupHost` surfaces for transient UI
    // such as menus and flyouts. Program Manager is the desktop shell, while
    // NVIDIA's overlay is not an independently capturable application window.
    ["PopupHost", "Program Manager", "NVIDIA GeForce Overlay"]
        .iter()
        .any(|excluded| title.eq_ignore_ascii_case(excluded))
}

/// User-facing source returned by native enumeration.
#[derive(Debug, Clone)]
pub struct CaptureSource {
    pub id: String,
    pub name: String,
    pub kind: CaptureSourceKind,
    pub bounds: CaptureRect,
    pub primary: bool,
}

pub(super) fn rect_from_win32(rect: RECT) -> Option<CaptureRect> {
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    (width >= 16 && height >= 16).then_some(CaptureRect {
        x: rect.left,
        y: rect.top,
        width,
        height,
    })
}

unsafe extern "system" fn enum_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let sources = unsafe { &mut *(data.0 as *mut Vec<CaptureSource>) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        && let Some(bounds) = rect_from_win32(info.rcMonitor)
    {
        let primary = info.dwFlags & MONITORINFOF_PRIMARY != 0;
        sources.push(CaptureSource {
            id: format!("display:{}", monitor.0 as isize),
            name: String::new(),
            kind: CaptureSourceKind::Display,
            bounds,
            primary,
        });
    }
    true.into()
}

unsafe extern "system" fn enum_window(hwnd: HWND, data: LPARAM) -> BOOL {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return true.into();
    }
    let mut cloaked = 0u32;
    if unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked != 0
    {
        return true.into();
    }
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    if title_len <= 0 {
        return true.into();
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == unsafe { GetCurrentProcessId() } {
        return true.into();
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return true.into();
    }
    let Some(bounds) = rect_from_win32(rect) else {
        return true.into();
    };
    let mut title = vec![0u16; title_len as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, &mut title) };
    if copied <= 0 {
        return true.into();
    }
    title.truncate(copied as usize);
    let name = String::from_utf16_lossy(&title).trim().to_owned();
    if name.is_empty() || is_system_auxiliary_window(&name) {
        return true.into();
    }
    let sources = unsafe { &mut *(data.0 as *mut Vec<CaptureSource>) };
    sources.push(CaptureSource {
        id: format!("window:{}", hwnd.0 as isize),
        name,
        kind: CaptureSourceKind::Window,
        bounds,
        primary: false,
    });
    true.into()
}

/// Enumerates viable displays and top-level application windows. Handles can
/// disappear at any time, so callers must pass the selected ID through
/// [`resolve_capture_target`] again when recording starts.
pub fn list_capture_sources() -> Vec<CaptureSource> {
    let mut sources: Vec<CaptureSource> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor),
            LPARAM((&mut sources as *mut Vec<CaptureSource>) as isize),
        );
    }
    let mut display_number = 1usize;
    for source in sources.iter_mut() {
        if source.kind == CaptureSourceKind::Display {
            source.name = if source.primary {
                format!("Display {display_number} (Primary)")
            } else {
                format!("Display {display_number}")
            };
            display_number += 1;
        }
    }
    unsafe {
        let _ = EnumWindows(
            Some(enum_window),
            LPARAM((&mut sources as *mut Vec<CaptureSource>) as isize),
        );
    }
    sources
}

fn parse_handle(id: &str, prefix: &str) -> Option<isize> {
    id.strip_prefix(prefix)?.parse().ok()
}

/// Resolves and validates a source ID against a fresh native enumeration.
pub fn resolve_capture_target(id: Option<&str>) -> Result<CaptureTarget> {
    let sources = list_capture_sources();
    let source = match id.filter(|id| !id.is_empty()) {
        Some(id) => sources.iter().find(|source| source.id == id),
        None => sources
            .iter()
            .find(|source| source.kind == CaptureSourceKind::Display && source.primary),
    }
    .context("the selected capture target is no longer available")?;
    match source.kind {
        CaptureSourceKind::Display => Ok(CaptureTarget::Display {
            handle: parse_handle(&source.id, "display:").context("invalid display identifier")?,
            bounds: source.bounds,
        }),
        CaptureSourceKind::Window => Ok(CaptureTarget::Window {
            handle: parse_handle(&source.id, "window:").context("invalid window identifier")?,
            bounds: source.bounds,
        }),
    }
}

/// Creates a validated crop target inside a selected display. Coordinates are
/// relative to that display in physical pixels.
pub fn resolve_region_target(
    display_id: &str,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<CaptureTarget> {
    let display = resolve_capture_target(Some(display_id))?;
    let CaptureTarget::Display { handle, bounds } = display else {
        bail!("custom areas must belong to a display");
    };
    if width < 32 || height < 32 {
        bail!("capture area must be at least 32 by 32 pixels");
    }
    let right = x.checked_add(width).context("capture area is too wide")?;
    let bottom = y.checked_add(height).context("capture area is too tall")?;
    if right > bounds.width || bottom > bounds.height {
        bail!("capture area falls outside the selected display");
    }
    Ok(CaptureTarget::Region {
        display_handle: handle,
        display_bounds: bounds,
        region: CaptureRect {
            x: bounds.x + x as i32,
            y: bounds.y + y as i32,
            width,
            height,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::is_system_auxiliary_window;

    #[test]
    fn filters_windows_popup_hosts_only() {
        assert!(is_system_auxiliary_window("PopupHost"));
        assert!(is_system_auxiliary_window("popuphost"));
        assert!(is_system_auxiliary_window("Program Manager"));
        assert!(is_system_auxiliary_window("NVIDIA GeForce Overlay"));
        assert!(!is_system_auxiliary_window("PopupHost Studio"));
        assert!(!is_system_auxiliary_window("Calculator"));
    }
}
