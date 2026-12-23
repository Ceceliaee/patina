//! Read static proxy settings without fetching a PAC script or probing WPAD.
use windows::{
    core::{Owned, PWSTR},
    Win32::{
        Foundation::HGLOBAL,
        Networking::WinHttp::{
            WinHttpGetDefaultProxyConfiguration, WinHttpGetIEProxyConfigForCurrentUser,
            WINHTTP_ACCESS_TYPE, WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
            WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO,
        },
    },
};

// Raw settings can contain credentials. Do not derive Debug or log the values.
#[derive(PartialEq, Eq)]
pub enum SystemProxy {
    Direct,
    Explicit { server: String, bypass: String },
    Unavailable,
}

/// The caller must select the HTTPS entry and check the destination against
/// the bypass list. Unsupported or bypassed entries never authorize direct I/O.
pub fn system_proxy() -> SystemProxy {
    let mut user = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    let mut machine = WINHTTP_PROXY_INFO::default();
    // SAFETY: the outputs live through both calls. Each successful call gives
    // us separate, null-terminated strings owned by the caller. HGLOBAL's
    // Free implementation calls GlobalFree, including on early returns.
    unsafe {
        if WinHttpGetIEProxyConfigForCurrentUser(&mut user).is_err() {
            return SystemProxy::Unavailable;
        }
        let _user_strings = [user.lpszAutoConfigUrl, user.lpszProxy, user.lpszProxyBypass]
            .map(|p| Owned::new(HGLOBAL(p.0.cast())));
        if WinHttpGetDefaultProxyConfiguration(&mut machine).is_err() {
            return SystemProxy::Unavailable;
        }
        let _machine_strings =
            [machine.lpszProxy, machine.lpszProxyBypass].map(|p| Owned::new(HGLOBAL(p.0.cast())));
        select_proxy(
            user.fAutoDetect.as_bool(),
            !user.lpszAutoConfigUrl.is_null(),
            read_static(user.lpszProxy, user.lpszProxyBypass),
            machine.dwAccessType,
            read_static(machine.lpszProxy, machine.lpszProxyBypass),
        )
    }
}

// SAFETY: non-null pointers must be readable through their UTF-16 terminator.
unsafe fn read_static(server: PWSTR, bypass: PWSTR) -> SystemProxy {
    if server.is_null() {
        return if bypass.is_null() {
            SystemProxy::Direct
        } else {
            SystemProxy::Unavailable
        };
    }
    let Ok(server) = (unsafe { server.to_string() }) else {
        return SystemProxy::Unavailable;
    };
    if server.trim().is_empty() {
        return SystemProxy::Unavailable;
    }
    let bypass = if bypass.is_null() {
        String::new()
    } else if let Ok(value) = unsafe { bypass.to_string() } {
        value
    } else {
        return SystemProxy::Unavailable;
    };
    SystemProxy::Explicit { server, bypass }
}

fn select_proxy(
    auto_detect: bool,
    has_script: bool,
    user: SystemProxy,
    access: WINHTTP_ACCESS_TYPE,
    machine: SystemProxy,
) -> SystemProxy {
    use SystemProxy::*;
    if has_script
        || !matches!(
            (access, &machine),
            (WINHTTP_ACCESS_TYPE_NO_PROXY, Direct)
                | (WINHTTP_ACCESS_TYPE_NAMED_PROXY, Explicit { .. })
        )
    {
        return Unavailable;
    }
    // Automatic detection is often enabled alongside a manual proxy. Only
    // the explicit route is usable then. Conflicting overrides are ambiguous.
    match (user, machine) {
        (Direct, Direct) if !auto_detect => Direct,
        (proxy @ Explicit { .. }, Direct) | (Direct, proxy @ Explicit { .. }) => proxy,
        (user @ Explicit { .. }, machine) if user == machine => user,
        _ => Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::{SystemProxy::*, *};
    use windows::Win32::Networking::WinHttp::WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;

    fn manual() -> SystemProxy {
        Explicit {
            server: "http=first.test:80;https=second.test:8080".into(),
            bypass: "<local>;*.internal.test".into(),
        }
    }

    #[test]
    fn only_confirmed_absence_allows_direct() {
        let none = WINHTTP_ACCESS_TYPE_NO_PROXY;
        assert!(select_proxy(false, false, Direct, none, Direct) == Direct);
        assert!(select_proxy(true, false, Direct, none, Direct) == Unavailable);
        assert!(select_proxy(false, true, manual(), none, Direct) == Unavailable);
        assert!(select_proxy(false, false, Unavailable, none, Direct) == Unavailable);
        assert!(select_proxy(false, false, Direct, none, manual()) == Unavailable);
        for access in [
            WINHTTP_ACCESS_TYPE_NAMED_PROXY,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            Default::default(),
        ] {
            assert!(select_proxy(false, false, manual(), access, Direct) == Unavailable);
        }
    }

    #[test]
    fn manual_settings_win_over_detection_but_conflicts_stop_the_request() {
        let named = WINHTTP_ACCESS_TYPE_NAMED_PROXY;
        for detect in [false, true] {
            assert!(
                select_proxy(
                    detect,
                    false,
                    manual(),
                    WINHTTP_ACCESS_TYPE_NO_PROXY,
                    Direct
                ) == manual()
            );
            assert!(select_proxy(detect, false, Direct, named, manual()) == manual());
            assert!(select_proxy(detect, false, manual(), named, manual()) == manual());
        }
        for conflicting in [
            Explicit {
                server: "other.test:8080".into(),
                bypass: "<local>;*.internal.test".into(),
            },
            Explicit {
                server: "http=first.test:80;https=second.test:8080".into(),
                bypass: String::new(),
            },
        ] {
            assert!(select_proxy(false, false, conflicting, named, manual()) == Unavailable);
        }
    }

    #[test]
    fn static_fields_are_copied_losslessly_or_rejected() {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut server = wide("http=first.test:80;https=second.test:8080");
        let mut bypass = wide("<local>;*.internal.test");
        let mut empty = wide(" ");
        let mut invalid = [0xd800_u16, 0];
        let server = PWSTR(server.as_mut_ptr());
        let bypass = PWSTR(bypass.as_mut_ptr());
        let invalid = PWSTR(invalid.as_mut_ptr());
        // SAFETY: all synthetic buffers remain live and null-terminated.
        unsafe {
            assert!(read_static(server, bypass) == manual());
            assert!(read_static(PWSTR::null(), PWSTR::null()) == Direct);
            assert!(read_static(PWSTR::null(), bypass) == Unavailable);
            assert!(read_static(PWSTR(empty.as_mut_ptr()), bypass) == Unavailable);
            assert!(read_static(invalid, bypass) == Unavailable);
            assert!(read_static(server, invalid) == Unavailable);
            assert!(
                matches!(read_static(server, PWSTR::null()), Explicit { bypass, .. } if bypass.is_empty())
            );
        }
    }
}
