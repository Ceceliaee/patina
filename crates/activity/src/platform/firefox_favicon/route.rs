//! Select a single configured route without probing the network. A bypass or
//! an indeterminate setting disables this optional request, never the proxy.
use crate::platform::windows::proxy::{system_proxy, SystemProxy};
use hyper::{http::uri::Authority, Uri};
use std::{ffi::OsString, net::IpAddr};

// Do not expose proxy configuration in diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Route {
    Direct,
    Tunnel(Uri),
    Socks5(Uri),
}

pub(super) async fn current(host: &str) -> Option<Route> {
    let system = tokio::task::spawn_blocking(system_proxy).await.ok()?;
    select(host, system, |name| std::env::var_os(name))
}

fn select(
    host: &str,
    system: SystemProxy,
    read: impl Fn(&str) -> Option<OsString>,
) -> Option<Route> {
    let host = host.to_ascii_lowercase();
    let mut route = match system {
        SystemProxy::Unavailable => return None,
        SystemProxy::Direct => Route::Direct,
        SystemProxy::Explicit { server, bypass } => {
            check_bypass(&host, &bypass)?;
            windows_route(&server)?
        }
    };
    // Environment variable names are case-insensitive on Windows.
    let env = |key: &str| read(key).unwrap_or_default().into_string().ok();
    check_bypass(&host, &env("NO_PROXY")?)?;
    for key in ["HTTPS_PROXY", "ALL_PROXY"] {
        let value = env(key)?;
        if !value.is_empty() {
            let proxy = endpoint(&value)?;
            if route != Route::Direct && route != proxy {
                return None;
            }
            route = proxy;
        }
    }
    // Neither variable alone identifies a usable proxy for an HTTPS request.
    let http = env("HTTP_PROXY")?;
    if !http.is_empty() {
        endpoint(&http)?;
        if route == Route::Direct {
            return None;
        }
    }
    let socks = env("SOCKS_PROXY")?;
    if !socks.is_empty() && (!matches!(route, Route::Socks5(_)) || route != endpoint(&socks)?) {
        return None;
    }
    Some(route)
}

fn windows_route(server: &str) -> Option<Route> {
    let server = server.trim().strip_suffix(';').unwrap_or(server.trim());
    if !server.contains('=') {
        return endpoint(server);
    }
    let mut https = None;
    for part in server.split(';') {
        let (protocol, address) = part.split_once('=')?;
        let proxy = endpoint(address)?;
        match protocol.trim().to_ascii_lowercase().as_str() {
            "https" if https.is_none() => https = Some(proxy),
            // Windows can list independent HTTP, FTP and legacy SOCKS entries.
            // A bare socks= endpoint does not imply SOCKS5.
            "http" | "ftp" | "socks" => {}
            _ => return None,
        }
    }
    https
}

