//! macOS global zoom shortcuts using Quartz key-state polling.

use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context, Result};
use crossbeam_channel::Sender;

type CGEventRef = *const c_void;
const COMBINED_SESSION_STATE: i32 = 1;
const SHIFT_FLAG: u64 = 1 << 17;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
    fn CGEventCreate(source: *const c_void) -> CGEventRef;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: *const c_void);
}

#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub scale: f32,
    pub vk: u32,
    pub modifiers: u32,
}

// Hardware-independent macOS virtual key codes for F6, F7, and F8.
pub const M0_PRESETS: [Preset; 3] = [
    Preset {
        id: "f6",
        scale: 1.5,
        vk: 97,
        modifiers: 0,
    },
    Preset {
        id: "f7",
        scale: 2.5,
        vk: 98,
        modifiers: 0,
    },
    Preset {
        id: "shift_f8",
        scale: 4.0,
        vk: 100,
        modifiers: SHIFT_FLAG as u32,
    },
];

#[derive(Debug, Clone, Copy)]
pub struct HotkeyEvent {
    pub preset_index: usize,
}

pub struct HotkeyHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl HotkeyHandle {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn shift_pressed() -> bool {
    let event = unsafe { CGEventCreate(std::ptr::null()) };
    if event.is_null() {
        return false;
    }
    let pressed = unsafe { CGEventGetFlags(event) } & SHIFT_FLAG != 0;
    unsafe {
        CFRelease(event);
    }
    pressed
}

pub fn spawn_hotkey_thread(
    events_tx: Sender<HotkeyEvent>,
    stop: Arc<AtomicBool>,
) -> Result<HotkeyHandle> {
    let worker_stop = stop.clone();
    let join = thread::Builder::new()
        .name("kelios-hotkeys-macos".into())
        .spawn(move || {
            let mut previous = [false; 3];
            while !worker_stop.load(Ordering::Relaxed) {
                let shift = shift_pressed();
                for (index, preset) in M0_PRESETS.iter().enumerate() {
                    let down =
                        unsafe { CGEventSourceKeyState(COMBINED_SESSION_STATE, preset.vk as u16) }
                            && (preset.modifiers == 0 || shift);
                    if down && !previous[index] {
                        let _ = events_tx.try_send(HotkeyEvent {
                            preset_index: index,
                        });
                    }
                    previous[index] = down;
                }
                thread::sleep(Duration::from_millis(12));
            }
        })
        .context("failed to spawn macOS hotkey thread")?;
    Ok(HotkeyHandle {
        stop,
        join: Some(join),
    })
}
