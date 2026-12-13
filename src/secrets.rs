//! Secrets used to authenticate to the forges. They are stored apart from
//! the configuration, in `secrets.toml` next to `config.toml`, so that the
//! configuration can be shared and the secrets protected on their own. The
//! tokens obtained with `rt identity login` are used the same way.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Debug;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::Deserialize;
use thiserror::Error;

use crate::cli::credential::GITHUB_HOST;
use crate::config::ResolvedIdentity;
use crate::config::config_dir;
use crate::forge::Forge;
use crate::oauth::LoginExpiredError;
use crate::oauth::LoginToken;
use crate::oauth::TokenStore;
use crate::ui::Ui;
use crate::ui_warning;

#[derive(Debug, Error)]
#[error("Missing the secret \"{0}\" in {1}")]
/// A secret referenced by the configuration is not in the secrets file.
pub struct MissingSecretError(pub String, pub String);

/// A token, with the username to authenticate with it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Secret {
    /// Username to authenticate with. Defaults to the one the forge expects
    /// with a token, if it has one.
    #[serde(default)]
    pub username: Option<String>,

    /// The token.
    pub token: String,
}

impl Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("username", &self.username)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// Credentials for Git to fetch and push over HTTPS.
#[derive(PartialEq, Eq)]
pub struct GitCredential<'secrets> {
    /// Username to authenticate with.
    pub username: &'secrets str,
    /// Token to use as password.
    pub password: &'secrets str,
}

impl Debug for GitCredential<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitCredential")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// A token found from its identifier, in the secrets file or among the
/// tokens obtained by logging in.
#[derive(Clone, Copy)]
struct Token<'secrets> {
    /// Username to authenticate with, if not the default one of the forge.
    username: Option<&'secrets str>,
    /// The token.
    token: &'secrets str,
}

/// The secrets, by identifier.
#[derive(Default)]
pub struct Secrets {
    /// Secrets of the secrets file.
    file: BTreeMap<String, Secret>,
    /// Tokens obtained by logging in.
    logins: TokenStore,
}

impl Secrets {
    /// Path to the secrets file.
    pub fn path() -> Result<PathBuf, Box<dyn Error>> {
        Ok(config_dir()?.join("secrets.toml"))
    }

    /// Load the secrets file, warning when other users can read it.
    pub fn load(ui: &Ui<'_>) -> Result<Self, Box<dyn Error>> {
        let path = Self::path()?;

        let file = if path.is_file() {
            let mode = fs::metadata(&path)?.permissions().mode();
            if mode & 0o077 != 0 {
                ui_warning!(
                    ui,
                    "{} can be accessed by other users, restrict it with \
                     chmod 600",
                    path.display()
                );
            }

            toml::from_str(&fs::read_to_string(&path)?).map_err(|err| {
                format!("Unable to parse {}: {err}", path.display())
            })?
        } else {
            BTreeMap::new()
        };

        Ok(Self {
            file,
            logins: TokenStore::load()?,
        })
    }

    /// Whether the secrets file defines the secret.
    pub fn in_file(&self, id: &str) -> bool {
        self.file.contains_key(id)
    }

    /// Get the token to use for the host from its identifier.
    fn get(&self, id: &str, host: &str) -> Result<Token<'_>, Box<dyn Error>> {
        /// Display a path, or what it is when it is unknown.
        fn display(
            path: Result<PathBuf, Box<dyn Error>>,
            what: &str,
        ) -> String {
            path.map_or(what.to_string(), |p| p.display().to_string())
        }

