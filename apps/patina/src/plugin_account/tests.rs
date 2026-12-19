use super::*;
use serde_json::json;

fn fixture(state: State) -> Account {
    Account {
        origin: parse_origin("https://plugins.example.org"),
        target: String::new(),
        state,
        actions: async_channel::unbounded().0,
        return_link: None,
    }
}

#[test]
fn only_an_exact_origin_can_receive_a_device_session() {
    assert!(parse_origin("https://plugins.example.org/").is_some());
    for value in [
        "https://login@plugins.example.org",
        "https://@plugins.example.org",
        "https://plugins.example.org/path",
        "https://plugins.example.org/path/..",
        "https://plugins.example.org//",
        "https://plugins.example.org?query",
        "https://plugins.example.org#link=abc",
        "https://plugins.example.org\n",
        "https://plugins.example.org:0",
    ] {
        assert!(parse_origin(value).is_none());
    }
    let mut disabled = fixture(State::SignedOut);
    disabled.origin = None;
    assert!(!disabled.status().configured);
    assert!(disabled.launch().is_err());
    assert!(disabled.refresh().is_err());
    assert!(disabled.logout().is_err());
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
#[test]
fn development_defaults_to_the_account_center_and_signed_out_refresh_stays_local() {
    let mut account = fixture(State::SignedOut);
    account.origin = debug_origin(None, None);
    let center = "https://patina.ceceliaee.com";
    assert_eq!(account.origin, parse_origin(center));
    assert_eq!(debug_origin(None, Some(center.as_ref())), account.origin);
    assert!(account.status().configured);
    let status = account
        .refresh_with(|_, _| panic!("signed-out refresh must stay local"))
        .unwrap();
    assert!(status.email.is_none() && !status.pending);
    let flow = Registration::new().unwrap();
    let link = flow.link(account.origin().unwrap(), 55555);
    assert!(
        link.as_str()
            .starts_with(&format!("{center}/register#register="))
    );
    let landing = account.registration_landing().unwrap();
    assert!(
        landing
            .as_str()
            .starts_with(&format!("{center}/account#registered"))
    );
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
#[test]
fn empty_or_invalid_configuration_does_not_fall_back_to_the_account_center() {
    assert!(debug_origin(None, Some("".as_ref())).is_none());
    assert!(debug_origin(Some(""), None).is_none());
    assert!(debug_origin(Some(""), Some("http://127.0.0.1:8787".as_ref())).is_none());
    assert!(debug_origin(Some("bad config"), None).is_none());
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
#[test]
fn runtime_cannot_replace_the_compiled_sandbox_with_another_remote_service() {
    let remote = "https://plugins.example.org";
    let local = "http://127.0.0.1:8787";
    assert_eq!(debug_origin(Some(remote), None), parse_origin(remote));
    assert_eq!(
        debug_origin(Some(remote), Some(remote.as_ref())),
        parse_origin(remote)
    );
    assert_eq!(
        debug_origin(None, Some(local.as_ref())),
        parse_origin(local)
    );
    assert_eq!(
        debug_origin(Some(remote), Some(local.as_ref())),
        parse_origin(local)
    );
    assert!(debug_origin(None, Some(remote.as_ref())).is_none());
    assert!(debug_origin(Some(local), None).is_none());
    assert!(debug_origin(Some(remote), Some("https://other.example.org".as_ref())).is_none());
}

#[cfg(any(not(debug_assertions), feature = "distribution"))]
#[test]
fn shipped_clients_have_no_sandbox_endpoint_or_credential_target() {
    let mut account = Account::open(Path::new("unused"), async_channel::unbounded().0);
    assert!(account.origin.is_none());
    assert!(account.target.is_empty());
    assert!(!account.status().configured);
    assert!(account.launch().is_err());
    assert!(account.refresh().is_err());
    assert!(account.logout().is_err());
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
#[test]
fn development_http_is_restricted_to_the_loopback_literal() {
    let origin = parse_origin("http://127.0.0.1:8787").unwrap();
    assert!(debug_loopback(&origin));
    assert!(!debug_account_page(&origin));
    let link = Registration::new().unwrap().link(&origin, 55555);
    let ticket = json!({"ticket":secret().unwrap()}).to_string();
    let manage = management_url(&origin, ticket.as_bytes()).unwrap();
    for page in [link, manage] {
        assert!(debug_account_page(&page));
        assert!(!debug_loopback(&page));
        assert_eq!(page.origin(), origin.origin());
    }
    for input in [
        "http://127.0.0.1.example.org:8787",
        "http://127.0.0.1@plugins.example.org:8787",
        "http://127.0.0.1:8787/unexpected",
        "http://0.0.0.0:8787",
        "http://127.0.0.1:8787/account?query",
        "http://127.0.0.1:8787/register/extra",
        "http://localhost:8787/register",
        "http://127.0.0.1/account",
        "http://login@127.0.0.1:8787/account",
    ] {
        let url = Url::parse(input).unwrap();
        assert!(!debug_loopback(&url));
        assert!(!debug_account_page(&url));
    }
}

#[test]
fn registration_grant_is_single_use_and_cancel_does_not_log_out() {
    let flow = Registration::new().unwrap();
    let mut account = fixture(State::Pending(flow));
    let State::Pending(flow) = &account.state else {
        unreachable!()
    };
    let url = flow.link(account.origin().unwrap(), 55555);
    let state = url.fragment().unwrap().split("&state=").nth(1).unwrap();
    let code = secret().unwrap();
    assert!(
        account
            .exchange_with("wrong", &code, |_, _| unreachable!())
            .is_err()
    );
    assert!(account.status().pending);
    let view = account
        .exchange_with(state, &code, |_, operation| {
            assert!(matches!(operation, Operation::Exchange { .. }));
            Ok((410, vec![]))
        })
        .unwrap();
    assert!(view.registration_failed && !view.pending);
    assert!(
        account
            .exchange_with(state, &code, |_, _| unreachable!())
            .is_err()
    );
    let signed = Session::parse(
        json!({"token":secret().unwrap(),"email":"signed@example.org","ownedPlugins":[],
            "sessionExpiresAt":4102444800000_i64})
        .to_string()
        .as_bytes(),
        None,
    )
    .unwrap();
    account.state = State::Linked(signed);
    assert!(account.cancel_registration().unwrap().email.is_some());
    assert!(
        account
            .exchange_with(state, &code, |_, _| unreachable!())
            .is_err()
    );
}

#[test]
fn registration_keeps_verifier_in_host_and_expires_without_polling() {
    let flow = Registration::new().unwrap();
    assert_eq!(URL_SAFE_NO_PAD.decode(&flow.verifier).unwrap().len(), 32);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(flow.verifier.as_bytes()));
    let mut account = fixture(State::Pending(flow));
    let State::Pending(flow) = &account.state else {
        unreachable!()
    };
    let url = flow.link(account.origin().unwrap(), 55555);
    assert!(url.as_str().starts_with(&format!(
        "https://plugins.example.org/register#register={challenge}&port=55555&state="
    )));
    assert!(!url.as_str().contains(&flow.verifier));
    let view = account.status();
    assert!(view.pending && view.demo_code.is_none());
    let wire = serde_json::to_string(&view).unwrap();
    assert!(!wire.contains(&challenge) && !wire.contains(&flow.verifier));
    let State::Pending(flow) = &mut account.state else {
        unreachable!()
    };
    flow.expires = Instant::now();
    let status = account.refresh_with(|_, _| unreachable!()).unwrap();
    assert!(!status.pending && status.registration_failed);
}

#[test]
fn management_uses_a_short_lived_ticket_only_on_the_configured_origin() {
    let origin = parse_origin("https://plugins.example.org").unwrap();
    let ticket = secret().unwrap();
    let body = json!({"ticket":ticket}).to_string();
    let url = management_url(&origin, body.as_bytes()).unwrap();
    assert_eq!(url.as_str(), format!("{origin}account#manage={ticket}"));
    assert!(management_url(&origin, br#"{"ticket":"bad"}"#).is_err());
    let mut account = fixture(State::SignedOut);
    assert_eq!(
        account.sign_in("not-email", None).unwrap().auth_error,
        Some(AccountError::InvalidEmail)
    );
    assert_eq!(
        account.sign_in("a@b", Some("123456")).unwrap().auth_error,
        Some(AccountError::InvalidEmail)
    );
    assert_eq!(
        account
            .sign_in("a@example.org", Some("12345"))
            .unwrap()
            .auth_error,
        Some(AccountError::InvalidCode)
    );
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
#[test]
fn loopback_device_contract_rejects_redirects() -> Result<(), Box<dyn std::error::Error>> {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let origin = parse_origin(&format!("http://{}", listener.local_addr()?)).unwrap();
    let verifier = URL_SAFE_NO_PAD.encode([7u8; 32]);
    let token = URL_SAFE_NO_PAD.encode([9u8; 32]);
    let linked = json!({"token":token, "email":"test@example.org", "ownedPlugins":["patina.notes"],
            "sessionExpiresAt":4102444800000_i64});
    let responses = [
        ("POST /v1/desktop/code", 200, r#"{"ok":true}"#.to_string()),
        ("POST /v1/desktop/login", 200, linked.to_string()),
        ("POST /v1/desktop/exchange", 200, linked.to_string()),
        (
            "POST /v1/desktop/browser-ticket",
            200,
            json!({"ticket":secret()?}).to_string(),
        ),
        (
            "GET /v1/me",
            200,
            r#"{"email":"test@example.org","ownedPlugins":["patina.notes"],"sessionExpiresAt":4102444800000}"#.to_string(),
        ),
        ("GET /v1/me", 302, String::new()),
        ("POST /v1/logout", 200, r#"{"ok":true}"#.to_string()),
    ];
    for (route, status, response) in responses {
        let operation = match route {
            "POST /v1/desktop/code" => Operation::SendCode("test@example.org"),
            "POST /v1/desktop/login" => Operation::Login {
                email: "test@example.org",
                code: "012345",
            },
            "POST /v1/desktop/exchange" => Operation::Exchange {
                verifier: &verifier,
                code: &token,
            },
            "POST /v1/desktop/browser-ticket" => Operation::BrowserTicket(&token),
            "GET /v1/me" => Operation::Me(&token),
            _ => Operation::Logout(&token),
        };
        thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
            let client = scope.spawn(|| http::send(&origin, operation));
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && !client.is_finished()
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut incoming = BufReader::new(&stream);
            let mut line = String::new();
            incoming.read_line(&mut line)?;
            assert!(line.starts_with(&format!("{route} HTTP/")));
            let mut headers = String::new();
            loop {
                line.clear();
                assert!(incoming.read_line(&mut line)? > 0);
                if line == "\r\n" {
                    break;
                }
                headers.push_str(&line);
            }
            let lower = headers.to_ascii_lowercase();
            assert!(!lower.contains("cookie:") && !lower.contains("origin:"));
            if route.starts_with("POST /v1/desktop/") && !route.ends_with("browser-ticket") {
                assert!(!lower.contains("authorization:"));
                assert!(lower.contains("content-type: application/json"));
                let expected = match route {
                    "POST /v1/desktop/code" => json!({"email":"test@example.org"}),
                    "POST /v1/desktop/login" => json!({"email":"test@example.org","code":"012345"}),
                    _ => json!({"verifier":verifier,"code":token}),
                }
                .to_string();
                let mut body = vec![0; expected.len()];
                incoming.read_exact(&mut body)?;
                assert!(body == expected.as_bytes());
            } else {
                assert!(headers.contains(&format!("Authorization: Bearer {token}\r\n")));
            }
            write!(
                stream,
                "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n",
                response.len()
            )?;
            if status == 302 {
                write!(stream, "Location: {origin}redirect-trap\r\n")?;
            }
            write!(stream, "\r\n{response}")?;
            drop(stream);
            let (received, body) = client.join().unwrap()?;
            assert_eq!(received, status);
            if status == 200 {
                assert!(body == response.as_bytes());
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn session_is_scoped_to_the_profile_and_origin_and_never_sent_to_the_window() {
    let origin = parse_origin("https://plugins.example.org").unwrap();
    let target = credentials::target(Path::new("one"), &origin);
    assert_ne!(target, credentials::target(Path::new("two"), &origin));
    assert_ne!(
        target,
        credentials::target(
            Path::new("one"),
            &parse_origin("https://other.example.org").unwrap()
        )
    );
    let token = URL_SAFE_NO_PAD.encode([37u8; 32]);
    let exchange = json!({"token":token, "email":"user@example.org", "ownedPlugins":["patina.notes"],
            "sessionExpiresAt":4102444800000_i64});
    let session = Session::parse(exchange.to_string().as_bytes(), None).unwrap();
    let saved = credentials::encode(&session).unwrap();
    let restored = Session::parse(&saved, None).unwrap();
    assert!(restored.profile.owned_plugins.contains("patina.notes"));
    let profile =
        br#"{"email":"user@example.org","ownedPlugins":["patina.calendar","patina.calendar"],"sessionExpiresAt":4102444800000}"#;
    let updated = Session::parse(profile, Some(&restored.token)).unwrap();
    assert_eq!(updated.token, token);
    let view = fixture(State::Linked(updated)).status();
    assert_eq!(view.email.as_deref(), Some("user@example.org"));
    assert_eq!(view.owned_plugins, ["patina.calendar"]);
    assert!(view.owns_plugin("patina.calendar"));
    assert!(!view.owns_plugin("patina.notes"));
    assert!(!view.pending);
    assert!(!serde_json::to_string(&view).unwrap().contains(&token));
    assert!(Session::parse(profile, None).is_err());
    assert!(Session::parse(profile, Some("bad\r\nheader")).is_err());
}

#[test]
fn cached_purchases_require_a_current_session_and_explicit_plugin_ids() {
    let token = URL_SAFE_NO_PAD.encode([37u8; 32]);
    let legacy =
        json!({"token":token, "email":"user@example.org", "activeUntil":4102444800000_i64});
    assert!(Session::parse(legacy.to_string().as_bytes(), None).is_err());
    let mut body = json!({"token":token, "email":"user@example.org",
        "ownedPlugins":["patina.notes"], "sessionExpiresAt":4102444800000_i64});
    let mut session = Session::parse(body.to_string().as_bytes(), None).unwrap();
    session.profile.session_expires_at = 1;
    let account = fixture(State::Linked(session));
    assert_eq!(account.ownership_deadline(), Some(1));
    assert!(account.status().email.is_none());
    assert!(account.status().authorized_plugins().is_empty());
    for invalid in [
        json!([""]),
        json!(["patina.*"]),
        json!(["Plugin"]),
        json!("patina.notes"),
    ] {
        body["ownedPlugins"] = invalid;
        assert!(Session::parse(body.to_string().as_bytes(), Some(&token)).is_err());
    }
}

#[test]
fn oversized_purchases_keep_a_refreshable_identity_without_partial_grants() {
    let token = URL_SAFE_NO_PAD.encode([39u8; 32]);
    let plugins = (0..256)
        .map(|i| format!("patina.long-example-plugin-{i}"))
        .collect::<Vec<_>>();
    let profile = json!({"email":"user@example.org", "ownedPlugins":plugins,
        "sessionExpiresAt":4102444800000_i64})
    .to_string();
    let session = Session::parse(profile.as_bytes(), Some(&token)).unwrap();
    let saved = credentials::encode(&session).unwrap();
    let cached = Session::parse(&saved, None).unwrap();
    assert!(cached.profile.owned_plugins.is_empty());
    assert_eq!(cached.token, token);
    let refreshed = Session::parse(profile.as_bytes(), Some(&cached.token)).unwrap();
    assert_eq!(
        refreshed.profile.owned_plugins,
        session.profile.owned_plugins
    );
}
