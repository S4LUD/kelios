// Dedicated credential namespace; no settings/localStorage/plaintext fallback.
use zeroize::Zeroizing;
#[cfg(windows)]
pub fn read(target: &str) -> Result<Option<Zeroizing<Vec<u8>>>, &'static str> {
    use windows::{
        core::{HRESULT, PCWSTR},
        Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*},
    };
    let target: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut ptr = std::ptr::null_mut();
    match unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut ptr) } {
        Err(e) if e.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0) => return Ok(None),
        Err(_) => return Err("secure_store"),
        Ok(()) => {}
    }
    if ptr.is_null() {
        return Err("secure_store");
    }
    let c = unsafe { &*ptr };
    let bytes = if c.CredentialBlobSize > 0
        && c.CredentialBlobSize <= 2560
        && !c.CredentialBlob.is_null()
    {
        Some(Zeroizing::new(
            unsafe { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize) }
                .to_vec(),
        ))
    } else {
        None
    };
    if c.CredentialBlobSize <= 2560 && !c.CredentialBlob.is_null() {
        unsafe {
            zeroize::Zeroize::zeroize(std::slice::from_raw_parts_mut(
                c.CredentialBlob,
                c.CredentialBlobSize as usize,
            ));
        }
    }
    unsafe {
        CredFree(ptr.cast());
    }
    bytes.map(Some).ok_or("secure_store")
}
#[cfg(windows)]
pub fn write(target: &str, bytes: &[u8]) -> Result<(), &'static str> {
    use windows::{core::PWSTR, Win32::Security::Credentials::*};
    if bytes.is_empty() || bytes.len() > 2560 {
        return Err("secure_store");
    }
    let mut target: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut user: Vec<u16> = "Kelios feedback identity".encode_utf16().chain(Some(0)).collect();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        UserName: PWSTR(user.as_mut_ptr()),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_ptr() as *mut u8,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }.map_err(|_| "secure_store")
}
#[cfg(not(windows))]
pub fn read(_: &str) -> Result<Option<Zeroizing<Vec<u8>>>, &'static str> {
    Err("secure_store")
}
#[cfg(not(windows))]
pub fn write(_: &str, _: &[u8]) -> Result<(), &'static str> {
    Err("secure_store")
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn atomic_credential_roundtrip_uses_isolated_target() {
        use windows::{core::PCWSTR, Win32::Security::Credentials::*};
        struct Cleanup(Vec<u16>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = unsafe { CredDeleteW(PCWSTR(self.0.as_ptr()), CRED_TYPE_GENERIC, None) };
            }
        }
        let target = format!("Kelios/Tests/FeedbackIdentity/{}", uuid::Uuid::new_v4());
        let _cleanup = Cleanup(target.encode_utf16().chain(Some(0)).collect());
        assert!(read(&target).unwrap().is_none());
        write(&target, b"synthetic protected state").unwrap();
        assert_eq!(
            &**read(&target).unwrap().unwrap(),
            b"synthetic protected state"
        );
        write(&target, b"replacement").unwrap();
        assert_eq!(&**read(&target).unwrap().unwrap(), b"replacement");
        assert!(write(&target, &[0; 2561]).is_err());
    }
}