        match (self.file.get(id), self.logins.get(id)) {
            (Some(_), Some(_)) => Err(format!(
                "The token \"{id}\" is both in {} and {}, rename the one of \
                 the secrets file",
                display(Self::path(), "the secrets file"),
                display(TokenStore::path(), "the tokens of rt identity login"),
            )
            .into()),
            (Some(secret), None) => Ok(Token {
                username: secret.username.as_deref(),
                token: &secret.token,
            }),
            (None, Some(login)) if login.host == host => Ok(Token {
                username: None,
                token: &login.access_token,
            }),
            (None, Some(login)) => Err(format!(
                "The token \"{id}\" was obtained from {}, it cannot be used \
                 for {host}",
                login.host
            )
            .into()),
            (None, None) => Err(MissingSecretError(
                id.to_string(),
                display(Self::path(), "the secrets file"),
            )
            .into()),
        }
    }

    /// Renew the login token `id` if it expired, storing the new tokens.
    async fn renew(&mut self, id: &str) -> Result<(), Box<dyn Error>> {
        let expired = |token: &LoginToken| token.is_expired(Timestamp::now());

        if !self.logins.get(id).is_some_and(expired) {
            return Ok(());
        }

        let mut locked = TokenStore::lock()?;
        // Another rt process may have renewed it while waiting for the lock.
        if let Some(token) = locked.store.get(id).filter(|t| expired(t)) {
            let renewed = token.refresh().await.map_err(|err| {
                if err.is::<LoginExpiredError>() {
                    let host = if token.host == GITHUB_HOST {
                        String::new()
                    } else {
                        format!(" --host {}", token.host)
                    };
                    format!(
                        "{err}: log in again with `rt identity login \
                         {id}{host}`"
                    )
                } else {
                    format!("Unable to renew the token \"{id}\": {err}")
                }
            })?;
            locked.store.insert(id, renewed);
            locked.save()?;
        }
        self.logins = locked.into_store();

        Ok(())
    }

    /// Get the credentials Git should use for the host with the identity.
    /// `None` when the identity has no Git token for the host. An expired
    /// login token is renewed.
    pub async fn git_credential(
        &mut self,
        identity: &ResolvedIdentity,
        host: &str,
        forge: Option<&Forge>,
    ) -> Result<Option<GitCredential<'_>>, Box<dyn Error>> {
        let Some(id) = identity.tokens.get(host).and_then(|t| t.git.as_ref())
        else {
            return Ok(None);
        };
        self.renew(id).await?;
        let secret = self.get(id, host)?;
        let username = match secret.username {
            Some(username) => username,
            None => forge.and_then(Forge::token_username).ok_or_else(|| {
                format!(
                    "The secret \"{id}\" needs a username: the forge of \
                     {host} has no default username for tokens"
                )
            })?,
        };

        Ok(Some(GitCredential {
            username,
            password: secret.token,
        }))
    }

    /// Get the token to access the API of the forge of the host with the
    /// identity. `None` when the identity has no API token for the host. An
    /// expired login token is renewed.
    pub async fn api_token(
        &mut self,
        identity: &ResolvedIdentity,
        host: &str,
    ) -> Result<Option<&str>, Box<dyn Error>> {
        let Some(id) = identity.tokens.get(host).and_then(|t| t.api.as_ref())
        else {
            return Ok(None);
        };
        self.renew(id).await?;

        Ok(Some(self.get(id, host)?.token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Signing;
    use crate::config::SigningMode;
    use crate::config::Tokens;

    /// Parse the secrets used by the tests.
    fn secrets() -> Secrets {
        let mut logins = TokenStore::default();
        logins.insert(
            "login",
            LoginToken {
                forge: crate::forge::Forge::GitHub,
                host: "github.com".to_string(),
                client_id: "id".to_string(),
                access_token: "login-token".to_string(),
                expires_at: None,
                refresh_token: None,
                refresh_token_expires_at: None,
            },
        );
        let file = toml::from_str(
            r#"
            [github]
            token = "github-token"

            [forgejo]
            username = "me"
            token = "forgejo-token"

            [anonymous]
            token = "anonymous-token"
            "#,
        )
        .expect("valid secrets");

        Secrets { file, logins }
    }

    /// Build an identity using the given Git token for the host.
    fn identity(host: &str, git: &str) -> ResolvedIdentity {
        ResolvedIdentity {
            sources: vec!["default".to_string()],
            name: "Name".to_string(),
            email: "name@example.com".to_string(),
            signing: Signing::Mode(SigningMode::None),
            tokens: BTreeMap::from([(
                host.to_string(),
                Tokens {
                    git: Some(git.to_string()),
                    api: None,
                },
            )]),
        }
    }

    #[tokio::test]
    async fn forge_default_username() {
        let mut secrets = secrets();
        let credential = secrets
            .git_credential(
                &identity("github.com", "github"),
                "github.com",
                Some(&Forge::GitHub),
            )
            .await
            .expect("secret exists");

        assert_eq!(
            credential,
            Some(GitCredential {
                username: "x-access-token",
                password: "github-token",
            })
        );
    }

    #[tokio::test]
    async fn explicit_username() {
        let mut secrets = secrets();
        let credential = secrets
            .git_credential(
                &identity("codeberg.org", "forgejo"),
                "codeberg.org",
                Some(&Forge::Forgejo),
            )
            .await
            .expect("secret exists");

        assert_eq!(
            credential,
            Some(GitCredential {
                username: "me",
                password: "forgejo-token",
            })
        );
    }

    #[tokio::test]
    async fn token_only_for_its_host() {
        let mut secrets = secrets();
        let credential = secrets
            .git_credential(
                &identity("github.com", "github"),
                "gitlab.com",
                Some(&Forge::GitLab),
            )
            .await
            .expect("no secret needed");

        assert_eq!(credential, None);
    }

    #[tokio::test]
    async fn missing_username() {
        let mut secrets = secrets();
        let result = secrets
            .git_credential(
                &identity("git.example.com", "anonymous"),
                "git.example.com",
                None,
            )
            .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn missing_secret() {
        let mut secrets = secrets();
        let result = secrets
            .git_credential(
                &identity("github.com", "unknown"),
                "github.com",
                Some(&Forge::GitHub),
            )
            .await;

        assert!(
            result
                .err()
                .is_some_and(|err| err.to_string().contains("\"unknown\""))
        );
    }

    #[tokio::test]
    async fn api_token() {
        let mut secrets = secrets();
        let mut identity = identity("github.com", "unknown");
        identity
            .tokens
            .get_mut("github.com")
            .expect("tokens for github.com")
            .api = Some("github".to_string());

        assert_eq!(
            secrets
                .api_token(&identity, "github.com")
                .await
                .expect("secret exists"),
            Some("github-token")
        );
        assert_eq!(
            secrets
                .api_token(&identity, "gitlab.com")
                .await
                .expect("no secret needed"),
            None
        );
    }

    #[tokio::test]
    async fn login_token() {
        let mut secrets = secrets();
        let credential = secrets
            .git_credential(
                &identity("github.com", "login"),
                "github.com",
                Some(&Forge::GitHub),
            )
            .await
            .expect("token exists");

        assert_eq!(
            credential,
            Some(GitCredential {
                username: "x-access-token",
                password: "login-token",
            })
        );
    }

    #[tokio::test]
    async fn login_token_only_for_its_host() {
        let mut secrets = secrets();
        let result = secrets
            .git_credential(
                &identity("gitlab.com", "login"),
                "gitlab.com",
                Some(&Forge::GitLab),
            )
            .await;

        assert!(
            result
                .err()
                .is_some_and(|err| err.to_string().contains("github.com"))
        );
    }

    #[tokio::test]
    async fn token_in_both_files_is_refused() {
        let mut secrets = secrets();
        secrets.logins.insert(
            "github",
            secrets.logins.get("login").expect("login exists").clone(),
        );

        assert!(
            secrets
                .git_credential(
                    &identity("github.com", "github"),
                    "github.com",
                    Some(&Forge::GitHub),
                )
                .await
                .is_err()
        );
    }

    #[test]
    fn token_is_not_printed() {
        assert!(
            !format!("{:?}", secrets().file.get("github"))
                .contains("github-token")
        );
    }
}
