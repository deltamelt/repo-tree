//! Interaction with the different forges.
pub mod forgejo;
pub mod github;
pub mod gitlab;
mod rest;

use std::collections::HashMap;
use std::error::Error;
use std::io::IsTerminal;
use std::rc::Rc;

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream;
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

    /// List all the repositories of `owner`, the user or organization (the
    /// group for GitLab) owning them. The forks are not described
    /// completely: their parent is unknown.
    async fn list_owner(
        &self,
        _owner: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        Err(Box::new(UnimplementedForgeApi(
            "listing the repositories of an owner".to_string(),
        )))
    }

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
    apis: HashMap<ApiKey, Rc<dyn ForgeApi>>,
    /// Repositories obtained from the forges, by host and name.
    repositories: HashMap<(String, String), ForgeRepository>,
    /// Failures to get a repository, by host and name, so that it is not
    /// asked for again.
    failures: HashMap<(String, String), String>,
    /// API used for every host, whatever the configuration. Only set by the
    /// tests.
    api_override: Option<Rc<dyn ForgeApi>>,
}

/// Host and identifier of the API token of an API client.
type ApiKey = (String, Option<String>);

/// Number of requests sent at once to the forges.
const CONCURRENT_REQUESTS: usize = 8;

/// Number of repositories of an owner from which listing all of them is
/// worth more than asking for each.
const MIN_REPOSITORIES_TO_LIST: usize = 2;

/// Repositories of the same owner, to be asked to the same API client.
struct OwnerGroup {
    /// API client of the owner.
    api: Rc<dyn ForgeApi>,
    /// Names of the repositories, in the form the forge is asked for.
    names: Vec<String>,
}

