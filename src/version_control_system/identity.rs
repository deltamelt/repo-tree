//! Translation of an identity into the configuration of the version control
//! systems.
use std::fmt::Display;

use crate::config::ResolvedIdentity;
use crate::config::SignOn;
use crate::config::Signing;
use crate::config::SigningBackend;
use crate::config::SigningMode;

/// Jujutsu revset of the commits to sign on push: our own unsigned commits.
const JJ_SIGN_ON_PUSH: &str = "~signed() & mine()";

/// Jujutsu revset to sign no commit on push.
const JJ_NO_SIGN_ON_PUSH: &str = "none()";

/// A configuration value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigValue {
    /// Text value.
    String(String),
    /// Boolean value.
    Bool(bool),
}

impl Display for ConfigValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::String(value) => write!(f, "{value:?}"),
            Self::Bool(value) => write!(f, "{value}"),
        }
    }
}

/// A configuration key and the value an identity requires for it, `None`
/// when the key must not be set in the repository.
pub type Setting = (&'static str, Option<ConfigValue>);

/// A configuration value of a repository which differs from the identity it
/// should use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigChange {
    /// Version control system the configuration belongs to (`jj` or `git`).
    pub vcs: &'static str,
    /// Configuration key.
    pub key: &'static str,
    /// Value currently set in the repository configuration, if any.
    pub current: Option<ConfigValue>,
    /// Value the identity requires, `None` to unset the key.
    pub expected: Option<ConfigValue>,
}

/// Format an optional configuration value.
fn display_value(value: Option<&ConfigValue>) -> String {
    value.map_or_else(|| "unset".to_string(), ToString::to_string)
}

impl Display for ConfigChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {}: {} -> {}",
            self.vcs,
            self.key,
            display_value(self.current.as_ref()),
            display_value(self.expected.as_ref())
        )
    }
}

/// Shortcut to build a text configuration value.
fn string(value: &str) -> ConfigValue {
    ConfigValue::String(value.to_string())
}

/// Get the Jujutsu configuration the identity requires.
pub fn jujutsu_settings(identity: &ResolvedIdentity) -> Vec<Setting> {
    let (behavior, backend, key, sign_on_push) = match &identity.signing {
        Signing::Mode(SigningMode::None) => (
            Some(string("drop")),
            None,
            None,
            Some(string(JJ_NO_SIGN_ON_PUSH)),
        ),
        Signing::Mode(SigningMode::User) => (None, None, None, None),
        Signing::Enabled(signing) => {
            let (behavior, sign_on_push) = match signing.on {
                SignOn::Commit => ("own", JJ_NO_SIGN_ON_PUSH),
                SignOn::Push => ("drop", JJ_SIGN_ON_PUSH),
            };
            (
                Some(string(behavior)),
                Some(string(match signing.backend {
                    SigningBackend::Gpg => "gpg",
                    SigningBackend::Ssh => "ssh",
                    SigningBackend::Gpgsm => "gpgsm",
                })),
                Some(string(&signing.key)),
                Some(string(sign_on_push)),
            )
        }
    };

    vec![
        ("user.name", Some(string(&identity.name))),
        ("user.email", Some(string(&identity.email))),
        ("signing.behavior", behavior),
        ("signing.backend", backend),
        ("signing.key", key),
        ("revsets.git-sign-on-push", sign_on_push),
    ]
}

/// Get the Git configuration the identity requires. Git has no signing on
/// push, the commits are then signed at commit time.
pub fn git_settings(identity: &ResolvedIdentity) -> Vec<Setting> {
    let (sign, format, key) = match &identity.signing {
        Signing::Mode(SigningMode::None) => {
            (Some(ConfigValue::Bool(false)), None, None)
        }
        Signing::Mode(SigningMode::User) => (None, None, None),
        Signing::Enabled(signing) => (
            Some(ConfigValue::Bool(true)),
            Some(string(match signing.backend {
                SigningBackend::Gpg => "openpgp",
                SigningBackend::Ssh => "ssh",
                SigningBackend::Gpgsm => "x509",
            })),
            Some(string(&signing.key)),
        ),
    };

    vec![
        ("user.name", Some(string(&identity.name))),
        ("user.email", Some(string(&identity.email))),
        ("commit.gpgsign", sign),
        ("gpg.format", format),
        ("user.signingkey", key),
    ]
}

