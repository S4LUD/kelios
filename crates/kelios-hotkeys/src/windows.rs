//! Windows global-hotkey backend.
//!
//! M0 scope: hardcoded toggle-mode presets registered via `RegisterHotKey`
//! on a dedicated thread that pumps messages. Stop is signalled with
//! `WM_QUIT` posted to the hotkey thread.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context, Result};
use crossbeam_channel::Sender;
use tracing::info;

use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            HOT_KEY_MODIFIERS, MOD_NOREPEAT, MOD_SHIFT, VK_F6, VK_F7, VK_F8,
        },
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::{GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT},
    },
};

/// A zoom preset bound to a global key combo.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub scale: f32,
    /// Win32 virtual-key code.
    pub vk: u32,
    /// Win32 hotkey modifiers (MOD_SHIFT etc.), 0 for none.
    pub modifiers: u32,
}

/// The hardcoded M0 presets (plan §3.4 example mapping).
pub const M0_PRESETS: [Preset; 3] = [
    Preset {
        id: "f6",
        scale: 1.5,
        vk: VK_F6.0 as u32,
        modifiers: 0,
    },
    Preset {
        id: "f7",
        scale: 2.5,
        vk: VK_F7.0 as u32,
        modifiers: 0,
    },
    Preset {
        id: "shift_f8",
        scale: 4.0,
        vk: VK_F8.0 as u32,
        modifiers: MOD_SHIFT.0,
    },
];

/// Emitted when a preset combo is pressed.
#[derive(Debug, Clone, Copy)]
pub struct HotkeyEvent {
    /// Index into `M0_PRESETS`.
    pub preset_index: usize,
}

/// Handle to the running hotkey thread.
pub struct HotkeyHandle {
    thread_id: u32,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl HotkeyHandle {
    /// Stops the thread (posts WM_QUIT) and joins it.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        unsafe {
            // GetMessageW returns 0 on WM_QUIT, ending the pump loop.
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Registers the M0 presets and spawns the message-pump thread.
pub fn spawn_hotkey_thread(
    events_tx: Sender<HotkeyEvent>,
    stop: Arc<AtomicBool>,
) -> Result<HotkeyHandle> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32>>();
    let thread_stop = stop.clone();
    let join = thread::Builder::new()
        .name("kelios-hotkeys".into())
        .spawn(move || {
            // Register first, report readiness, and only then pump messages.
            // (Readiness must be signalled before the blocking pump — the
            // pump only exits on WM_QUIT.)
            if let Err(err) = register_all(&M0_PRESETS) {
                let _ = ready_tx.send(Err(err));
                return;
            }
            let thread_id = unsafe { GetCurrentThreadId() };
            let _ = ready_tx.send(Ok(thread_id));
            pump_hotkeys(&M0_PRESETS, events_tx, thread_stop);
        })
        .context("failed to spawn hotkey thread")?;

    let thread_id = ready_rx
        .recv_timeout(Duration::from_secs(5))
        .context("hotkey thread did not start within 5s")?
        .context("hotkey registration failed")?;

    Ok(HotkeyHandle {
        thread_id,
        stop,
        join: Some(join),
    })
}

fn register_all(presets: &[Preset]) -> Result<()> {
    // Register thread-scoped hotkeys: with a NULL hwnd, WM_HOTKEY is posted
    // to this thread's message queue.
    for (index, preset) in presets.iter().enumerate() {
        let modifiers = HOT_KEY_MODIFIERS(preset.modifiers | MOD_NOREPEAT.0);
        unsafe { RegisterHotKey(None, index as i32, modifiers, preset.vk) }
            .with_context(|| format!("RegisterHotKey failed for preset {}", preset.id))?;
        info!(
            "hotkey registered: preset {} ({}) → {:.2}x",
            index, preset.id, preset.scale
        );
    }
    Ok(())
}

fn pump_hotkeys(presets: &[Preset], events_tx: Sender<HotkeyEvent>, stop: Arc<AtomicBool>) {
    let mut msg = MSG::default();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            // 0 = WM_QUIT, -1 = error — both end the pump.
            break;
        }
        if msg.message == WM_HOTKEY {
            let index = msg.wParam.0 as usize;
            if index < presets.len() {
                let _ = events_tx.send(HotkeyEvent {
                    preset_index: index,
                });
            }
        }
    }

    for (index, _) in presets.iter().enumerate() {
        unsafe {
            let _ = UnregisterHotKey(None, index as i32);
        }
    }
    info!("hotkey thread stopped");
}
