//! Windows Credential Manager storage mirroring macOS `KeychainStore.swift`.
//!
//! Stores provider API keys and tokens securely per-user inside Windows Credential
//! Manager (`CRED_TYPE_GENERIC`), never writing plaintext secrets to `settings.json`
//! or diagnostic logs.

const TARGET_PREFIX: &str = "app.afterglow.windows.credentials/";

/// Supported provider credential accounts (mirrors `KeychainStore.Account`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialAccount {
    MusixmatchApiKey,
    CiderAppToken,
}

impl CredentialAccount {
    pub fn raw_value(self) -> &'static str {
        match self {
            Self::MusixmatchApiKey => "musixmatch.apiKey",
            Self::CiderAppToken => "cider.appToken",
        }
    }

    pub fn from_raw(value: &str) -> Option<Self> {
        match value.trim() {
            "musixmatch.apiKey" => Some(Self::MusixmatchApiKey),
            "cider.appToken" => Some(Self::CiderAppToken),
            _ => None,
        }
    }

    pub fn target_name(self) -> String {
        format!("{TARGET_PREFIX}{}", self.raw_value())
    }
}

pub fn read_credential(account: CredentialAccount) -> Option<String> {
    read_named_credential(&account.target_name())
}

pub fn write_credential(account: CredentialAccount, value: &str) -> Result<(), String> {
    write_named_credential(&account.target_name(), value)
}

pub fn delete_credential(account: CredentialAccount) -> Result<(), String> {
    delete_named_credential(&account.target_name())
}

#[cfg(target_os = "windows")]
pub fn read_named_credential(target: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };

    let wide = to_wide_null(target);
    let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 || cred_ptr.is_null() {
        return None;
    }

    let result = unsafe {
        let cred = &*cred_ptr;
        if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
            None
        } else {
            let slice =
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            String::from_utf8(slice.to_vec())
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        }
    };
    unsafe {
        CredFree(cred_ptr as *const _);
    }
    result
}

#[cfg(not(target_os = "windows"))]
pub fn read_named_credential(_target: &str) -> Option<String> {
    None
}

#[cfg(target_os = "windows")]
pub fn write_named_credential(target: &str, value: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    let trimmed = value.trim();
    if trimmed.is_empty() {
        return delete_named_credential(target);
    }

    let mut target_w = to_wide_null(target);
    let mut blob = trimmed.as_bytes().to_vec();
    let mut user_w = to_wide_null("Afterglow");

    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: target_w.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: unsafe { std::mem::zeroed() },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: user_w.as_mut_ptr(),
    };

    let ok = unsafe { CredWriteW(&cred, 0) };
    // Zero sensitive bytes after handing them to Windows Credential Manager.
    for b in &mut blob {
        *b = 0;
    }
    if ok == 0 {
        let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        return Err(format!("CredWriteW failed with Win32 error {code}"));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn write_named_credential(_target: &str, _value: &str) -> Result<(), String> {
    Err("Windows Credential Manager is only available on Windows".to_string())
}

#[cfg(target_os = "windows")]
pub fn delete_named_credential(target: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};

    let wide = to_wide_null(target);
    let ok = unsafe { CredDeleteW(wide.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code != ERROR_NOT_FOUND {
            return Err(format!("CredDeleteW failed with Win32 error {code}"));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn delete_named_credential(_target: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_account_round_trip_names() {
        assert_eq!(
            CredentialAccount::from_raw("musixmatch.apiKey"),
            Some(CredentialAccount::MusixmatchApiKey)
        );
        assert_eq!(
            CredentialAccount::from_raw("cider.appToken"),
            Some(CredentialAccount::CiderAppToken)
        );
        assert_eq!(CredentialAccount::from_raw("unknown"), None);
        assert_eq!(
            CredentialAccount::MusixmatchApiKey.target_name(),
            "app.afterglow.windows.credentials/musixmatch.apiKey"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn credential_manager_write_read_delete_round_trip() {
        let target = format!(
            "app.afterglow.windows.credentials/selftest.{}",
            std::process::id()
        );
        let secret = "stage9-ephemeral-test-value";
        write_named_credential(&target, secret).expect("CredWriteW should succeed");
        assert_eq!(read_named_credential(&target).as_deref(), Some(secret));
        // Overwrite with whitespace-only deletes the entry (matches KeychainStore.swift).
        write_named_credential(&target, "   ").expect("Empty write should delete");
        assert_eq!(read_named_credential(&target), None);
        // Deleting missing entry is idempotent.
        delete_named_credential(&target).expect("Idempotent delete should succeed");
    }
}
