use super::{
    Digest, Duration, Instant, PENDING_LIFETIME, Sha256, URL_SAFE_NO_PAD, Url, secret, valid_secret,
};
use base64::Engine;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

const LISTENER_ERROR: &str = "Could not receive registration on this device";

pub(super) struct Callback {
    nonce: String,
    failed: AtomicBool,
}

pub(super) struct Registration {
    pub(super) verifier: String,
    state: Arc<Callback>,
    pub(super) expires: Instant,
}

impl Registration {
    pub(super) fn new() -> Result<Self, String> {
        Ok(Self {
            verifier: secret()?,
            state: Callback::new()?,
            expires: Instant::now() + PENDING_LIFETIME,
        })
    }

    pub(super) fn valid(&self) -> bool {
        Instant::now() < self.expires && !self.state.failed.load(Ordering::Relaxed)
    }

    pub(super) fn matches(&self, state: &str) -> bool {
        self.valid() && self.state.nonce == state
    }

    pub(super) fn link(&self, origin: &Url, port: u16) -> Url {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
        let mut link = origin.clone();
        link.set_path(super::REGISTER_PATH);
        link.set_fragment(Some(&format!(
            "register={challenge}&port={port}&state={}",
            self.state.nonce
        )));
        link
    }

    pub(super) fn start(
        origin: &Url,
        complete: impl FnOnce(&str, &str) -> Option<Url> + Send + 'static,
    ) -> Result<(Self, Url), String> {
        let flow = Self::new()?;
        let port = flow.state.listen(
            Endpoint::Registration,
            flow.expires,
            move |mut stream, nonce, code| {
                let result = complete(nonce, code);
                let _ = respond(&mut stream, result.as_ref());
            },
        )?;
        let link = flow.link(origin, port);
        Ok((flow, link))
    }
}

#[derive(Clone, Copy)]
enum Endpoint {
    Registration,
    Return,
}

impl Callback {
    fn new() -> Result<Arc<Self>, String> {
        Ok(Arc::new(Self {
            nonce: secret()?,
            failed: AtomicBool::new(false),
        }))
    }

    // A return click can only resume the window. It has its own nonce,
    // independent of registration grants, management tickets and sessions.
    pub(super) fn attach_return(
        url: &mut Url,
        actions: async_channel::Sender<crate::Action>,
    ) -> Result<Arc<Self>, String> {
        let callback = Self::new()?;
        let port = callback.listen(Endpoint::Return, Instant::now() + PENDING_LIFETIME,
            move |mut stream, _, _| {
                let _ = actions.try_send(crate::Action::Main);
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
            })?;
        let fragment = format!(
            "{}&back={}&port={port}",
            url.fragment().unwrap_or_default(),
            callback.nonce
        );
        url.set_fragment(Some(&fragment));
        Ok(callback)
    }

    fn listen(
        self: &Arc<Self>,
        endpoint: Endpoint,
        expires: Instant,
        complete: impl FnOnce(TcpStream, &str, &str) + Send + 'static,
    ) -> Result<u16, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| LISTENER_ERROR)?;
        let port = listener.local_addr().map_err(|_| LISTENER_ERROR)?.port();
        listener.set_nonblocking(true).map_err(|_| LISTENER_ERROR)?;
        let state = Arc::downgrade(self);
        thread::Builder::new()
            .name("patina-account-callback".into())
            .spawn(move || {
                // The host owns the callback. Closing settings must not
                // interrupt registration, but cancellation must stop it.
                while Instant::now() < expires && state.strong_count() > 0 {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            if let Some((nonce, code)) =
                                receive(&mut stream, port, &state, endpoint)
                                && Instant::now() < expires
                                && state.strong_count() > 0
                            {
                                drop(listener);
                                complete(stream, &nonce, &code);
                                return;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(150))
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => {
                            if let Some(callback) = state.upgrade() {
                                callback.failed.store(true, Ordering::Relaxed);
                            }
                            break;
                        }
                    }
                }
            })
            .map_err(|_| LISTENER_ERROR)?;
        Ok(port)
    }
}

