//! Git credential helper, giving Git the token of the identity of the
//! repository it fetches from or pushes to.
//!
//! See <https://git-scm.com/docs/gitcredentials> for the protocol.
use std::error::Error;
use std::io::BufRead;
use std::io::Write;

use clap::Args;
use clap::ValueEnum;

use crate::cli::get_cwd;
use crate::config::Config;
use crate::config::ResolvedIdentity;
use crate::oauth::TokenStore;
use crate::oauth::is_github_app;
use crate::repo_id::Remote;
use crate::repo_id::RepoId;
use crate::repository::Repository;
use crate::secrets::GitCredential;
use crate::secrets::Secrets;
use crate::ui::Ui;
use crate::ui_hint;

/// Host of the GitHub gists, which are reached with the `github.com` tokens.
pub const GITHUB_GIST_HOST: &str = "gist.github.com";

/// Host of GitHub.
pub const GITHUB_HOST: &str = "github.com";

/// Operations Git asks a credential helper for.
#[derive(Clone, ValueEnum)]
enum Operation {
    /// Get the credentials.
    Get,
    /// Store credentials which worked. rt does not store anything.
    Store,
    /// Erase credentials which did not work. rt tells why they may have
    /// been rejected.
    Erase,
}

/// Git credential helper: give Git the token of the identity of the
/// repository. Called by Git, see `rt identity setup-git`.
#[derive(Args)]
pub struct CredentialArgs {
    /// Operation Git asks for.
    operation: Operation,
}

/// Attributes of a credential request relevant to find the identity.
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    /// Protocol (`https`).
    protocol: Option<String>,
    /// Host, with the port if any.
    host: Option<String>,
    /// Path of the repository, given when `credential.useHttpPath` is set.
    path: Option<String>,
}

impl Request {
    /// Read a request: `key=value` lines up to an empty line or the end of
    /// the input.
    fn read<R: BufRead>(input: R) -> Result<Self, Box<dyn Error>> {
        let mut ret = Self::default();

        for line in input.lines() {
            let line = line?;
            if line.is_empty() {
                break;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(
                    format!("Invalid credential request: {line}").into()
                );
            };
            let value = Some(value.to_string());
            match key {
                "protocol" => ret.protocol = value,
                "host" => ret.host = value,
                "path" => ret.path = value,
                _ => (),
            }
        }

        Ok(ret)
    }

    /// Get the identifier of the repository the request is for. Without the
    /// path, use the repository of the current directory if it is on the
    /// same host, otherwise the host only.
    fn repo_id(&self, ui: &Ui<'_>, config: &Config) -> Option<RepoId> {
        let protocol = self.protocol.as_deref()?;
        let host = self.host.as_deref()?;
        let host_url = host.split_once(':').map_or(host, |(h, _)| h);

        // Gists have no owner in their path, use the identity of GitHub
        // itself.
        if host_url == GITHUB_GIST_HOST {
            return Some(RepoId {
                remote: Some(Remote {
                    url: format!("{protocol}://{GITHUB_HOST}"),
                    host_url: GITHUB_HOST.to_string(),
                }),
                name: String::new(),
            });
        }

        if let Some(path) = &self.path {
            return RepoId::from_remote_url(&format!(
                "{protocol}://{host}/{path}"
            ))
            .ok();
        }

        if let Ok(repository) =
            Repository::discover_silent(config, &get_cwd(ui))
            && repository
                .id
                .remote
                .as_ref()
                .is_some_and(|r| r.host_url == host_url)
        {
            return Some(repository.id);
        }

        Some(RepoId {
            remote: Some(Remote {
                url: format!("{protocol}://{host}"),
                host_url: host_url.to_string(),
            }),
            name: String::new(),
        })
    }
}

/// Write the credentials in answer to a `get` request.
fn write_credential<W: Write>(
    mut output: W,
    credential: &GitCredential<'_>,
) -> Result<(), Box<dyn Error>> {
    if credential.username.contains('\n') || credential.password.contains('\n')
    {
        return Err("Credentials cannot contain a new line".into());
    }

    write!(
        output,
        "username={}\npassword={}\n",
        credential.username, credential.password
    )?;
    Ok(())
}

/// Read a request and find the identity it uses, with the host it is for.
/// `None` when rt has no identity for it.
fn identity(
    ui: &Ui<'_>,
    config: &Config,
) -> Result<Option<(ResolvedIdentity, String)>, Box<dyn Error>> {
    let request = Request::read(std::io::stdin().lock())?;

    if request.protocol.as_deref() != Some("https") {
        return Ok(None);
    }

    let Some(repo_id) = request.repo_id(ui, config) else {
        return Ok(None);
    };
    let Some(identity) = config.identities.resolve(&repo_id) else {
        return Ok(None);
    };

    Ok(repo_id.remote.map(|remote| (identity, remote.host_url)))
}

