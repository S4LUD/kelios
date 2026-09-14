use super::*;

/// First video stream index for the source reader.
pub(super) const FIRST_VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// Media-type-changed flag on read samples.
pub(super) const TYPE_CHANGED: u32 = MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32;

/// A selectable camera.
#[derive(Debug, Clone)]
pub struct CameraDevice {
    /// Stable symbolic-link ID for capture selection.
    pub id: String,
    /// Human label, e.g. "Logi C270 HD WebCam".
    pub name: String,
}

/// Lists video-capture devices. Never fails: enumeration problems yield an
/// empty vec and the UI falls back to camera-off.
pub fn list_cameras() -> Vec<CameraDevice> {
    // Queries need COM on this thread; harmless when already initialized.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    match enumerate() {
        Ok(devices) => devices,
        Err(err) => {
            warn!("camera enumeration unavailable: {err:#}");
            Vec::new()
        }
    }
}

pub(super) fn enumerate() -> Result<Vec<CameraDevice>> {
    unsafe {
        let mut attrs_opt: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs_opt, 1).context("MFCreateAttributes failed")?;
        let attrs = attrs_opt.context("no attribute store")?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .context("source-type filter failed")?;

        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut ptr, &mut count).context("MFEnumDeviceSources failed")?;
        if ptr.is_null() || count == 0 {
            return Ok(Vec::new());
        }
        let items = std::slice::from_raw_parts(ptr, count as usize);
        let mut out = Vec::new();
        for activate in items.iter().flatten() {
            let name = match get_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME) {
                Ok(n) => n,
                Err(_) => continue,
            };
            // The symbolic link is the stable open-by ID; fall back to the
            // friendly name when a driver omits it.
            let id = get_string(
                activate,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            )
            .unwrap_or_else(|_| name.clone());
            if !name.is_empty() {
                out.push(CameraDevice { id, name });
            }
            // NOTE: no ShutdownObject here — nothing was activated, and on
            // an activated source it would shut the source itself down.
        }
        CoTaskMemFree(Some(ptr as *const core::ffi::c_void));
        Ok(out)
    }
}

pub(super) fn get_string(activate: &IMFActivate, key: *const GUID) -> Result<String> {
    unsafe {
        let mut pwstr = PWSTR::null();
        let mut len = 0u32;
        activate
            .GetAllocatedString(key, &mut pwstr, &mut len)
            .context("string property missing")?;
        if pwstr.is_null() {
            bail!("null string property");
        }
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
        Ok(s)
    }
}
