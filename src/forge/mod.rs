//! Interaction with the different forges.
pub mod forgejo;
pub mod github;
pub mod gitlab;
mod rest;

use std::collections::HashMap;
use std::error::Error;

use async_trait::async_trait;
use serde::Deserialize;
use serde::Serialize;

use crate::config::Config;
use crate::error::UnimplementedForgeApi;
use crate::error::UnknownRemoteHostError;
use crate::repo_id::RepoId;
use crate::secrets::Secrets;
use crate::ui::Ui;

/// The different supported forges.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Forge {
    /// GitHub forge,
    GitHub,
    /// GitLab forge,
    GitLab,
    /// Forgejo forge,
    Forgejo,
    /// Bitbucket forge.
    Bitbucket,
}

/// A repository, as the forge describes it.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ForgeRepository {
    /// Full name of the repository on the forge (`owner/name`).
    pub full_name: String,
    /// Whether the repository is archived.
    #[serde(default)]
    pub archived: bool,
    /// URL to clone the repository over HTTPS.
    #[serde(default)]
    pub clone_url: Option<String>,
    /// URL to clone the repository over SSH.
    #[serde(default)]
    pub ssh_url: Option<String>,
    /// Description of the repository.
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the repository is a fork.
    #[serde(default)]
    pub fork: bool,
    /// Repository it is a fork of. The search answers of GitHub tell whether
    /// a repository is a fork, but not of which one.
    #[serde(default)]
    pub parent: Option<Box<ForgeRepository>>,
}

/// All possible interactions we want to have with a forge API.
#[async_trait(?Send)]
pub trait ForgeApi {
    /// Get the repository named `name` (its path on the forge).
    async fn repository(
        &self,
        name: &str,
    ) -> Result<ForgeRepository, Box<dyn Error>>;

    /// Search the repositories matching `query`, in the syntax of the
    /// forge. An empty query lists the repositories the authenticated user
    /// can access.
    async fn search(
        &self,
        query: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>>;

    /// Archive the repository named `name`, or unarchive it, and get it as
    /// it is then.
    async fn set_archived(
        &self,
        name: &str,
        archived: bool,
    ) -> Result<ForgeRepository, Box<dyn Error>>;
}

impl Forge {
    /// Username the forge expects when authenticating to Git with a token,
    /// if it accepts one whatever the account is.
    pub fn token_username(&self) -> Option<&'static str> {
        match self {
            Self::GitHub => Some("x-access-token"),
            Self::GitLab => Some("oauth2"),
            Self::Bitbucket => Some("x-token-auth"),
            Self::Forgejo => None,
        }
    }

    /// Find out if rt can interact with the API of the forge.
    pub fn has_api(&self) -> bool {
        matches!(self, Self::GitHub | Self::GitLab | Self::Forgejo)
    }

    /// Hint on the queries the search of the forge takes.
    pub fn search_hint(&self) -> &'static str {
        match self {
            Self::GitHub => {
                "GitHub search syntax, empty to list your repositories"
            }
            Self::GitLab => "Project name or path, empty to list your projects",
            Self::Forgejo | Self::Bitbucket => {
                "Repository name, empty to list your repositories"
            }
        }
    }

    /// Get the struct implementing the `ForgeApi` for the forge at `host`,
    /// authenticated with `token` when there is one.
    pub fn api(
        &self,
        host: &str,
        token: Option<String>,
    ) -> Result<Box<dyn ForgeApi>, Box<dyn Error>> {
        match self {
            Self::GitHub => Ok(Box::new(github::GitHubApi::new(host, token)?)),
            Self::GitLab => Ok(Box::new(gitlab::GitLabApi::new(host, token)?)),
            Self::Forgejo => {
                Ok(Box::new(forgejo::ForgejoApi::new(host, token)?))
            }
            Self::Bitbucket => {
                Err(Box::new(UnimplementedForgeApi(format!("{self:?}"))))
            }
        }
    }
}

/// Access to the forges during one command: the API clients, authenticated
/// with the API token of the identity of each repository, and the answers
/// already obtained, so that a repository is asked for once.
#[derive(Default)]
pub struct Forges {
    /// Secrets, loaded when a token is first needed.
    secrets: Option<Secrets>,
    /// API clients, by host and identifier of the token they use.
    apis: HashMap<(String, Option<String>), Box<dyn ForgeApi>>,
    /// Repositories obtained from the forges, by host and name.
    repositories: HashMap<(String, String), ForgeRepository>,
    /// API used for every host, whatever the configuration. Only set by the
    /// tests.
    api_override: Option<Box<dyn ForgeApi>>,
}

impl Forges {
    /// Build the access to the forges using `api` for every host.
    #[cfg(test)]
    pub fn with_api(api: Box<dyn ForgeApi>) -> Self {
        Self {
            api_override: Some(api),
            ..Self::default()
        }
    }

