//! Verify the selected Funkbild instance and obtain a scoped device session.
use super::{Api, SessionExpired, checked, client, get_json};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Url, blocking::Client};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    Checking,
    Approving,
    Finishing,
}

impl SignIn {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking server…",
            Self::Approving => "Approve in your browser",
            Self::Finishing => "Verifying access…",
        }
    }
}

const DRAFT_PERMISSION: &str = "clips:upload_draft";
const READ_PERMISSION: &str = "clips:read";
const TOKEN: &str = "/auth/token";
const DEVICE_NAME: &str = "Funkbild Sync";
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Upload,
    TwoWay,
}

impl Access {
    pub fn for_downloads(enabled: bool) -> Self {
        if enabled { Self::TwoWay } else { Self::Upload }
    }

    pub fn for_sign_in(server: &str, lib: &crate::library::Library) -> Self {
        Self::for_downloads(
            lib.downloads.is_some() && origin(server).is_ok_and(|s| s == lib.instance),
        )
    }

    pub(super) fn permissions(self) -> &'static [&'static str] {
        match self {
            Self::Upload => &[DRAFT_PERMISSION],
            Self::TwoWay => &[READ_PERMISSION, DRAFT_PERMISSION],
        }
    }

    fn validate(self, session: &Value) -> Result<()> {
        let expected = self.permissions();
        ensure!(
            session["permissions"].as_array().is_some_and(|granted| {
                granted.len() == expected.len()
                    && expected.iter().all(|p| granted.iter().any(|g| g == p))
            }),
            match self {
                Self::Upload => "Reconnect to Funkbild to grant draft-only access.",
                Self::TwoWay =>
                    "Approve only read access and private draft uploads for two-way sync.",
            }
        );
        let expiry =
            OffsetDateTime::parse(session["expiresAt"].as_str().unwrap_or_default(), &Rfc3339)
                .context("Invalid Funkbild session expiry")?;
        ensure!(expiry > OffsetDateTime::now_utc(), SessionExpired);
        Ok(())
    }

    // Keep an existing session usable until the worker has saved the new mode.
    // Upload-only sessions retain the original keyring entry.
    fn entry(self, origin: &str, account: &str) -> Result<keyring::Entry> {
        let suffix = if self == Self::TwoWay { "/two-way" } else { "" };
        Ok(keyring::Entry::new(
            "Funkbild Sync",
            &format!("{origin}/{account}{suffix}"),
        )?)
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct Account {
    pub id: String,
    pub username: String,
}

pub(super) fn origin(input: &str) -> Result<String> {
    let input = input.trim();
    ensure!(!input.is_empty(), "Enter your server's address");
    // People type a host name. Only an explicit http:// asks for anything but HTTPS.
    let address = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = Url::parse(&address).context("That is not a server address")?;
    ensure!(
        url.path() == "/"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Enter only the Funkbild server address"
    );
    ensure!(
        url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
        "Use HTTPS for remote Funkbild servers"
    );
    Ok(url.origin().ascii_serialization())
}

// V1 advertises both endpoints at the configured public origin. Never let
// discovery redirect credentials or browser consent to a different server.
fn discover(client: &Client, server: &str) -> Result<()> {
    let public = |url: String| {
        let response = client.get(url).timeout(AUTH_TIMEOUT).send()?;
        // A proxy can challenge the unauthenticated discovery requests. That
        // tells us nothing about the saved token, which we haven't sent yet.
        ensure!(
            response.status() != 401,
            "Cannot access Funkbild’s public sign-in settings."
        );
        super::read_json(response)
    };
    let doc = public(format!("{server}/.well-known/funkbild")).map_err(|e| {
        if e.is::<super::RateLimited>() {
            e
        } else {
            e.context("Could not verify this Funkbild server. Check the server address.")
        }
    })?;
    validate_instance(&doc, server)?;
    let config = public(format!("{server}/api/v1/instance/auth"))?;
    match config["setupRequired"].as_bool() {
        Some(false) => Ok(()),
        Some(true) => bail!("Finish setting up Funkbild in a browser before connecting."),
        None => bail!("Unexpected sign-in configuration from Funkbild."),
    }
}

fn validate_instance(doc: &Value, server: &str) -> Result<()> {
    ensure!(
        doc["product"] == "funkbild",
        "This server is not running Funkbild."
    );
    ensure!(
        doc["apiVersion"] == 1,
        "This server does not support Funkbild API v1."
    );
    let matches_endpoint = |key: &str, expected: &str| {
        doc["endpoints"][key]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .is_some_and(|url| url.as_str().trim_end_matches('/') == expected)
    };
    ensure!(
        matches_endpoint("web", server) && matches_endpoint("api", &format!("{server}/api/v1")),
        "Use the public address configured on the Funkbild server."
    );
    Ok(())
}

fn secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
fn callback(target: &str, state: &str) -> Option<String> {
    let query = target.strip_prefix("/callback?")?;
    let url = Url::parse(&format!("http://localhost/?{query}")).ok()?;
    let values = |key: &str| {
        url.query_pairs()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<_>>()
    };
    if values("state") != [state] {
        return None;
    }
    if !values("error").is_empty() {
        return Some(String::new());
    }
    let codes = values("code");
    (codes.len() == 1 && valid_secret(&codes[0])).then(|| codes[0].clone())
}
fn valid_secret(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}
impl Api {
    pub fn restore(server: &str, account: &str, access: Access) -> Result<(Self, Account)> {
        let origin = origin(server)?;
        let token = access
            .entry(&origin, account)?
            .get_password()
            .context("Unlock the system keyring or sign in again")?;
        ensure!(valid_secret(&token), "Invalid saved session");
        let api = Self {
            client: client()?,
            origin,
            token,
            access,
        };
        discover(&api.client, &api.origin)?;
        let user = api.account()?;
        ensure!(user.id == account, "Account changed. Sign in again.");
        Ok((api, user))
    }
    pub(super) fn account(&self) -> Result<Account> {
        let session = get_json(self.get(TOKEN).timeout(AUTH_TIMEOUT))?;
        ensure!(
            session["kind"] == "device",
            "Reconnect to Funkbild with a device session."
        );
        self.access.validate(&session)?;
        let user: Account =
            serde_json::from_value(session["user"].clone()).context("Invalid Funkbild account")?;
        ensure!(
            Uuid::parse_str(&user.id).is_ok() && !user.username.trim().is_empty(),
            "Invalid Funkbild account"
        );
        Ok(user)
    }
    pub(super) fn revoke(&self) -> Result<()> {
        let response = self
            .client
            .delete(self.url(TOKEN))
            .bearer_auth(&self.token)
            .timeout(AUTH_TIMEOUT)
            .send()?;
        if response.status() != 401 {
            checked(response)?;
        }
        Ok(())
    }
    pub fn disconnect(&self, account: &str) -> Result<()> {
        let result = self.revoke();
        self.access
            .entry(&self.origin, account)?
            .delete_credential()?;
        result
    }
    pub fn login(
        server: &str,
        access: Access,
        expected_account: Option<&str>,
        cancel: impl Fn() -> bool,
        progress: impl Fn(SignIn),
    ) -> Result<(Self, Account)> {
        let (api, account) = Self::authorize(server, access, cancel, progress, |url| {
            webbrowser::open(url.as_str()).context("Cannot open the system browser")
        })?;
        if expected_account.is_some_and(|id| id != account.id) {
            let _ = api.revoke();
            bail!("Approve with the same Funkbild account to keep your sync folders.");
        }
        if let Err(e) = access
            .entry(&api.origin, &account.id)
            .and_then(|store| Ok(store.set_password(&api.token)?))
        {
            let _ = api.revoke();
            return Err(e.context("Cannot save session in system keyring"));
        }
        Ok((api, account))
    }
    pub(super) fn authorize(
        server: &str,
        access: Access,
        cancel: impl Fn() -> bool,
        progress: impl Fn(SignIn),
        open: impl FnOnce(&Url) -> Result<()>,
    ) -> Result<(Self, Account)> {
        let origin = origin(server)?;
        let client = client()?;
        discover(&client, &origin)?;
        ensure!(!cancel(), "Sign-in cancelled");
        let listener = tiny_http::Server::http("127.0.0.1:0")
            .map_err(|_| anyhow::anyhow!("Cannot open sign-in callback"))?;
        let host = listener.server_addr().to_string();
        let redirect = format!("http://{host}/callback");
        let state = secret();
        let verifier = secret();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(&format!("{origin}/api/v1/auth/device/authorize"))?;
        url.query_pairs_mut()
            .append_pair("redirect_uri", &redirect)
            .append_pair("state", &state)
            .append_pair("scope", &access.permissions().join(" "))
            .append_pair("device_name", DEVICE_NAME)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        open(&url)?;
        progress(SignIn::Approving);
        let start = Instant::now();
        loop {
            ensure!(!cancel(), "Sign-in cancelled");
            ensure!(
                start.elapsed() < Duration::from_secs(300),
                "Sign-in timed out"
            );
            let Some(req) = listener.recv_timeout(Duration::from_millis(200))? else {
                continue;
            };
            let valid = req.method() == &tiny_http::Method::Get
                && req
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv("Host") && h.value.as_str() == host);
            let Some(code) = callback(req.url(), &state).filter(|_| valid) else {
                let _ = req.respond(tiny_http::Response::empty(400));
                continue;
            };
            let _ = req.respond(tiny_http::Response::from_string(
                "Return to Funkbild Sync to finish signing in.",
            ));
            ensure!(!code.is_empty(), "Sign-in declined");
            ensure!(!cancel(), "Sign-in cancelled");
            progress(SignIn::Finishing);
            let exchange = json!({
                "code": code,
                "codeVerifier": verifier,
                "redirectUri": redirect,
                "deviceName": DEVICE_NAME,
            });
            let result = get_json(
                client
                    .post(format!("{origin}/api/v1/auth/device/token"))
                    .timeout(AUTH_TIMEOUT)
                    .json(&exchange),
            )?;
            let token = result["sessionToken"]
                .as_str()
                .filter(|t| valid_secret(t))
                .context("Invalid Funkbild session")?
                .to_owned();
            let api = Self {
                client,
                origin,
                token,
                access,
            };
            let validated = (|| -> Result<Account> {
                access.validate(&result)?;
                let account = api.account()?;
                ensure!(!cancel(), "Sign-in cancelled");
                Ok(account)
            })();
            match validated {
                Ok(account) => return Ok((api, account)),
                Err(err) => {
                    let _ = api.revoke();
                    return Err(err);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::{request, test_api};
    use tiny_http::Response;

    #[test]
    fn saved_read_access_only_applies_to_the_same_server() {
        let server = "https://clips.example";
        let mut lib = crate::library::Library {
            instance: server.into(),
            ..Default::default()
        };
        assert_eq!(Access::for_sign_in(server, &lib), Access::Upload);
        lib.downloads = Some("originals".into());
        assert_eq!(
            Access::for_sign_in(" https://clips.example/ ", &lib),
            Access::TwoWay
        );
        assert_eq!(
            Access::for_sign_in("https://other.example", &lib),
            Access::Upload
        );
        assert_eq!(
            Access::for_sign_in("https://clips.example:8443", &lib),
            Access::Upload
        );
    }

    #[test]
    fn two_way_grants_require_both_permissions_and_nothing_more() {
        let session =
            |permissions| json!({"permissions":permissions, "expiresAt":"2099-01-01T00:00:00Z"});
        for value in [
            json!([DRAFT_PERMISSION, READ_PERMISSION]),
            json!([READ_PERMISSION, DRAFT_PERMISSION]),
        ] {
            let grant = session(value);
            assert!(Access::TwoWay.validate(&grant).is_ok());
            assert!(Access::Upload.validate(&grant).is_err());
        }
        for value in [
            json!([DRAFT_PERMISSION]),
            json!([READ_PERMISSION]),
            json!([READ_PERMISSION, READ_PERMISSION]),
            json!([DRAFT_PERMISSION, READ_PERMISSION, "clips:write"]),
            json!([DRAFT_PERMISSION, READ_PERMISSION, "clips:delete"]),
            json!(["clips:upload", READ_PERMISSION]),
            Value::Null,
        ] {
            assert!(Access::TwoWay.validate(&session(value)).is_err());
        }
    }

    #[test]
    fn validate_callback() {
        let code = "a".repeat(43);
        assert_eq!(
            callback(&format!("/callback?code={code}&state=x"), "x"),
            Some(code.clone())
        );
        assert!(callback(&format!("/callback?code={code}&state=y"), "x").is_none());
        assert!(callback(&format!("/callback?code={code}&state=x&state=y"), "x").is_none());
        assert!(origin("http://funkbild.example").is_err());
        assert!(origin("https://user@funkbild.example").is_err());
        for address in [
            "https://funkbild.example/",
            "funkbild.example",
            " Funkbild.example/ ",
        ] {
            assert_eq!(origin(address).unwrap(), "https://funkbild.example");
        }
        assert_eq!(
            origin("clips.example.org:8443").unwrap(),
            "https://clips.example.org:8443"
        );
        assert!(origin("").is_err() && origin("two words").is_err());
        assert!(origin("ftp://funkbild.example").is_err());
    }

    fn instance(server: &str) -> Value {
        json!({"product":"funkbild", "apiVersion":1, "version":"different-release",
            "endpoints":{"web":server, "api":format!("{server}/api/v1")}})
    }

    #[test]
    fn discovery_requires_v1_at_the_selected_origin() {
        let server = "https://funkbild.example";
        let doc = instance("https://FUNKBILD.example:443");
        validate_instance(&doc, server).unwrap();
        for (field, value) in [
            ("/product", json!("another product")),
            ("/apiVersion", json!(2)),
            ("/endpoints/api", json!("https://other.example/api/v1")),
            (
                "/endpoints/api",
                json!("https://funkbild.example/api/v1?redirect"),
            ),
            ("/endpoints/web", json!("http://funkbild.example")),
            ("/endpoints/web", Value::Null),
        ] {
            let mut invalid = doc.clone();
            *invalid.pointer_mut(field).unwrap() = value;
            assert!(validate_instance(&invalid, server).is_err(), "{field}");
        }
    }

    fn serve_discovery(fixture: &tiny_http::Server, setup: bool) {
        let origin = format!("http://{}", fixture.server_addr());
        for (url, body) in [
            ("/.well-known/funkbild", instance(&origin)),
            ("/api/v1/instance/auth", json!({"setupRequired":setup})),
        ] {
            let req = request(fixture);
            assert_eq!(req.url(), url);
            assert!(!req.headers().iter().any(|h| h.field.equiv("Authorization")));
            req.respond(Response::from_string(body.to_string()))
                .unwrap();
        }
    }

    #[test]
    fn public_auth_challenge_does_not_invalidate_saved_credentials() {
        for challenge_config in [false, true] {
            let (api, fixture) = test_api();
            let server = std::thread::spawn(move || {
                if challenge_config {
                    let doc = instance(&format!("http://{}", fixture.server_addr()));
                    request(&fixture)
                        .respond(Response::from_string(doc.to_string()))
                        .unwrap();
                }
                request(&fixture).respond(Response::empty(401)).unwrap();
            });
            let err = discover(&api.client, &api.origin).unwrap_err();
            assert!(!err.is::<SessionExpired>());
            server.join().unwrap();
        }
    }

    #[test]
    fn unfinished_setup_stops_before_opening_browser() {
        let (api, fixture) = test_api();
        let server = std::thread::spawn(move || serve_discovery(&fixture, true));
        let result = Api::authorize(
            &api.origin,
            Access::Upload,
            || false,
            |_| {},
            |_| panic!("unexpected browser"),
        );
        assert!(result.err().unwrap().to_string().contains("setting up"));
        server.join().unwrap();
    }

    #[test]
    fn overbroad_exchange_is_revoked_before_using_the_token() {
        let (api, fixture) = test_api();
        let server = std::thread::spawn(move || {
            serve_discovery(&fixture, false);
            let req = request(&fixture);
            assert_eq!(req.url(), "/api/v1/auth/device/token");
            let token = "b".repeat(43);
            let body = json!({"sessionToken":token, "permissions":[DRAFT_PERMISSION,"clips:read"],
                "expiresAt":"2099-01-01T00:00:00Z"});
            req.respond(Response::from_string(body.to_string()))
                .unwrap();
            let req = request(&fixture);
            assert_eq!(req.method().as_str(), "DELETE");
            assert_eq!(req.url(), "/api/v1/auth/token");
            assert!(
                req.headers().iter().any(|h| h.field.equiv("Authorization")
                    && h.value.as_str() == format!("Bearer {token}"))
            );
            req.respond(Response::empty(204)).unwrap();
        });
        let start = Instant::now();
        let result = Api::authorize(
            &api.origin,
            Access::Upload,
            || start.elapsed() > Duration::from_secs(5),
            |_| {},
            |url| {
                let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
                let mut callback = Url::parse(&params["redirect_uri"])?;
                callback
                    .query_pairs_mut()
                    .append_pair("state", &params["state"])
                    .append_pair("code", &"c".repeat(43));
                std::thread::spawn(move || reqwest::blocking::get(callback));
                Ok(())
            },
        );
        assert!(result.err().unwrap().to_string().contains("draft-only"));
        server.join().unwrap();
    }

    #[test]
    fn introspection_requires_an_unexpired_draft_only_device() {
        let (api, fixture) = test_api();
        let server = std::thread::spawn(move || {
            let valid = json!({"kind":"device", "user":{"id":Uuid::new_v4().to_string(),"username":"player"},
                "permissions":[DRAFT_PERMISSION],"expiresAt":"2099-01-01T00:00:00Z"});
            for (field, value) in [
                ("extra", json!(true)),
                ("kind", json!("api_token")),
                ("permissions", json!([])),
                ("permissions", json!(["clips:upload"])),
                ("permissions", json!([DRAFT_PERMISSION, "clips:upload"])),
                ("permissions", json!("upload_draft")),
                ("expiresAt", json!("2000-01-01T00:00:00Z")),
                ("expiresAt", Value::Null),
                ("user", json!({"id":"invalid","username":"player"})),
            ] {
                let req = request(&fixture);
                assert_eq!(req.url(), "/api/v1/auth/token");
                let mut body = valid.clone();
                body[field] = value;
                req.respond(Response::from_string(body.to_string()))
                    .unwrap();
            }
        });
        assert_eq!(api.account().unwrap().username, "player");
        assert!(api.account().unwrap_err().to_string().contains("device"));
        for _ in 0..4 {
            assert!(
                api.account()
                    .unwrap_err()
                    .to_string()
                    .contains("draft-only")
            );
        }
        assert!(api.account().unwrap_err().is::<SessionExpired>());
        assert!(api.account().is_err());
        assert!(api.account().is_err());
        server.join().unwrap();
    }
}
