//! Diagnostic-only comparison with the custom caret object, not text selection.
use super::super::*;
use super::caret_worker::FocusKey;
use windows::Win32::{
    System::Variant::VARIANT,
    UI::{
        Accessibility::{AccessibleObjectFromWindow, IAccessible},
        WindowsAndMessaging::OBJID_CARET,
    },
};

pub(super) fn rectangle(key: FocusKey) -> Result<[i32; 4], i32> {
    if !key.still_current() {
        return Err(0x80004004u32 as i32);
    }
    unsafe {
        let hwnd = HWND(if key.focus != 0 {
            key.focus
        } else {
            key.window
        } as *mut _);
        let mut raw = std::ptr::null_mut();
        let outcome =
            AccessibleObjectFromWindow(hwnd, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw);
        // Own and release any interface returned, including failure paths.
        let object = if raw.is_null() {
            None
        } else {
            Some(IAccessible::from_raw(raw))
        };
        outcome.map_err(|error| error.code().0)?;
        let object = object.ok_or(0x80004003u32 as i32)?;
        let mut rect = [0i32; 4];
        object
            .accLocation(
                &mut rect[0],
                &mut rect[1],
                &mut rect[2],
                &mut rect[3],
                &VARIANT::from(0i32),
            )
            .map_err(|error| error.code().0)?;
        if !key.still_current() {
            return Err(0x80004004u32 as i32);
        }
        Ok(rect)
    }
}
