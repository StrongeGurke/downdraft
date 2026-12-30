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

/// A key from a password: PBKDF2 with SHA-256.
#[cfg(windows)]
pub fn derive(password: &[u8], salt: &[u8], iterations: u32) -> Option<[u8; 32]> {
    use windows_sys::Win32::Security::Cryptography::*;
    let mut key = [0; 32];
    // SAFETY: every pointer comes with the length of its slice.
    let status = unsafe {
        BCryptDeriveKeyPBKDF2(
            BCRYPT_HMAC_SHA256_ALG_HANDLE,
            password.as_ptr(),
            password.len().try_into().ok()?,
            salt.as_ptr(),
            salt.len().try_into().ok()?,
            iterations.into(),
            key.as_mut_ptr(),
            key.len() as u32,
            0,
        )
    };
    (status == 0).then_some(key)
}

/// AES-256-GCM by Windows. Encrypting fills `tag`; decrypting fails unless the
/// tag fits the data, the key and `context`.
#[cfg(windows)]
pub fn aes_gcm(
    key: &[u8; 32],
    nonce: &[u8; 12],
    context: &[u8],
    data: &[u8],
    tag: &mut [u8; 16],
    encrypt: bool,
) -> Option<Vec<u8>> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Security::Cryptography::*;
    let mut info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        // Nonce and context are only read, the interface has no const.
        pbNonce: nonce.as_ptr().cast_mut(),
        cbNonce: nonce.len() as u32,
        pbAuthData: context.as_ptr().cast_mut(),
        cbAuthData: context.len().try_into().ok()?,
        pbTag: tag.as_mut_ptr(),
        cbTag: tag.len() as u32,
        ..Default::default()
    };
    let length: u32 = data.len().try_into().ok()?;
    let mut out = vec![0; data.len()];
    let mut written = 0;
    let mut handle: BCRYPT_KEY_HANDLE = null_mut();
    // SAFETY: all buffers outlive the calls and are passed with their lengths,
    // the output is as long as the input, and the handle is destroyed once.
    unsafe {
        let made = BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, null_mut(), 0, key.as_ptr(), 32, 0);
        if made != 0 {
            return None;
        }
        let info = (&raw mut info).cast_const().cast();
        let call = if encrypt { BCryptEncrypt } else { BCryptDecrypt };
        let status = call(handle, data.as_ptr(), length, info, null_mut(), 0, out.as_mut_ptr(), length, &mut written, 0);
        BCryptDestroyKey(handle);
        (status == 0 && written == length).then_some(out)
    }
}

#[cfg(not(windows))]
pub fn derive(_: &[u8], _: &[u8], _: u32) -> Option<[u8; 32]> {
    None
}

#[cfg(not(windows))]
pub fn aes_gcm(_: &[u8; 32], _: &[u8; 12], _: &[u8], _: &[u8], _: &mut [u8; 16], _: bool) -> Option<Vec<u8>> {
    None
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
    fn matches_published_test_vectors() {
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        // RFC 7914, PBKDF2-HMAC-SHA-256.
        let key = derive(b"passwd", b"salt", 1).unwrap();
        assert_eq!(hex(&key), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc");
        // The AES-256-GCM case of the original proposal with one zero block.
        let (key, nonce, mut tag) = ([0; 32], [0; 12], [0; 16]);
        let sealed = aes_gcm(&key, &nonce, b"", &[0; 16], &mut tag, true).unwrap();
        assert_eq!(hex(&sealed), "cea7403d4d606b6e074ec5d3baf39d18");
        assert_eq!(hex(&tag), "d0d1c8a799996bf0265b98b5d48ab919");
        assert_eq!(aes_gcm(&key, &nonce, b"", &sealed, &mut tag, false).unwrap(), [0; 16]);
        assert!(aes_gcm(&key, &nonce, b"other", &sealed, &mut tag, false).is_none());
    }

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
