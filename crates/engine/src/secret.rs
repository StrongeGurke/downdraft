//! Protects credentials and cookies at rest with the Windows account (DPAPI).

use crate::model::Secrets;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{de::DeserializeOwned, Serialize};

/// Keys, passwords and tokens that belong to settings, by name.
pub type Vault = std::collections::BTreeMap<String, String>;

pub fn seal(secrets: &Secrets) -> Option<String> {
    if secrets.is_empty() {
        return None;
    }
    seal_value(secrets)
}

pub fn seal_value<T: Serialize>(value: &T) -> Option<String> {
    let plain = serde_json::to_vec(value).ok()?;
    protect(&plain, true).map(|b| STANDARD.encode(b))
}

pub fn open<T: DeserializeOwned>(sealed: &str) -> Option<T> {
    let plain = protect(&STANDARD.decode(sealed).ok()?, false)?;
    serde_json::from_slice(&plain).ok()
}

#[cfg(windows)]
fn protect(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().ok()?, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: `input` outlives the call and is only read. On success the system
    // returns a buffer of `cbData` bytes that is copied and then freed once.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 {
            return None;
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(bytes)
    }
}

/// Without a system key store secrets are kept in memory only.
#[cfg(not(windows))]
fn protect(_: &[u8], _: bool) -> Option<Vec<u8>> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn round_trip_hides_plaintext() {
        let s = Secrets { password: "hunter2".into(), ..Default::default() };
        let sealed = seal(&s).unwrap();
        assert!(!sealed.contains("hunter2") && !sealed.contains(&STANDARD.encode("hunter2")));
        assert_eq!(open::<Secrets>(&sealed).unwrap().password, "hunter2");
        assert!(seal(&Secrets::default()).is_none());
        assert!(open::<Secrets>("AAAA").is_none());
    }
}
