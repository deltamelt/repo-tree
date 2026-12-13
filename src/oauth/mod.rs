//! Log in to GitHub or GitLab with the OAuth device flow, to obtain tokens
//! without creating them by hand.
//!
//! See <https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps#device-flow>
//! and <https://docs.gitlab.com/api/oauth2/#device-authorization-grant-flow>.
//! The device flow needs no client secret, so the client ID of the rt OAuth
//! app can be public.
mod store;

use std::error::Error;
use std::fmt::Debug;
use std::time::Duration;

use jiff::Timestamp;
use jiff::ToSpan;
use serde::Deserialize;
use serde::Serialize;
pub use store::TokenStore;
use thiserror::Error;

use crate::forge::Forge;

/// Client ID of the rt OAuth app on GitHub.
pub const GITHUB_OAUTH_CLIENT_ID: &str = "Ov23liNv1WZ65cXFygCP";

/// Application ID of the rt OAuth application on gitlab.com.
pub const GITLAB_OAUTH_CLIENT_ID: &str =
    "e4aac427bbc1936b671dcc329fecd7e3767c4f45ec214f319cb4553a13cc5118";

/// Scopes rt asks an OAuth app for: the repositories and gists for Git, the
/// organizations and workflows for `gh`. `offline_access` makes the token
/// expire, with a refresh token to renew it.
const OAUTH_APP_SCOPES: &str = "repo gist read:org workflow offline_access";

/// Scopes rt asks a GitHub App for: the permissions of the app apply, the
/// only scope is `offline_access`.
const GITHUB_APP_SCOPES: &str = "offline_access";

/// Scopes rt asks a GitLab OAuth application for: the API, and the
/// repositories for Git. GitLab tokens always come with a refresh token.
const GITLAB_SCOPES: &str = "api read_repository write_repository";

/// Paths of the OAuth endpoints of a forge.
struct Endpoints {
    /// Endpoint giving the code the user enters.
    device: &'static str,
    /// Endpoint giving the tokens.
    token: &'static str,
}

/// Get the OAuth endpoints of the forge, if rt can log in to it.
fn endpoints(forge: &Forge) -> Result<Endpoints, Box<dyn Error>> {
    match forge {
        Forge::GitHub => Ok(Endpoints {
            device: "login/device/code",
            token: "login/oauth/access_token",
        }),
        Forge::GitLab => Ok(Endpoints {
            device: "oauth/authorize_device",
            token: "oauth/token",
        }),
        Forge::Forgejo | Forge::Bitbucket => Err(format!(
            "rt can only log in to GitHub and GitLab, not to {forge:?}"
        )
        .into()),
    }
}

/// Scopes to ask the OAuth app `client_id` of the forge for.
fn scopes(forge: &Forge, client_id: &str) -> &'static str {
    match forge {
        Forge::GitLab => GITLAB_SCOPES,
        _ if is_github_app(client_id) => GITHUB_APP_SCOPES,
        _ => OAUTH_APP_SCOPES,
    }
}

/// Forge of the login tokens stored before rt could log in to GitLab.
fn github() -> Forge {
    Forge::GitHub
}

/// Find out if the client ID is the one of a GitHub App rather than of an
/// OAuth app: the client IDs of GitHub Apps start with `Iv`.
pub fn is_github_app(client_id: &str) -> bool {
    client_id.starts_with("Iv")
}

/// Seconds before its expiration from which a token is renewed.
const EXPIRATION_MARGIN: i64 = 300;

/// Environment variable replacing `https://<host>` as the base URL of the
/// OAuth endpoints, for the tests.
const URL_VARIABLE: &str = "RT_OAUTH_URL";

/// Tokens obtained by logging in.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct LoginToken {
    /// Forge of the host, whose endpoints renew the token.
    #[serde(default = "github")]
    pub forge: Forge,
    /// Host the token was obtained from.
    pub host: String,
    /// Client ID of the OAuth app the token was obtained with.
    pub client_id: String,
    /// The access token.
    pub access_token: String,
    /// Expiration of the access token. `None` when it does not expire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<Timestamp>,
    /// Token to obtain a new access token once it expired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Expiration of the refresh token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token_expires_at: Option<Timestamp>,
}

