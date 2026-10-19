//! Windows Graphics Capture backend.
//!
//! Captures a selected display, application window, or display-relative
//! custom area. The capture thread owns its D3D11 device and frame pool,
//! emitting contiguous BGRA frames paced to the target fps. A 250 Hz thread
//! samples the cursor into a shared slot for zoom-follow.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, TrySendError};
use tracing::{debug, info};

use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem},
        DirectX::Direct3D11::IDirect3DDevice,
        DirectX::DirectXPixelFormat,
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND, LPARAM, POINT, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::{
                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Texture2D,
            },
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
            Gdi::{
                DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW,
                GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
                MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
            },
        },
        System::Threading::GetCurrentProcessId,
        System::WinRT::Direct3D11::{
            CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
        },
        System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop,
        System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        },
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, DispatchMessageW, EnumWindows, GA_ROOT, GetAncestor,
                GetCursorInfo, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowRect,
                GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HCURSOR, IDC_ARROW,
                IDC_HAND, IDC_IBEAM, IsIconic, IsWindowVisible, LoadCursorW, MONITORINFOF_PRIMARY,
                MSG, TranslateMessage, WM_QUIT, WindowFromPoint,
            },
        },
    },
    core::{BOOL, Interface, PCWSTR, factory},
};

mod cursor;
mod caret;
#[cfg(feature = "caret-diagnostics")]
pub use caret::diagnostics::run_caret_geometry_probe;
mod gpu_preview;
pub use gpu_preview::{GpuPreviewHost, GpuPreviewTile, GpuPreviewPixels, GpuPreviewFeed,GpuMediaCommand,GpuMediaControl};
mod model;
mod session;
mod sources;

use cursor::{monitor_rect, rect_from_tuple, spawn_cursor_thread};
pub use model::{
    CaptureHandle, CaptureStats, CapturedFrame, ClickEvent, ClickQueue, CursorKind, CursorSample,
    capture_source_thumbnail, primary_refresh_hz, send_drop_oldest, spawn_capture,
    target_refresh_hz,
};
use session::{run_capture, scale_bgra_letterbox};
use sources::rect_from_win32;
pub use sources::{
    CaptureConfig, CaptureRect, CaptureSource, CaptureSourceKind, CaptureTarget,
    list_capture_sources, resolve_capture_target, resolve_region_target,
};