    /// Find out if rt can ask the forge of the repository about it. `false`
    /// when the repository has no remote or its host no forge, an
    /// [`UnimplementedForgeApi`] error when rt cannot use the API of its
    /// forge.
    pub fn has_api(
        &self,
        config: &Config,
        repo_id: &RepoId,
    ) -> Result<bool, Box<dyn Error>> {
        if self.api_override.is_some() {
            return Ok(repo_id.remote.is_some());
        }

        let Some(remote) = &repo_id.remote else {
            return Ok(false);
        };
        let remote_host = config
            .get_remote_host(&remote.host_url)
            .ok_or_else(|| UnknownRemoteHostError(remote.host_url.clone()))?;

        match &remote_host.info.forge {
            Some(forge) if forge.has_api() => Ok(true),
            Some(forge) => {
                Err(Box::new(UnimplementedForgeApi(format!("{forge:?}"))))
            }
            None => Ok(false),
        }
    }

    /// Get the API of the forge of the repository, authenticated with the
    /// API token the identity of the repository uses for its host.
    /// `repo_id` may have an empty name to designate the host only.
    pub async fn api(
        &mut self,
        ui: &Ui<'_>,
        config: &Config,
        repo_id: &RepoId,
    ) -> Result<&dyn ForgeApi, Box<dyn Error>> {
        if let Some(api) = &self.api_override {
            return Ok(api.as_ref());
        }

        let host = &repo_id
            .remote
            .as_ref()
            .ok_or_else(|| {
                format!("{} has no remote, it is on no forge", repo_id.name)
            })?
            .host_url;
        let forge = config.forge(host).ok_or_else(|| {
            format!("No forge is configured for the host {host}")
        })?;
        let identity = config.identities.resolve(repo_id);
        let token_id = identity
            .as_ref()
            .and_then(|identity| identity.tokens.get(host))
            .and_then(|tokens| tokens.api.clone());
        let key = (host.clone(), token_id);

        if !self.apis.contains_key(&key) {
            let token = match identity.as_ref().filter(|_| key.1.is_some()) {
                Some(identity) => {
                    let secrets = match &mut self.secrets {
                        Some(secrets) => secrets,
                        None => self.secrets.insert(Secrets::load(ui)?),
                    };
                    secrets
                        .api_token(identity, host)
                        .await?
                        .map(ToString::to_string)
                }
                None => None,
            };
            let api = forge.api(host, token)?;
            self.apis.insert(key.clone(), api);
        }

        Ok(self
            .apis
            .get(&key)
            .expect("the API client was just inserted")
            .as_ref())
    }

    /// Search the repositories of the forge of `host` matching `query`, with
    /// the API token the identities use for the host itself. The answers are
    /// kept, so that getting one of them asks the forge no more, except for
    /// the forks.
    pub async fn search(
        &mut self,
        ui: &Ui<'_>,
        config: &Config,
        host: &str,
        query: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        let repositories = self
            .api(ui, config, &RepoId::host_only(host))
            .await?
            .search(query)
            .await
            .map_err(|err| format!("Unable to search {host}: {err}"))?;

        // The forks are asked for again, to know their parent.
        for repository in repositories.iter().filter(|found| !found.fork) {
            self.repositories.insert(
                (host.to_string(), repository.full_name.clone()),
                repository.clone(),
            );
        }

        Ok(repositories)
    }

    /// Archive the repository on its forge, or unarchive it, keeping the
    /// answer of the forge as the repository.
    pub async fn set_archived(
        &mut self,
        ui: &Ui<'_>,
        config: &Config,
        repo_id: &RepoId,
        archived: bool,
    ) -> Result<&ForgeRepository, Box<dyn Error>> {
        let repository = self
            .api(ui, config, repo_id)
            .await?
            .set_archived(&repo_id.name, archived)
            .await
            .map_err(|err| {
                format!(
                    "Unable to {} {} on its forge: {err}",
                    if archived { "archive" } else { "unarchive" },
                    repo_id.display(config)
                )
            })?;
        let host = repo_id
            .remote
            .as_ref()
            .map_or(String::new(), |remote| remote.host_url.clone());
        let key = (host, repo_id.name.clone());
        self.repositories.insert(key.clone(), repository);

        Ok(self
            .repositories
            .get(&key)
            .expect("the repository was just inserted"))
    }

    /// Get the repository as the forge of its host describes it. Asked to
    /// the forge once per command.
    pub async fn repository(
        &mut self,
        ui: &Ui<'_>,
        config: &Config,
        repo_id: &RepoId,
    ) -> Result<&ForgeRepository, Box<dyn Error>> {
        let host = repo_id
            .remote
            .as_ref()
            .map_or(String::new(), |remote| remote.host_url.clone());
        let key = (host, repo_id.name.clone());

        if !self.repositories.contains_key(&key) {
            let repository = self
                .api(ui, config, repo_id)
                .await?
                .repository(&repo_id.name)
                .await
                .map_err(|err| {
                    format!(
                        "Unable to get {} from its forge: {err}",
                        repo_id.display(config)
                    )
                })?;
            // A renamed repository is then asked for under its new name.
            if repository.full_name != repo_id.name {
                self.repositories.insert(
                    (key.0.clone(), repository.full_name.clone()),
                    repository.clone(),
                );
            }
            self.repositories.insert(key.clone(), repository);
        }

        Ok(self
            .repositories
            .get(&key)
            .expect("the repository was just inserted"))
    }
}