/// Answer a `get` request.
async fn get(ui: &Ui<'_>, config: &Config) -> Result<(), Box<dyn Error>> {
    let Some((identity, host)) = identity(ui, config)? else {
        return Ok(());
    };
    let mut secrets = Secrets::load(ui)?;

    if let Some(credential) = secrets
        .git_credential(&identity, &host, config.forge(&host))
        .await?
    {
        write_credential(std::io::stdout().lock(), &credential)?;
    }

    Ok(())
}

/// Answer an `erase` request: Git rejected the token rt gave, tell what to
/// do about it. rt does not erase anything.
fn erase(ui: &Ui<'_>, config: &Config) -> Result<(), Box<dyn Error>> {
    let Some((identity, host)) = identity(ui, config)? else {
        return Ok(());
    };
    let Some(id) = identity.tokens.get(&host).and_then(|t| t.git.as_ref())
    else {
        return Ok(());
    };

    if let Some(token) = TokenStore::load()?.get(id) {
        let host_arg = if host == GITHUB_HOST {
            String::new()
        } else {
            format!(" --host {host}")
        };
        let organizations = if is_github_app(&token.client_id) {
            "The GitHub App must be installed on the organization or the \
             repository first, ask one of its owners"
                .to_string()
        } else {
            format!(
                "The organizations restricting the access of OAuth apps must \
                 approve rt first, request it on \
                 https://{host}/settings/connections/applications/{}",
                token.client_id
            )
        };
        ui_hint!(
            ui,
            "{host} rejected the token \"{id}\". Log in again with `rt \
             identity login {id}{host_arg}`. {organizations}"
        );
    } else {
        ui_hint!(
            ui,
            "{host} rejected the token \"{id}\" of {}: check it is still \
             valid and has access to the repository",
            Secrets::path()?.display()
        );
    }

    Ok(())
}

/// Execute the `rt credential` command.
pub async fn run(ui: &Ui<'_>, config: &Config, args: &CredentialArgs) -> i32 {
    let result = match args.operation {
        Operation::Get => get(ui, config).await,
        Operation::Erase => erase(ui, config),
        // Git tells the credentials worked. rt gave them from its own
        // files, there is nothing to store.
        Operation::Store => Ok(()),
    };

    match result {
        Ok(()) => 0,
        Err(err) => {
            ui.error(err);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_request() {
        let input = concat!(
            "protocol=https\n",
            "host=github.com\n",
            "path=company/repo.git\n",
            "wwwauth[]=Basic\n",
            "\n",
            "ignored=after\n",
        );
        let request = Request::read(input.as_bytes()).expect("valid request");

        assert_eq!(
            request,
            Request {
                protocol: Some("https".to_string()),
                host: Some("github.com".to_string()),
                path: Some("company/repo.git".to_string()),
            }
        );
    }

    #[test]
    fn invalid_request() {
        assert!(Request::read("protocol https\n".as_bytes()).is_err());
    }

    #[test]
    fn repo_id_from_path() {
        let config = Config::test_default();
        let ui = Ui::new(&config);
        let request = Request {
            protocol: Some("https".to_string()),
            host: Some("github.com:443".to_string()),
            path: Some("company/repo.git".to_string()),
        };
        let repo_id = request.repo_id(&ui, &config).expect("valid request");

        assert_eq!(repo_id.name, "company/repo");
        assert_eq!(
            repo_id.remote.expect("has a remote").host_url,
            "github.com"
        );
    }

    #[test]
    fn gist_uses_the_github_identity() {
        let config = Config::test_default();
        let ui = Ui::new(&config);
        let request = Request {
            protocol: Some("https".to_string()),
            host: Some("gist.github.com".to_string()),
            path: Some("0123456789abcdef.git".to_string()),
        };
        let repo_id = request.repo_id(&ui, &config).expect("valid request");

        assert_eq!(repo_id.name, "");
        assert_eq!(
            repo_id.remote.expect("has a remote").host_url,
            "github.com"
        );
    }

    #[test]
    fn credential_output() {
        let mut output = Vec::new();
        write_credential(
            &mut output,
            &GitCredential {
                username: "user",
                password: "token",
            },
        )
        .expect("valid credential");

        assert_eq!(output, b"username=user\npassword=token\n");
    }

    #[test]
    fn credential_with_new_line() {
        let result = write_credential(
            Vec::new(),
            &GitCredential {
                username: "user",
                password: "token\nhost=evil.com",
            },
        );

        assert!(result.is_err());
    }
}
