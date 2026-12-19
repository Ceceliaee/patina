//! The tray host owns the device session. Only display data crosses the window protocol.
mod credentials;
mod http;
mod registration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use http::Operation;
use patina_desktop_protocol::tools::{AccountError, PluginAccount};
use registration::Registration;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, Instant},
};
use url::Url;

const PENDING_LIFETIME: Duration = Duration::from_secs(15 * 60);
const INVALID_RESPONSE: &str = "Invalid plugin account response";
const REGISTER_PATH: &str = "/register";
const ACCOUNT_PATH: &str = "/account";

#[cfg(any(test, all(debug_assertions, not(feature = "distribution"))))]
fn parse_origin(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    // Comparing the original input also rejects empty credentials, normalized
    // path segments, encoded hosts, stray whitespace and backslashes.
    if value.strip_suffix('/').unwrap_or(value) != url.origin().ascii_serialization()
        || url.host().is_none()
        || url.port_or_known_default()? == 0
    {
        return None;
    }
    Some(url)
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
fn local_server(url: &Url) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
fn debug_loopback(url: &Url) -> bool {
    local_server(url) && url.path() == "/" && url.fragment().is_none()
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
pub(crate) fn debug_account_page(url: &Url) -> bool {
    local_server(url) && matches!(url.path(), REGISTER_PATH | ACCOUNT_PATH)
}

// The only hosted service is a sandbox. Do not embed its address in a
// distribution build or derive any Credential Manager target there.
#[cfg(any(not(debug_assertions), feature = "distribution"))]
fn configured_origin() -> Option<Url> {
    None
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
fn configured_origin() -> Option<Url> {
    debug_origin(
        option_env!("PATINA_PLUGIN_API_ORIGIN"),
        std::env::var_os("PATINA_PLUGIN_API_ORIGIN").as_deref(),
    )
}

#[cfg(all(debug_assertions, not(feature = "distribution")))]
fn debug_origin(compiled: Option<&str>, runtime: Option<&std::ffi::OsStr>) -> Option<Url> {
    let configured = match compiled {
        None => "https://patina.ceceliaee.com",
        Some("") => return None,
        Some(value) => value,
    };
    if let Some(value) = runtime {
        let value = value.to_str()?;
        if value != configured || value.starts_with("http://") {
            return parse_origin(value).filter(debug_loopback);
        }
    }
    parse_origin(configured).filter(|url| url.scheme() == "https")
}

fn secret() -> Result<String, String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| INVALID_RESPONSE)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn valid_secret(value: &str) -> bool {
    value.len() == 43 && URL_SAFE_NO_PAD.decode(value).is_ok()
}

fn valid_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    let Some((host, suffix)) = domain.rsplit_once('.') else {
        return false;
    };
    value.len() <= 254
        && (1..=64).contains(&local.len())
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        && !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        && (2..=63).contains(&suffix.len())
        && suffix.bytes().all(|b| b.is_ascii_alphabetic())
}

#[derive(Deserialize)]
struct BrowserTicket {
    ticket: String,
}

fn management_url(origin: &Url, body: &[u8]) -> Result<Url, String> {
    let ticket: BrowserTicket = serde_json::from_slice(body).map_err(|_| INVALID_RESPONSE)?;
    if !valid_secret(&ticket.ticket) {
        return Err(INVALID_RESPONSE.into());
    }
    let mut url = origin.clone();
    url.set_path(ACCOUNT_PATH);
    url.set_fragment(Some(&format!("manage={}", ticket.ticket)));
    Ok(url)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    email: String,
    // This bounds the cached sign-in, never the lifetime of a purchase.
    session_expires_at: i64,
    #[serde(default)]
    owned_plugins: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct Session {
    token: String,
    #[serde(flatten)]
    profile: Profile,
}

impl Session {
    fn parse(body: &[u8], existing: Option<&str>) -> Result<Self, String> {
        let session: Self = if let Some(token) = existing {
            Self {
                token: token.to_owned(),
                profile: serde_json::from_slice(body).map_err(|_| INVALID_RESPONSE)?,
            }
        } else {
            serde_json::from_slice(body).map_err(|_| INVALID_RESPONSE)?
        };
        let email = &session.profile.email;
        if !valid_secret(&session.token)
            || session.profile.session_expires_at <= patina_plugin_host::now_ms()
            || email.len() > 320
            || email.chars().any(|c| c.is_whitespace() || c.is_control())
            || !email.split_once('@').is_some_and(|(user, host)| {
                !user.is_empty() && !host.is_empty() && !host.contains('@')
            })
            || session
                .profile
                .owned_plugins
                .iter()
                .any(|id| !patina_plugin_host::valid_plugin_id(id))
        {
            return Err(INVALID_RESPONSE.into());
        }
        Ok(session)
    }
}

enum State {
    SignedOut,
    Pending(Registration),
    RegistrationFailed,
    Linked(Session),
}

pub(crate) struct Account {
    origin: Option<Url>,
    target: String,
    state: State,
    actions: async_channel::Sender<crate::Action>,
    return_link: Option<std::sync::Arc<registration::Callback>>,
}

impl Account {
    pub(crate) fn open(root: &Path, actions: async_channel::Sender<crate::Action>) -> Self {
        let origin = configured_origin();
        let mut target = String::new();
        let mut state = State::SignedOut;
        if let Some(url) = &origin {
            target = credentials::target(root, url);
            if let Some(session) = credentials::load(&target) {
                state = State::Linked(session);
            }
        }
        Self {
            origin,
            target,
            state,
            actions,
            return_link: None,
        }
    }

    pub(crate) fn status(&self) -> PluginAccount {
        let mut view = PluginAccount {
            configured: self.origin.is_some(),
            ..Default::default()
        };
        match &self.state {
            State::Pending(flow) if flow.valid() => view.pending = true,
            State::Pending(_) | State::RegistrationFailed => view.registration_failed = true,
            State::Linked(session)
                if session.profile.session_expires_at > patina_plugin_host::now_ms() =>
            {
                view.email = Some(session.profile.email.clone());
                view.owned_plugins = session.profile.owned_plugins.iter().cloned().collect();
            }
            _ => {}
        }
        view
    }

    pub(crate) fn ownership_deadline(&self) -> Option<i64> {
        match &self.state {
            State::Linked(session) if !session.profile.owned_plugins.is_empty() => {
                Some(session.profile.session_expires_at)
            }
            _ => None,
        }
    }

    fn origin(&self) -> Result<&Url, String> {
        self.origin
            .as_ref()
            .ok_or_else(|| "Plugin accounts are not configured".into())
    }

    pub(crate) fn launch(&mut self) -> Result<PluginAccount, String> {
        let origin = self.origin()?;
        let State::Linked(session) = &self.state else {
            return Err("Sign in before managing an account".into());
        };
        let (status, body) = http::send(origin, Operation::BrowserTicket(&session.token))?;
        match status {
            200 => {
                let mut url = management_url(origin, &body)?;
                let back =
                    registration::Callback::attach_return(&mut url, self.actions.clone()).ok();
                crate::requests::open_plugin_account(&url)
                    .map_err(|_| "Could not open the account page")?;
                self.return_link = back;
                Ok(self.status())
            }
            401 => Ok(self.revoke()),
            _ => Ok(self.auth_error(status, false)),
        }
    }

    pub(crate) fn register(
        &mut self,
        complete: impl FnOnce(&str, &str) -> Option<Url> + Send + 'static,
    ) -> Result<PluginAccount, String> {
        let origin = self.origin()?;
        let status = self.status();
        if status.pending || status.email.is_some() {
            return Ok(self.status());
        }
        let (flow, url) = Registration::start(origin, complete)?;
        crate::requests::open_plugin_account(&url)
            .map_err(|_| "Could not open the registration page")?;
        self.state = State::Pending(flow);
        Ok(self.status())
    }

    pub(crate) fn registration_landing(&mut self) -> Option<Url> {
        let mut url = self.origin.clone()?;
        url.set_path(ACCOUNT_PATH);
        url.set_fragment(Some("registered"));
        self.return_link =
            registration::Callback::attach_return(&mut url, self.actions.clone()).ok();
        Some(url)
    }

    pub(crate) fn cancel_registration(&mut self) -> Result<PluginAccount, String> {
        self.origin()?;
        if matches!(self.state, State::Pending(_) | State::RegistrationFailed) {
            self.state = State::SignedOut;
        }
        Ok(self.status())
    }

    pub(crate) fn complete_registration(
        &mut self,
        state: &str,
        code: &str,
    ) -> Result<PluginAccount, String> {
        self.exchange_with(state, code, http::send)
    }

    fn exchange_with(
        &mut self,
        state: &str,
        code: &str,
        send: impl FnOnce(&Url, Operation<'_>) -> Result<(u32, Vec<u8>), String>,
    ) -> Result<PluginAccount, String> {
        let State::Pending(flow) = &self.state else {
            return Err(INVALID_RESPONSE.into());
        };
        if !flow.matches(state) || !valid_secret(code) {
            return Err(INVALID_RESPONSE.into());
        }
        let response = send(
            self.origin()?,
            Operation::Exchange {
                verifier: &flow.verifier,
                code,
            },
        );
        self.state = State::RegistrationFailed;
        if let Ok((200, body)) = response {
            self.install_session(&body)?;
        }
        Ok(self.status())
    }

    fn install_session(&mut self, body: &[u8]) -> Result<(), String> {
        let session = Session::parse(body, None)?;
        if let Err(error) = credentials::save(&self.target, &session) {
            let _ = http::send(self.origin()?, Operation::Logout(&session.token));
            return Err(error);
        }
        self.state = State::Linked(session);
        Ok(())
    }

    fn auth_error(&self, status: u32, login: bool) -> PluginAccount {
        let error = match status {
            400 if login => AccountError::InvalidCode,
            400 => AccountError::InvalidEmail,
            404 if login => AccountError::NotRegistered,
            429 => AccountError::RateLimited,
            _ => AccountError::Unavailable,
        };
        PluginAccount {
            auth_error: Some(error),
            ..self.status()
        }
    }

    pub(crate) fn sign_in(
        &mut self,
        email: &str,
        code: Option<&str>,
    ) -> Result<PluginAccount, String> {
        let origin = self.origin()?;
        let status = self.status();
        if status.pending || status.email.is_some() {
            return Err("Account state changed".into());
        }
        let email = email.trim();
        if !valid_email(email) {
            return Ok(self.auth_error(400, false));
        }
        let operation = if let Some(code) = code {
            if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(self.auth_error(400, true));
            }
            Operation::Login { email, code }
        } else {
            Operation::SendCode(email)
        };
        let (status, body) = http::send(origin, operation)?;
        if status != 200 {
            return Ok(self.auth_error(status, code.is_some()));
        }
        if code.is_some() {
            self.install_session(&body)?;
        } else {
            #[cfg(all(debug_assertions, not(feature = "distribution")))]
            if debug_loopback(origin) {
                let data: serde_json::Value =
                    serde_json::from_slice(&body).map_err(|_| INVALID_RESPONSE)?;
                let demo_code = data["demoCode"]
                    .as_str()
                    .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()))
                    .map(str::to_owned);
                self.state = State::SignedOut;
                return Ok(PluginAccount {
                    demo_code,
                    ..self.status()
                });
            }
            self.state = State::SignedOut;
        }
        Ok(self.status())
    }

    fn revoke(&mut self) -> PluginAccount {
        self.return_link = None;
        if credentials::delete(&self.target).is_err() {
            eprintln!("Could not remove expired plugin credentials");
        }
        self.state = State::SignedOut;
        self.status()
    }

    pub(crate) fn refresh(&mut self) -> Result<PluginAccount, String> {
        self.refresh_with(http::send)
    }

    fn refresh_with(
        &mut self,
        send: impl FnOnce(&Url, Operation<'_>) -> Result<(u32, Vec<u8>), String>,
    ) -> Result<PluginAccount, String> {
        let origin = self.origin()?;
        let State::Linked(old) = &self.state else {
            return Ok(self.status());
        };
        let (status, body) = send(origin, Operation::Me(&old.token))?;
        match status {
            200 => {
                let session = Session::parse(&body, Some(&old.token))?;
                if old.profile.email == session.profile.email
                    && old.profile.session_expires_at == session.profile.session_expires_at
                    && old.profile.owned_plugins == session.profile.owned_plugins
                {
                    return Ok(self.status());
                }
                if let Err(error) = credentials::save(&self.target, &session) {
                    if !session
                        .profile
                        .owned_plugins
                        .is_superset(&old.profile.owned_plugins)
                        || session.profile.email != old.profile.email
                    {
                        return Ok(self.revoke());
                    }
                    return Err(error);
                }
                self.state = State::Linked(session);
            }
            401 => return Ok(self.revoke()),
            _ => return Err(INVALID_RESPONSE.into()),
        }
        Ok(self.status())
    }

    pub(crate) fn logout(&mut self) -> Result<PluginAccount, String> {
        let origin = self.origin()?.clone();
        if matches!(self.state, State::Linked(_)) {
            credentials::delete(&self.target)?;
        }
        self.return_link = None;
        if let State::Linked(session) = std::mem::replace(&mut self.state, State::SignedOut) {
            // Local access ends immediately, including when remote revocation times out.
            let _ = std::thread::Builder::new()
                .name("patina-plugin-logout".into())
                .spawn(move || {
                    let _ = http::send(&origin, Operation::Logout(&session.token));
                });
        }
        Ok(self.status())
    }
}

#[cfg(test)]
mod tests;