impl Debug for LoginToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginToken")
            .field("forge", &self.forge)
            .field("host", &self.host)
            .field("client_id", &self.client_id)
            .field("access_token", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .field("refresh_token", &"<redacted>")
            .field("refresh_token_expires_at", &self.refresh_token_expires_at)
            .finish()
    }
}

/// Error answered by the OAuth endpoints.
#[derive(Deserialize, Debug)]
struct OAuthError {
    /// Error code.
    error: String,
    /// Human readable description of the error.
    error_description: Option<String>,
    /// New polling interval, with `slow_down`.
    interval: Option<u64>,
}

/// Answer of the OAuth endpoints: what was asked, or an error.
#[derive(Deserialize, Debug)]
#[serde(untagged)]
enum Response<T> {
    /// Successful answer.
    Ok(T),
    /// Error.
    Err(OAuthError),
}

/// Code for the user to authorize the device.
#[derive(Deserialize, Debug)]
struct DeviceAuthorization {
    /// Code identifying the device when polling.
    device_code: String,
    /// Code the user enters on the verification page.
    user_code: String,
    /// Page where the user enters the code.
    verification_uri: String,
    /// Seconds before the codes expire.
    expires_in: u64,
    /// Minimum number of seconds between two polls.
    #[serde(default = "default_interval")]
    interval: u64,
}

/// Polling interval when the forge gives none, as RFC 8628 says.
fn default_interval() -> u64 {
    5
}

/// Tokens given by the OAuth token endpoint.
#[derive(Deserialize)]
struct TokenAnswer {
    /// The access token.
    access_token: String,
    /// Seconds before the access token expires, if it does.
    expires_in: Option<i64>,
    /// Token to obtain a new access token.
    refresh_token: Option<String>,
    /// Seconds before the refresh token expires.
    refresh_token_expires_in: Option<i64>,
}

impl TokenAnswer {
    /// Convert the answer, received at `now`, into the tokens to store.
    fn into_login_token(
        self,
        forge: &Forge,
        host: &str,
        client_id: &str,
        now: Timestamp,
    ) -> LoginToken {
        let at = |seconds: Option<i64>| {
            seconds.and_then(|seconds| now.checked_add(seconds.seconds()).ok())
        };

        LoginToken {
            forge: forge.clone(),
            host: host.to_string(),
            client_id: client_id.to_string(),
            access_token: self.access_token,
            expires_at: at(self.expires_in),
            refresh_token: self.refresh_token,
            refresh_token_expires_at: at(self.refresh_token_expires_in),
        }
    }
}

/// Base URL of the OAuth endpoints of the host.
fn base_url(host: &str) -> String {
    std::env::var(URL_VARIABLE).unwrap_or_else(|_| format!("https://{host}"))
}

/// Send a form to an OAuth endpoint of the host, and parse the answer.
async fn post<T>(
    client: &reqwest::Client,
    host: &str,
    path: &str,
    form: &[(&str, &str)],
) -> Result<Response<T>, Box<dyn Error>>
where
    T: for<'de> Deserialize<'de>,
{
    let url = format!("{}/{path}", base_url(host));
    let answer = client
        .post(&url)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(form)
        .send()
        .await
        .map_err(|err| format!("Unable to reach {url}: {err}"))?;
    let status = answer.status();
    let body = answer
        .text()
        .await
        .map_err(|err| format!("Unable to read the answer of {url}: {err}"))?;

    serde_json::from_str(&body).map_err(|err| {
        format!("Unexpected answer of {url} ({status}): {err}: {body}").into()
    })
}

/// Explain an error of the OAuth endpoints.
fn describe(error: &OAuthError, client_id: &str) -> String {
    let description = error
        .error_description
        .as_deref()
        .map_or(String::new(), |d| format!(": {d}"));

    match error.error.as_str() {
        "device_flow_disabled" => format!(
            "The device flow is not enabled for the OAuth app {client_id}"
        ),
        "incorrect_client_credentials" => {
            format!("Unknown OAuth app {client_id}")
        }
        "expired_token" => {
            "The code expired before being entered, log in again".to_string()
        }
        "access_denied" => "The authorization was denied".to_string(),
        code => format!("Unable to log in ({code}){description}"),
    }
}

