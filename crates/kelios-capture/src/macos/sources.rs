use super::*;

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    pub fps: u32,
    pub target: CaptureTarget,
    pub capture_cursor: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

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

impl CaptureTarget {
    pub fn desktop_bounds(&self) -> CaptureRect {
        match self {
            Self::PrimaryDisplay => display_bounds(unsafe { CGMainDisplayID() }),
            Self::Display { bounds, .. }
            | Self::Window { bounds, .. }
            | Self::Region { region: bounds, .. } => *bounds,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureSourceKind {
    Display,
    Window,
}

#[derive(Debug, Clone)]
pub struct CaptureSource {
    pub id: String,
    pub name: String,
    pub kind: CaptureSourceKind,
    pub bounds: CaptureRect,
    pub primary: bool,
}

fn display_bounds(id: CGDirectDisplayID) -> CaptureRect {
    let rect = unsafe { CGDisplayBounds(id) };
    CaptureRect {
        x: rect.origin.x.round() as i32,
        y: rect.origin.y.round() as i32,
        width: rect.size.width.round().max(0.0) as u32,
        height: rect.size.height.round().max(0.0) as u32,
    }
}

fn active_displays() -> Vec<CGDirectDisplayID> {
    let mut count = 0;
    if unsafe { CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count) } != 0 || count == 0 {
        return Vec::new();
    }
    let mut displays = vec![0; count as usize];
    if unsafe { CGGetActiveDisplayList(count, displays.as_mut_ptr(), &mut count) } != 0 {
        return Vec::new();
    }
    displays.truncate(count as usize);
    displays
}

pub fn list_capture_sources() -> Vec<CaptureSource> {
    let primary = unsafe { CGMainDisplayID() };
    let mut sources = active_displays()
        .into_iter()
        .enumerate()
        .map(|(index, id)| CaptureSource {
            id: format!("display:{id}"),
            name: if id == primary {
                format!("Display {} (Primary)", index + 1)
            } else {
                format!("Display {}", index + 1)
            },
            kind: CaptureSourceKind::Display,
            bounds: display_bounds(id),
            primary: id == primary,
        })
        .collect::<Vec<_>>();
    let own_pid = std::process::id();
    if let Ok(windows) = xcap::Window::all() {
        sources.extend(windows.into_iter().filter_map(|window| {
            let id = window.id().ok()?;
            let pid = window.pid().ok()?;
            let title = window.title().ok()?;
            let app = window.app_name().ok()?;
            let width = window.width().ok()?;
            let height = window.height().ok()?;
            if pid == own_pid
                || title.trim().is_empty()
                || width < 64
                || height < 64
                || window.is_minimized().unwrap_or(false)
            {
                return None;
            }
            Some(CaptureSource {
                id: format!("window:{id}"),
                name: if app.trim().is_empty() {
                    title
                } else {
                    format!("{app} — {title}")
                },
                kind: CaptureSourceKind::Window,
                bounds: CaptureRect {
                    x: window.x().unwrap_or(0),
                    y: window.y().unwrap_or(0),
                    width,
                    height,
                },
                primary: false,
            })
        }));
    }
    sources
}

pub fn resolve_capture_target(id: Option<&str>) -> Result<CaptureTarget> {
    let sources = list_capture_sources();
    let source = id
        .filter(|value| !value.is_empty())
        .and_then(|id| sources.iter().find(|source| source.id == id))
        .or_else(|| sources.iter().find(|source| source.primary))
        .context("the selected capture target is no longer available")?;
    let handle = source
        .id
        .split_once(':')
        .context("invalid capture identifier")?
        .1
        .parse::<u32>()? as isize;
    match source.kind {
        CaptureSourceKind::Display => Ok(CaptureTarget::Display {
            handle,
            bounds: source.bounds,
        }),
        CaptureSourceKind::Window => Ok(CaptureTarget::Window {
            handle,
            bounds: source.bounds,
        }),
    }
}

pub fn resolve_region_target(
    display_id: &str,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<CaptureTarget> {
    let CaptureTarget::Display { handle, bounds } = resolve_capture_target(Some(display_id))?
    else {
        bail!("custom areas must belong to a display");
    };
    if width < 32
        || height < 32
        || x.saturating_add(width) > bounds.width
        || y.saturating_add(height) > bounds.height
    {
        bail!("capture area is invalid or falls outside the selected display");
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
