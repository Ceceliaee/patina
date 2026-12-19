use std::{
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};
use url::Url;
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

// An account may own all 256 catalog entries, with IDs up to 80 bytes each.
const MAX_BODY: usize = 24 * 1024;
const DEADLINE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy)]
pub(super) enum Operation<'a> {
    Exchange { verifier: &'a str, code: &'a str },
    SendCode(&'a str),
    Login { email: &'a str, code: &'a str },
    BrowserTicket(&'a str),
    Me(&'a str),
    Logout(&'a str),
}

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> windows::core::Result<Self> {
        if raw.is_null() {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

pub(super) fn send(origin: &Url, operation: Operation<'_>) -> Result<(u32, Vec<u8>), String> {
    let mut headers = String::from("Accept: application/json\r\n");
    let mut body = Vec::new();
    let (method, path) = match operation {
        Operation::Exchange { .. } | Operation::SendCode(_) | Operation::Login { .. } => {
            headers.push_str("Content-Type: application/json\r\n");
            let (path, payload) = match operation {
                Operation::Exchange { verifier, code } => (
                    w!("/v1/desktop/exchange"),
                    serde_json::json!({ "verifier": verifier, "code": code }),
                ),
                Operation::SendCode(email) => (
                    w!("/v1/desktop/code"),
                    serde_json::json!({ "email": email }),
                ),
                Operation::Login { email, code } => (
                    w!("/v1/desktop/login"),
                    serde_json::json!({ "email": email, "code": code }),
                ),
                _ => unreachable!(),
            };
            body = serde_json::to_vec(&payload).map_err(|_| "Could not encode account request")?;
            (w!("POST"), path)
        }
        Operation::Me(token) | Operation::Logout(token) | Operation::BrowserTicket(token) => {
            headers.push_str("Authorization: Bearer ");
            headers.push_str(token);
            headers.push_str("\r\n");
            match operation {
                Operation::Me(_) => (w!("GET"), w!("/v1/me")),
                Operation::BrowserTicket(_) => (w!("POST"), w!("/v1/desktop/browser-ticket")),
                _ => (w!("POST"), w!("/v1/logout")),
            }
        }
    };
    let (access, flags) = match origin.scheme() {
        "https" => (WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE),
        #[cfg(all(debug_assertions, not(feature = "distribution")))]
        "http" if super::debug_loopback(origin) => {
            (WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_OPEN_REQUEST_FLAGS(0))
        }
        _ => return Err("Invalid plugin account origin".into()),
    };
    let host = HSTRING::from(origin.host_str().ok_or("Missing plugin account host")?);
    let port = origin
        .port_or_known_default()
        .ok_or("Missing plugin account port")?;
    let headers: Vec<_> = headers.encode_utf16().collect();
    let started = Instant::now();
    let run = || -> windows::core::Result<(u32, Vec<u8>)> {
        // All calls are synchronous; the handles, header and POST buffers live
        // through WinHttpReceiveResponse and every response read.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("Patina Plugins/1"),
                access,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 3000, 4000, 4000, 5000)?;
            let connection = Handle::new(WinHttpConnect(session.0, &host, port, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                method,
                path,
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                flags,
            ))?;
            for (option, value) in [
                (
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
                ),
                (
                    WINHTTP_OPTION_DISABLE_FEATURE,
                    WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
                ),
                (WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, 16 * 1024),
                (WINHTTP_OPTION_CONNECT_RETRIES, 1),
            ] {
                WinHttpSetOption(Some(request.0), option, Some(&value.to_ne_bytes()))?;
            }
            let count = body.len() as u32;
            WinHttpSendRequest(
                request.0,
                Some(&headers),
                (!body.is_empty()).then_some(body.as_ptr().cast()),
                count,
                count,
                0,
            )?;
            WinHttpReceiveResponse(request.0, ptr::null_mut())?;
            let mut status = 0u32;
            let mut len = 4u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut len,
                ptr::null_mut(),
            )?;
            let mut result = Vec::new();
            if status == 200 {
                let mut bytes = [0; 2048];
                loop {
                    let mut read = 0;
                    WinHttpReadData(
                        request.0,
                        bytes.as_mut_ptr().cast(),
                        bytes.len() as u32,
                        &mut read,
                    )?;
                    if result.len() + read as usize > MAX_BODY || started.elapsed() > DEADLINE {
                        return Err(windows::core::Error::from(std::io::Error::other(
                            "Account response exceeded limits",
                        )));
                    }
                    if read == 0 {
                        break;
                    }
                    result.extend_from_slice(&bytes[..read as usize]);
                }
            }
            Ok((status, result))
        }
    };
    run().map_err(|_| "Plugin account service is unavailable".into())
}