impl Forges {
    /// Build the access to the forges using `api` for every host.
    #[cfg(test)]
    pub fn with_api(api: Box<dyn ForgeApi>) -> Self {
        Self {
            api_override: Some(Rc::from(api)),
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
        let (key, _) = self.api_handle(ui, config, repo_id).await?;

        Ok(match &self.api_override {
            Some(api) => api.as_ref(),
            None => self
                .apis
                .get(&key)
                .expect("the API client was just inserted")
                .as_ref(),
        })
    }

    /// Get the key of the API of the forge of the repository, and a handle
    /// on it that does not borrow `self`.
    async fn api_handle(
        &mut self,
        ui: &Ui<'_>,
        config: &Config,
        repo_id: &RepoId,
    ) -> Result<(ApiKey, Rc<dyn ForgeApi>), Box<dyn Error>> {
        if let Some(api) = &self.api_override {
            return Ok(((String::new(), None), Rc::clone(api)));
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
            let api: Rc<dyn ForgeApi> = Rc::from(forge.api(host, token)?);
            self.apis.insert(key.clone(), api);
        }

        let api = Rc::clone(
            self.apis
                .get(&key)
                .expect("the API client was just inserted"),
        );

        Ok((key, api))
    }

    /// Get the repositories of `repo_ids` from their forges with as few
    /// requests as possible, so that [`Self::repository`] does not ask for
    /// them one by one: the repositories sharing an owner are listed at
    /// once, and the others asked for concurrently. The repositories whose
    /// forge cannot be asked are ignored, and the failures are kept for
    /// [`Self::repository`] to report. The forks are described without their
    /// parent.
    pub async fn prefetch(
        &mut self,
        ui: &Ui<'_>,
        config: &Config,
        repo_ids: &[&RepoId],
    ) {
        let mut groups: HashMap<(ApiKey, String), OwnerGroup> = HashMap::new();
        let mut hosts = HashMap::new();

        for repo_id in repo_ids {
            if !self.has_api(config, repo_id).unwrap_or(false) {
                continue;
            }
            let host = repo_id
                .remote
                .as_ref()
                .map_or(String::new(), |remote| remote.host_url.clone());
            if self.is_known(&host, &repo_id.name) {
                continue;
            }
            let Some((owner, _)) = repo_id.name.split_once('/') else {
                continue;
            };
            let Ok((key, api)) = self.api_handle(ui, config, repo_id).await
            else {
                continue;
            };

            hosts.insert(key.clone(), host);
            groups
                .entry((key, owner.to_string()))
                .or_insert_with(|| OwnerGroup {
                    api,
                    names: Vec::new(),
                })
                .names
                .push(repo_id.name.clone());
        }

        let progress = std::io::stderr().is_terminal();
        let total = groups.len();
        let to_list: Vec<_> = groups
            .iter()
            .filter(|(_, group)| group.names.len() >= MIN_REPOSITORIES_TO_LIST)
            .map(|((key, owner), group)| {
                (key.clone(), owner.clone(), Rc::clone(&group.api))
            })
            .collect();
        let mut listed = stream::iter(to_list)
            .map(|(key, owner, api)| async move {
                let result = api.list_owner(&owner).await;
                (key, owner, result)
            })
            .buffer_unordered(CONCURRENT_REQUESTS);
        let mut done = 0;

        while let Some((key, owner, result)) = listed.next().await {
            done += 1;
            if progress {
                ui.clear_and_print_current_line(format!(
                    "Listing the repositories of the owners ({done}/{total}): \
                     {owner}"
                ));
            }
            // The repositories not listed are asked for one by one.
            if let Ok(repositories) = result {
                self.keep_listed(
                    &hosts[&key],
                    &groups[&(key, owner)],
                    repositories,
                );
            }
        }
        drop(listed);
        if progress {
            ui.clear_current_line();
        }

        self.ask_missing(ui, &groups, &hosts).await;
    }

    /// Ask the forges concurrently for the repositories of the `groups`
    /// which are not known yet.
    async fn ask_missing(
        &mut self,
        ui: &Ui<'_>,
        groups: &HashMap<(ApiKey, String), OwnerGroup>,
        hosts: &HashMap<ApiKey, String>,
    ) {
        let progress = std::io::stderr().is_terminal();
        let missing: Vec<_> = groups
            .iter()
            .flat_map(|((key, _), group)| {
                group
                    .names
                    .iter()
                    .filter(|name| !self.is_known(&hosts[key], name))
                    .map(|name| {
                        (
                            hosts[key].clone(),
                            name.clone(),
                            Rc::clone(&group.api),
                        )
                    })
            })
            .collect();
        let total = missing.len();
        let mut asked = stream::iter(missing)
            .map(|(host, name, api)| async move {
                let result = api.repository(&name).await;
                (host, name, result)
            })
            .buffer_unordered(CONCURRENT_REQUESTS);
        let mut done = 0;

        while let Some((host, name, result)) = asked.next().await {
            done += 1;
            if progress {
                ui.clear_and_print_current_line(format!(
                    "Asking the forges for the other repositories \
                     ({done}/{total}): {name}"
                ));
            }
            match result {
                Ok(repository) => self.keep(&host, &name, repository),
                Err(err) => {
                    self.failures.insert((host, name), err.to_string());
                }
            }
        }
        if progress {
            ui.clear_current_line();
        }
    }

    /// Find out if the repository is already obtained, or failed to be.
    fn is_known(&self, host: &str, name: &str) -> bool {
        let key = (host.to_string(), name.to_string());

        self.repositories.contains_key(&key) || self.failures.contains_key(&key)
    }

    /// Keep the `repositories` listed for an owner, for the repositories of
    /// the `group` they describe. The forges ignore the case of the names:
    /// the repository is kept under the name it is asked for.
    fn keep_listed(
        &mut self,
        host: &str,
        group: &OwnerGroup,
        repositories: Vec<ForgeRepository>,
    ) {
        let by_name: HashMap<String, ForgeRepository> = repositories
            .into_iter()
            .map(|repository| (repository.full_name.to_lowercase(), repository))
            .collect();

        for name in &group.names {
            if let Some(repository) = by_name.get(&name.to_lowercase()) {
                self.keep(host, name, repository.clone());
            }
        }
    }

    /// Keep the `repository` the forge answers for `name`, and under its
    /// own name too if it was renamed.
    fn keep(&mut self, host: &str, name: &str, repository: ForgeRepository) {
        if repository.full_name != name {
            self.repositories.insert(
                (host.to_string(), repository.full_name.clone()),
                repository.clone(),
            );
        }
        self.repositories
            .insert((host.to_string(), name.to_string()), repository);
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

        if let Some(failure) = self.failures.get(&key) {
            return Err(format!(
                "Unable to get {} from its forge: {failure}",
                repo_id.display(config)
            )
            .into());
        }

        if !self.repositories.contains_key(&key) {
            let repository = match self
                .api(ui, config, repo_id)
                .await?
                .repository(&repo_id.name)
                .await
            {
                Ok(repository) => repository,
                Err(err) => {
                    self.failures.insert(key.clone(), err.to_string());
                    return Err(format!(
                        "Unable to get {} from its forge: {err}",
                        repo_id.display(config)
                    )
                    .into());
                }
            };
            // A renamed repository is then asked for under its new name.
            self.keep(&key.0, &repo_id.name, repository);
        }

        Ok(self
            .repositories
            .get(&key)
            .expect("the repository was just inserted"))
    }
}