fn endpoint(value: &str) -> Option<Route> {
    let value = value.trim();
    let (scheme, address) = match value.split_once("://") {
        Some(("", _)) => return None,
        Some(pair) => pair,
        None => ("", value),
    };
    let scheme = scheme.to_ascii_lowercase();
    let (protocol, default_port) = match scheme.as_str() {
        "http" => ("http", Some(80)),
        "https" => ("https", Some(443)),
        "" | "socks5" => ("http", None),
        _ => return None,
    };
    let address = address.strip_suffix('/').unwrap_or(address);
    if address.contains(['@', '%', ';', '=']) {
        return None;
    }
    let authority = address.parse::<Authority>().ok()?;
    let name = authority.host();
    let port = if address == name {
        default_port?
    } else {
        authority.port_u16()?
    };
    if port == 0 {
        return None;
    }
    let host = url::Host::parse(name).ok()?;
    if let url::Host::Domain(dns) = &host {
        if dns.len() > 253
            || dns.split('.').any(|part| {
                part.is_empty()
                    || part.len() > 63
                    || part.starts_with('-')
                    || part.ends_with('-')
                    || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
    }
    let uri = format!("{protocol}://{host}:{port}/").parse().ok()?;
    Some(if scheme == "socks5" {
        Route::Socks5(uri)
    } else {
        Route::Tunnel(uri)
    })
}

fn check_bypass(host: &str, list: &str) -> Option<()> {
    for rule in list
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let rule = rule.to_ascii_lowercase();
        if rule == "<local>" && host.contains('.') {
            continue;
        }
        // The caller admits only DNS names. Literal IP and CIDR rules cannot
        // match this hostname. No DNS lookup is needed to select a route.
        if rule.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() {
            continue;
        }
        if let Some((ip, bits)) = rule.split_once('/') {
            let max = if ip.parse::<IpAddr>().ok()?.is_ipv4() {
                32
            } else {
                128
            };
            if bits.parse::<u8>().ok()? > max {
                return None;
            }
            continue;
        }
        let pattern = match rule.rsplit_once(':') {
            Some((value, port)) => match port.parse::<u16>().ok()? {
                443 => value,
                0 => return None,
                _ => continue,
            },
            None => &rule,
        };
        let domain = pattern.trim_end_matches('.').trim_start_matches('.');
        if domain.is_empty()
            || !domain
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_*".contains(&b))
        {
            return None;
        }
        let matched = if let Some(suffix) = domain.strip_prefix('*') {
            suffix.contains('*') || host.ends_with(suffix)
        } else if let Some(prefix) = domain.strip_suffix('*') {
            prefix.contains('*') || host.starts_with(prefix)
        } else {
            domain.contains('*')
                || host == domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        };
        if matched {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manual(server: &str, bypass: &str) -> SystemProxy {
        SystemProxy::Explicit {
            server: server.into(),
            bypass: bypass.into(),
        }
    }

    fn choose(system: SystemProxy, vars: &[(&str, &str)]) -> Option<Route> {
        select("news.example.com", system, |key| {
            vars.iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| OsString::from(value))
        })
    }

    #[test]
    fn only_confirmed_unconfigured_systems_are_direct() {
        assert!(choose(SystemProxy::Direct, &[]) == Some(Route::Direct));
        assert!(choose(SystemProxy::Unavailable, &[]).is_none());
        assert!(choose(SystemProxy::Unavailable, &[("HTTPS_PROXY", "proxy:8080")]).is_none());
        for name in ["HTTP_PROXY", "SOCKS_PROXY"] {
            assert!(choose(SystemProxy::Direct, &[(name, "proxy:8080")]).is_none());
        }
        assert!(choose(manual("http=proxy:8080", ""), &[]).is_none());
        assert!(choose(manual("socks=localhost:1080", ""), &[]).is_none());
    }

    #[test]
    fn https_mapping_preserves_proxy_transport_and_ipv6() {
        for (raw, expected) in [
            ("127.0.0.1:8080", "http://127.0.0.1:8080/"),
            ("[::1]:8080", "http://[::1]:8080/"),
            (
                "http=other:80; HTTPS = proxy.example:9000;ftp=ftp:80;",
                "http://proxy.example:9000/",
            ),
            ("https=https://[::1]:4443/", "https://[::1]:4443/"),
            ("https://proxy.example", "https://proxy.example:443/"),
        ] {
            assert!(choose(manual(raw, ""), &[]) == Some(Route::Tunnel(expected.parse().unwrap())));
        }
        let socks = Route::Socks5("http://[::1]:1080/".parse().unwrap());
        let explicit = "socks5://[::1]:1080";
        assert!(choose(manual(explicit, ""), &[]) == Some(socks.clone()));
        assert!(choose(SystemProxy::Direct, &[("ALL_PROXY", explicit)]) == Some(socks));
    }

    #[test]
    fn conflicting_or_unusable_routes_disable_the_request() {
        let https = ("HTTPS_PROXY", "http://proxy:8080");
        let expected = Some(Route::Tunnel("http://proxy:8080/".parse().unwrap()));
        assert!(choose(SystemProxy::Direct, &[https]) == expected);
        assert!(
            choose(
                manual("PROXY:8080", ""),
                &[https, ("ALL_PROXY", "proxy:8080")]
            ) == expected
        );
        assert!(choose(manual("other:8080", ""), &[https]).is_none());
        assert!(choose(SystemProxy::Direct, &[https, ("ALL_PROXY", "other:8080")]).is_none());
        for raw in [
            " ",
            "proxy",
            "proxy:0",
            "proxy:65536",
            "http://user:pass@proxy:8080",
            "socks5h://proxy:1080",
            "socks://proxy:1080",
            "socks5://user@proxy:1080",
            "http://proxy:80/extra",
            "https://proxy?query",
            "://proxy:8080",
            "first:80;second:80",
            "https=first:8080;https=second:8080",
            "unknown=proxy:8080",
        ] {
            assert!(choose(manual(raw, ""), &[]).is_none());
            assert!(choose(SystemProxy::Direct, &[("HTTPS_PROXY", raw)]).is_none());
        }
    }

    #[test]
    fn explicit_bypass_skips_instead_of_connecting_directly() {
        for rule in [
            "*",
            "*.example.com",
            ".example.com",
            "EXAMPLE.com",
            "news.example.com:443",
            "<local>;localhost;127.*;*.EXAMPLE.com",
            "localhost,example.com",
        ] {
            assert!(choose(manual("proxy:8080", rule), &[]).is_none());
            assert!(choose(SystemProxy::Direct, &[("NO_PROXY", rule)]).is_none());
            assert!(choose(
                SystemProxy::Direct,
                &[("ALL_PROXY", "proxy:8080"), ("NO_PROXY", rule)]
            )
            .is_none());
        }
        let bypass =
            "<local>;localhost;127.*;10.0.0.0/8;[::1];*.other.com;ample.com;news.example.com:80";
        assert!(matches!(
            choose(manual("proxy:8080", bypass), &[]),
            Some(Route::Tunnel(_))
        ));
    }
}