fn receive(
    stream: &mut TcpStream,
    port: u16,
    state: &Weak<Callback>,
    endpoint: Endpoint,
) -> Option<(String, String)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .ok()?;
    let start = Instant::now();
    let mut buf = [0; 8192];
    let mut used = 0;
    while !buf[..used].ends_with(b"\r\n\r\n") {
        if start.elapsed() > Duration::from_secs(2) || state.strong_count() == 0 {
            return None;
        }
        let read = stream.read(&mut buf[used..]).ok()?;
        if read == 0 {
            return None;
        }
        used += read;
    }
    let callback = state.upgrade()?;
    let code = parse(
        std::str::from_utf8(&buf[..used]).ok()?,
        port,
        &callback.nonce,
        endpoint,
    )?;
    Some((callback.nonce.clone(), code.to_owned()))
}

fn parse<'a>(request: &'a str, port: u16, state: &str, endpoint: Endpoint) -> Option<&'a str> {
    let mut lines = request.split("\r\n");
    let target = lines
        .next()?
        .strip_prefix("GET ")?
        .strip_suffix(" HTTP/1.1")?;
    let (code, nonce) = match endpoint {
        Endpoint::Registration => {
            let (code, nonce) = target
                .strip_prefix("/callback?code=")?
                .split_once("&state=")?;
            if !valid_secret(code) {
                return None;
            }
            (code, nonce)
        }
        Endpoint::Return => ("", target.strip_prefix("/return?state=")?),
    };
    let mut hosts = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("host").then_some(value.trim())
        });
    (nonce == state && hosts.next()? == format!("127.0.0.1:{port}") && hosts.next().is_none())
        .then_some(code)
}

fn respond(stream: &mut TcpStream, landing: Option<&Url>) -> io::Result<()> {
    let (status, body) = if let Some(url) = landing {
        (format!("303 See Other\r\nLocation: {url}"), "")
    } else {
        (
            "400 Bad Request".to_owned(),
            "账户已注册，未能自动登录。请返回 Patina，用邮箱验证码登录。",
        )
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_returns_to_the_center_after_one_local_callback() {
        let origin = Url::parse("https://account.example.test/").unwrap();
        let code = secret().unwrap();
        let expected = code.clone();
        let landing = origin.join("/account#registered").unwrap();
        let (flow, url) = Registration::start(&origin, move |_, grant| {
            (grant == expected).then_some(landing)
        })
        .unwrap();
        let port: u16 = url
            .fragment()
            .unwrap()
            .split("&port=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            stream,
            "GET /callback?code={code}&state={} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n",
            flow.state.nonce
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with(
            "HTTP/1.1 303 See Other\r\nLocation: https://account.example.test/account#registered\r\n"
        ));
        assert!(!response.contains(&code));
        assert!(!response.contains(&flow.verifier));
    }

    #[test]
    fn callback_requires_exact_host_state_code_and_path() {
        let state = secret().unwrap();
        let code = secret().unwrap();
        let line = format!(
            "GET /callback?code={code}&state={state} HTTP/1.1\r\nHost: 127.0.0.1:56781\r\n\r\n"
        );
        assert_eq!(
            parse(&line, 56781, &state, Endpoint::Registration),
            Some(code.as_str())
        );
        assert!(parse(&line, 56781, &state, Endpoint::Return).is_none());
        for bad in [
            line.replace("127.0.0.1", "example.org"),
            line.replace("56781", "56782"),
            line.replace(&state, "invalid"),
            line.replace(&code, "invalid"),
            line.replace("GET", "POST"),
            line.replace("/callback", "/other"),
            line.replace("Host:", "Host: 127.0.0.1:56781\r\nHost:"),
        ] {
            assert!(parse(&bad, 56781, &state, Endpoint::Registration).is_none());
        }
    }

    #[test]
    fn only_a_valid_return_click_requests_the_main_window() {
        let (tx, rx) = async_channel::unbounded();
        let mut url = Url::parse("https://account.example.test/account#registered").unwrap();
        let callback = Callback::attach_return(&mut url, tx).unwrap();
        let port: u16 = url
            .fragment()
            .unwrap()
            .split("&port=")
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let request = format!(
            "GET /return?state={} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n",
            callback.nonce
        );
        assert!(parse(&request, port, "other", Endpoint::Return).is_none());
        assert!(parse(&request, port, &callback.nonce, Endpoint::Registration).is_none());
        assert!(rx.try_recv().is_err());
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 204 No Content"));
        assert!(matches!(rx.try_recv(), Ok(crate::Action::Main)));
        assert!(rx.try_recv().is_err());
    }
}
