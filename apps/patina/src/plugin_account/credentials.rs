use super::Session;
use sha2::{Digest, Sha256};
use std::{path::Path, ptr};
use url::Url;
use windows::{
    Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*},
    core::{HSTRING, PWSTR},
};

const STORAGE_ERROR: &str = "Could not update plugin account credentials";

// Neither the profile path nor the email needs to be part of the visible target.
pub(super) fn target(root: &Path, origin: &Url) -> String {
    let hash = Sha256::new()
        .chain_update(origin.as_str())
        .chain_update([0])
        .chain_update(root.as_os_str().as_encoded_bytes())
        .finalize();
    format!("Patina.PluginAccount.{hash:x}")
}

pub(super) fn load(target: &str) -> Option<Session> {
    let mut raw = ptr::null_mut();
    unsafe {
        CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, None, &mut raw).ok()?;
        let entry = raw.as_ref()?;
        let session = if !entry.CredentialBlob.is_null()
            && entry.CredentialBlobSize <= CRED_MAX_CREDENTIAL_BLOB_SIZE
        {
            let bytes =
                std::slice::from_raw_parts(entry.CredentialBlob, entry.CredentialBlobSize as usize);
            Session::parse(bytes, None).ok()
        } else {
            None
        };
        CredFree(raw.cast());
        session
    }
}

pub(super) fn save(target: &str, session: &Session) -> Result<(), String> {
    write(target, encode(session)?)
}

pub(super) fn encode(session: &Session) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(session).map_err(|_| STORAGE_ERROR)?;
    if bytes.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Ok(bytes);
    }
    // Large collections may exceed the Windows credential limit. Keep the
    // identity for the next profile refresh and never cache a partial list.
    serde_json::to_vec(&serde_json::json!({
        "token": session.token, "email": session.profile.email,
        "sessionExpiresAt": session.profile.session_expires_at
    }))
    .map_err(|_| STORAGE_ERROR.into())
}

fn write(target: &str, mut blob: Vec<u8>) -> Result<(), String> {
    let mut name = target.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    if blob.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err(STORAGE_ERROR.into());
    }
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        ..Default::default()
    };
    unsafe { CredWriteW(&credential, 0) }.map_err(|_| STORAGE_ERROR.into())
}

pub(super) fn delete(target: &str) -> Result<(), String> {
    match unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, None) } {
        Ok(()) => Ok(()),
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
        // If Windows permits replacing but not deleting this entry, erase its
        // token and purchases. A JSON null cannot be read as a session.
        Err(_) => write(target, b"null".to_vec()),
    }
}
