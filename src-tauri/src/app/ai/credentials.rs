use super::AiError;
use zeroize::Zeroizing;
pub const TARGET: &str = "Kelios/OpenRouter/APIKey/v1";
pub struct ApiKey(Zeroizing<String>);
impl ApiKey {
    pub fn new(value: String) -> Result<Self, AiError> {
        let secret = Zeroizing::new(value);
        if !(10..=512).contains(&secret.len()) || !secret.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(AiError::InvalidKey);
        }
        Ok(Self(secret))
    }
    pub(super) fn expose(&self) -> &str {
        &self.0
    }
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(self.0.as_bytes()))
    }
}
// Intentionally no Debug, Clone or Serialize implementation for API keys.

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use windows::{
        Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*},
        core::{HRESULT, PCWSTR, PWSTR},
    };
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }
    struct Credential(*mut CREDENTIALW);
    impl Drop for Credential {
        fn drop(&mut self) {
            unsafe {
                let credential = &*self.0;
                if !credential.CredentialBlob.is_null() && credential.CredentialBlobSize <= 2560 {
                    // OS-owned credential memory is writable and released by CredFree.
                    zeroize::Zeroize::zeroize(std::slice::from_raw_parts_mut(
                        credential.CredentialBlob,
                        credential.CredentialBlobSize as usize,
                    ));
                }
                CredFree(self.0.cast());
            }
        }
    }
    pub fn read(target: &str) -> Result<Option<ApiKey>, AiError> {
        let target = wide(target);
        let mut pointer = std::ptr::null_mut();
        match unsafe {
            CredReadW(
                PCWSTR(target.as_ptr()),
                CRED_TYPE_GENERIC,
                None,
                &mut pointer,
            )
        } {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0) => return Ok(None),
            Err(_) => return Err(AiError::SecureStore),
            Ok(()) => {}
        }
        if pointer.is_null() {
            return Err(AiError::SecureStore);
        }
        let guard = Credential(pointer);
        let credential = unsafe { &*guard.0 };
        if credential.CredentialBlobSize > 512
            || credential.CredentialBlobSize < 10
            || credential.CredentialBlob.is_null()
        {
            return Err(AiError::SecureStore);
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(
                credential.CredentialBlob,
                credential.CredentialBlobSize as usize,
            )
        };
        let value = std::str::from_utf8(bytes)
            .map_err(|_| AiError::SecureStore)?
            .to_owned();
        ApiKey::new(value)
            .map(Some)
            .map_err(|_| AiError::SecureStore)
    }
    pub fn write(target: &str, key: &ApiKey) -> Result<(), AiError> {
        let mut target = wide(target);
        let mut username = wide("OpenRouter");
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            UserName: PWSTR(username.as_mut_ptr()),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlobSize: key.expose().len() as u32,
            CredentialBlob: key.expose().as_ptr() as *mut u8,
            ..Default::default()
        };
        unsafe { CredWriteW(&credential, 0) }.map_err(|_| AiError::SecureStore)
    }
    pub fn remove(target: &str) -> Result<(), AiError> {
        let target = wide(target);
        match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(e) if e.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0) => Ok(()),
            Err(_) => Err(AiError::SecureStore),
        }
    }
}
#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    pub fn read(_: &str) -> Result<Option<ApiKey>, AiError> {
        Err(AiError::SecureStore)
    }
    pub fn write(_: &str, _: &ApiKey) -> Result<(), AiError> {
        Err(AiError::SecureStore)
    }
    pub fn remove(_: &str) -> Result<(), AiError> {
        Err(AiError::SecureStore)
    }
}
pub use platform::{read, remove, write};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_input_bounds_and_control_characters_are_rejected() {
        for value in [
            "short".to_owned(),
            "x".repeat(513),
            "x\nunsafe-header".into(),
            "x invalid-space".into(),
        ] {
            assert!(ApiKey::new(value).is_err());
        }
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_secure_store_roundtrip_uses_only_a_unique_test_target() {
        let target = format!("Kelios/Tests/{}", uuid::Uuid::new_v4());
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = remove(&self.0);
            }
        }
        let _cleanup = Cleanup(target.clone());
        let key = ApiKey::new("synthetic-test-key-not-a-credential".into()).unwrap();
        assert!(read(&target).unwrap().is_none());
        write(&target, &key).unwrap();
        assert_eq!(read(&target).unwrap().unwrap().expose(), key.expose());
        remove(&target).unwrap();
        assert!(read(&target).unwrap().is_none());
    }
}