/// HTTP client for the OAuth endpoints.
fn client() -> Result<reqwest::Client, Box<dyn Error>> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("repo-tree/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

/// Log in to the host of the forge with the device flow of the OAuth app
/// `client_id`. `prompt` is given the page to open and the code to enter
/// there, to tell the user.
pub async fn device_login<F>(
    forge: &Forge,
    host: &str,
    client_id: &str,
    prompt: F,
) -> Result<LoginToken, Box<dyn Error>>
where
    F: FnOnce(&str, &str),
{
    let endpoints = endpoints(forge)?;
    let client = client()?;
    let code: DeviceAuthorization = match post(
        &client,
        host,
        endpoints.device,
        &[
            ("client_id", client_id),
            ("scope", scopes(forge, client_id)),
        ],
    )
    .await?
    {
        Response::Ok(code) => code,
        Response::Err(err) => return Err(describe(&err, client_id).into()),
    };

    prompt(&code.verification_uri, &code.user_code);

    let deadline =
        tokio::time::Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = code.interval;
    loop {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        if tokio::time::Instant::now() > deadline {
            return Err(
                "The code expired before being entered, log in again".into()
            );
        }

        match post::<TokenAnswer>(
            &client,
            host,
            endpoints.token,
            &[
                ("client_id", client_id),
                ("device_code", &code.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .await?
        {
            Response::Ok(answer) => {
                return Ok(answer.into_login_token(
                    forge,
                    host,
                    client_id,
                    Timestamp::now(),
                ));
            }
            Response::Err(err) => match err.error.as_str() {
                "authorization_pending" => (),
                "slow_down" => interval = err.interval.unwrap_or(interval + 5),
                _ => return Err(describe(&err, client_id).into()),
            },
        }
    }
}

/// The login token expired and cannot be renewed: logging in again is
/// needed.
#[derive(Debug, Error)]
#[error("{0}")]
pub struct LoginExpiredError(String);

impl LoginToken {
    /// Find out if the access token expired at `now`, or is about to: Git
    /// may use it for a while.
    pub fn is_expired(&self, now: Timestamp) -> bool {
        self.expires_at.is_some_and(|expires_at| {
            now.checked_add(EXPIRATION_MARGIN.seconds())
                .is_ok_and(|soon| soon >= expires_at)
        })
    }

    /// Obtain a new access token with the refresh token. The refresh token
    /// is renewed too: the former tokens are no longer valid.
    pub async fn refresh(&self) -> Result<Self, Box<dyn Error>> {
        let now = Timestamp::now();
        let refresh_token = match &self.refresh_token {
            Some(token)
                if self
                    .refresh_token_expires_at
                    .is_none_or(|expires_at| expires_at > now) =>
            {
                token
            }
            _ => {
                return Err(LoginExpiredError(
                    "The token expired and cannot be renewed".to_string(),
                )
                .into());
            }
        };

        match post::<TokenAnswer>(
            &client()?,
            &self.host,
            endpoints(&self.forge)?.token,
            &[
                ("client_id", &self.client_id),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ],
        )
        .await?
        {
            Response::Ok(answer) => Ok(answer.into_login_token(
                &self.forge,
                &self.host,
                &self.client_id,
                now,
            )),
            // GitHub, then GitLab.
            Response::Err(err)
                if err.error == "bad_refresh_token"
                    || err.error == "invalid_grant" =>
            {
                Err(LoginExpiredError(
                    "The token can no longer be renewed, it expired or was \
                     revoked"
                        .to_string(),
                )
                .into())
            }
            Response::Err(err) => Err(format!(
                "Unable to renew the token: {}",
                describe(&err, &self.client_id)
            )
            .into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expirations_are_computed_from_the_answer() {
        let now: Timestamp = "2026-01-01T00:00:00Z".parse().expect("valid");
        let answer: TokenAnswer = serde_json::from_str(
            r#"{"access_token": "ghu_a", "expires_in": 28800,
                "refresh_token": "ghr_b",
                "refresh_token_expires_in": 15897600,
                "token_type": "bearer", "scope": ""}"#,
        )
        .expect("valid answer");

        let token =
            answer.into_login_token(&Forge::GitHub, "github.com", "id", now);

        assert_eq!(
            token.expires_at,
            Some("2026-01-01T08:00:00Z".parse().expect("valid"))
        );
        assert_eq!(
            token.refresh_token_expires_at,
            Some("2026-07-04T00:00:00Z".parse().expect("valid"))
        );
        assert_eq!(token.refresh_token.as_deref(), Some("ghr_b"));
    }

    #[test]
    fn tokens_without_expiration() {
        let answer: TokenAnswer =
            serde_json::from_str(r#"{"access_token": "gho_a"}"#)
                .expect("valid answer");

        let token = answer.into_login_token(
            &Forge::GitHub,
            "github.com",
            "id",
            Timestamp::now(),
        );

        assert_eq!(token.expires_at, None);
        assert_eq!(token.refresh_token, None);
    }

    #[test]
    fn errors_are_recognized() {
        let answer: Response<TokenAnswer> = serde_json::from_str(
            r#"{"error": "authorization_pending",
                "error_description": "pending"}"#,
        )
        .expect("valid answer");

        assert!(matches!(
            answer,
            Response::Err(OAuthError { error, .. })
                if error == "authorization_pending"
        ));
    }

    #[test]
    fn tokens_expire_a_bit_early() {
        let token = LoginToken {
            forge: Forge::GitHub,
            host: "github.com".to_string(),
            client_id: "id".to_string(),
            access_token: "a".to_string(),
            expires_at: Some("2026-01-01T08:00:00Z".parse().expect("valid")),
            refresh_token: None,
            refresh_token_expires_at: None,
        };
        let at = |time: &str| time.parse::<Timestamp>().expect("valid");

        assert!(!token.is_expired(at("2026-01-01T07:54:59Z")));
        assert!(token.is_expired(at("2026-01-01T07:55:00Z")));
        assert!(token.is_expired(at("2026-01-01T09:00:00Z")));
        assert!(
            !LoginToken {
                expires_at: None,
                ..token
            }
            .is_expired(at("2100-01-01T00:00:00Z"))
        );
    }

    #[test]
    fn tokens_stored_before_gitlab_are_github_ones() {
        let token: LoginToken = toml::from_str(
            "host = 'github.com'\nclient_id = 'id'\naccess_token = 'a'\n",
        )
        .expect("valid token");

        assert_eq!(token.forge, Forge::GitHub);
    }

    #[test]
    fn device_code_without_interval_polls_every_5_seconds() {
        let code: DeviceAuthorization = serde_json::from_str(
            r#"{"device_code": "d", "user_code": "u",
                "verification_uri": "https://gitlab.com/oauth/device",
                "expires_in": 300}"#,
        )
        .expect("valid answer");

        assert_eq!(code.interval, 5);
    }

    #[test]
    fn scopes_of_the_forges() {
        assert_eq!(scopes(&Forge::GitLab, "id"), GITLAB_SCOPES);
        assert_eq!(scopes(&Forge::GitHub, "Iv23li"), GITHUB_APP_SCOPES);
        assert_eq!(scopes(&Forge::GitHub, "Ov23li"), OAUTH_APP_SCOPES);
        assert!(endpoints(&Forge::Forgejo).is_err());
    }

    #[test]
    fn github_apps_are_recognized() {
        assert!(is_github_app("Iv23liAbCdEf"));
        assert!(is_github_app("Iv1.0123456789abcdef"));
        assert!(!is_github_app(GITHUB_OAUTH_CLIENT_ID));
        assert!(!is_github_app("0123456789abcdef0123"));
    }

    #[test]
    fn tokens_are_redacted() {
        let token = LoginToken {
            forge: Forge::GitHub,
            host: "github.com".to_string(),
            client_id: "id".to_string(),
            access_token: "secret-access".to_string(),
            expires_at: None,
            refresh_token: Some("secret-refresh".to_string()),
            refresh_token_expires_at: None,
        };

        assert!(!format!("{token:?}").contains("secret"));
    }
}