/// Compare the settings an identity requires with the values `current`
/// reads from the repository configuration. `current` gets the key and the
/// expected value, to read the value with the same type.
pub fn changes<F>(
    vcs: &'static str,
    settings: Vec<Setting>,
    mut current: F,
) -> Vec<ConfigChange>
where
    F: FnMut(&str, Option<&ConfigValue>) -> Option<ConfigValue>,
{
    settings
        .into_iter()
        .filter_map(|(key, expected)| {
            let current = current(key, expected.as_ref());
            (current != expected).then_some(ConfigChange {
                vcs,
                key,
                current,
                expected,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::config::SigningKey;

    /// Build an identity with the given signing configuration.
    fn identity(signing: Signing) -> ResolvedIdentity {
        ResolvedIdentity {
            sources: vec!["default".to_string()],
            name: "Name".to_string(),
            email: "name@example.com".to_string(),
            signing,
            tokens: BTreeMap::new(),
        }
    }

    /// Build a signing configuration.
    fn signing(backend: SigningBackend, on: SignOn) -> Signing {
        Signing::Enabled(SigningKey {
            backend,
            key: "KEY".to_string(),
            on,
        })
    }

    /// Format the settings to compare them easily.
    fn format(settings: &[Setting]) -> Vec<String> {
        settings
            .iter()
            .map(|(k, v)| format!("{k}={}", display_value(v.as_ref())))
            .collect()
    }

    #[test]
    fn author() {
        let identity = identity(Signing::Mode(SigningMode::User));

        assert_eq!(
            format(&jujutsu_settings(&identity)[..2]),
            ["user.name=\"Name\"", "user.email=\"name@example.com\""]
        );
        assert_eq!(
            format(&git_settings(&identity)[..2]),
            ["user.name=\"Name\"", "user.email=\"name@example.com\""]
        );
    }

    #[test]
    fn signing_from_the_user_configuration() {
        let identity = identity(Signing::Mode(SigningMode::User));

        assert_eq!(
            format(&jujutsu_settings(&identity)[2..]),
            [
                "signing.behavior=unset",
                "signing.backend=unset",
                "signing.key=unset",
                "revsets.git-sign-on-push=unset",
            ]
        );
        assert_eq!(
            format(&git_settings(&identity)[2..]),
            [
                "commit.gpgsign=unset",
                "gpg.format=unset",
                "user.signingkey=unset"
            ]
        );
    }

    #[test]
    fn signing_disabled() {
        let identity = identity(Signing::Mode(SigningMode::None));

        assert_eq!(
            format(&jujutsu_settings(&identity)[2..]),
            [
                "signing.behavior=\"drop\"",
                "signing.backend=unset",
                "signing.key=unset",
                "revsets.git-sign-on-push=\"none()\"",
            ]
        );
        assert_eq!(
            format(&git_settings(&identity)[2..]),
            [
                "commit.gpgsign=false",
                "gpg.format=unset",
                "user.signingkey=unset"
            ]
        );
    }

    #[test]
    fn sign_on_commit() {
        let identity = identity(signing(SigningBackend::Ssh, SignOn::Commit));

        assert_eq!(
            format(&jujutsu_settings(&identity)[2..]),
            [
                "signing.behavior=\"own\"",
                "signing.backend=\"ssh\"",
                "signing.key=\"KEY\"",
                "revsets.git-sign-on-push=\"none()\"",
            ]
        );
        assert_eq!(
            format(&git_settings(&identity)[2..]),
            [
                "commit.gpgsign=true",
                "gpg.format=\"ssh\"",
                "user.signingkey=\"KEY\""
            ]
        );
    }

    #[test]
    fn sign_on_push() {
        let identity = identity(signing(SigningBackend::Gpgsm, SignOn::Push));

        assert_eq!(
            format(&jujutsu_settings(&identity)[2..]),
            [
                "signing.behavior=\"drop\"",
                "signing.backend=\"gpgsm\"",
                "signing.key=\"KEY\"",
                "revsets.git-sign-on-push=\"~signed() & mine()\"",
            ]
        );
        assert_eq!(
            format(&git_settings(&identity)[2..]),
            [
                "commit.gpgsign=true",
                "gpg.format=\"x509\"",
                "user.signingkey=\"KEY\""
            ]
        );
    }

    #[test]
    fn only_differences_are_changes() {
        let changes = changes(
            "jj",
            jujutsu_settings(&identity(Signing::Mode(SigningMode::User))),
            |key, _| match key {
                "user.name" => Some(string("Name")),
                "signing.key" => Some(string("OLD")),
                _ => None,
            },
        );

        assert_eq!(
            changes,
            [
                ConfigChange {
                    vcs: "jj",
                    key: "user.email",
                    current: None,
                    expected: Some(string("name@example.com")),
                },
                ConfigChange {
                    vcs: "jj",
                    key: "signing.key",
                    current: Some(string("OLD")),
                    expected: None,
                }
            ]
        );
    }
}
