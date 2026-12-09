//! Functions related to interact with a Git VCS.
mod command;
pub mod config;
pub mod prompt;
mod status;
pub mod submodules;
use std::error::Error;
use std::path::Path;
use std::path::PathBuf;

use command::GitCommand;
pub use status::GitStatus;
pub use status::SubmoduleStatus;
pub use status::status;
pub use submodules::SubmoduleInfo;

use super::VcsRemote;
use super::VcsRepository;
use super::VcsWorkspace;
use super::identity::ConfigChange;
use crate::config::Config;
use crate::config::ResolvedIdentity;
use crate::error::NotImplementedError;
use crate::prompt::Prompt;
use crate::repo_state::RepoState;
use crate::repository::Workspace;

/// Get the remote URL of the repository to use to organize the repository
/// within the repo tree. This would be either the origin remote or the first
/// defined remote.
pub fn get_remote_url_repo(
    repo: &git2::Repository,
) -> Result<(PathBuf, Option<String>), git2::Error> {
    Ok((
        repo.path().join("config"),
        repo.find_remote("origin")
            .map_or(
                match repo.remotes()?.get(0)? {
                    Some(name) => Some(repo.find_remote(name)?),
                    None => None,
                },
                Some,
            )
            .and_then(|r| r.url().ok().map(String::from)),
    ))
}

/// Interact with a Git repository.
pub struct GitVcs<'repo_tree> {
    /// Path to the root of the Git repository.
    workspace: &'repo_tree Workspace,
}

impl<'repo_tree> GitVcs<'repo_tree> {
    /// Create a new `GitVcs` structure.
    pub fn new(workspace: &'repo_tree Workspace) -> Self {
        Self { workspace }
    }

    /// Get the `git2::Repository` structure associated with the repository.
    fn get_repository(&self) -> Result<git2::Repository, Box<dyn Error>> {
        Ok(git2::Repository::discover(self.workspace.path())?)
    }
}

impl VcsRepository for GitVcs<'_> {
    fn get_remote_url(
        &self,
    ) -> Result<(PathBuf, Option<String>), Box<dyn Error>> {
        Ok(get_remote_url_repo(&self.get_repository()?)?)
    }

    fn get_workspace_store(&self) -> Result<Option<PathBuf>, Box<dyn Error>> {
        Ok(None)
    }

    fn get_remotes(&self) -> Result<Vec<VcsRemote>, Box<dyn Error>> {
        let repo = self.get_repository()?;
        Ok(repo
            .remotes()?
            .iter()
            .filter_map(|name| {
                let Ok(Some(name)) = name else {
                    return None;
                };
                let remote = repo
                    .find_remote(name)
                    .ok()
                    .and_then(|r| r.url().ok().map(String::from));

                remote.map(|r| VcsRemote {
                    name: name.to_string(),
                    url: r,
                })
            })
            .collect())
    }

    fn clone(
        &self,
        remote_url: &str,
        identity: Option<&ResolvedIdentity>,
    ) -> Result<(), Box<dyn Error>> {
        GitCommand::global()?
            .arg("clone")
            .arg(remote_url)
            .arg(self.workspace.path())
            .status()?;

        if let Some(identity) = identity {
            self.apply_config(&self.identity_changes(identity)?)?;
        }

        GitCommand::repo(self.workspace.path())?
            .arg("submodule")
            .arg("update")
            .arg("--recursive")
            .arg("--init")
            .status()
    }

    fn fetch(&self, quiet: bool) -> Result<(), Box<dyn Error>> {
        let mut command = GitCommand::repo(self.workspace.path())?;

        command.arg("fetch").arg("--prune-tags").arg("--force");

        if quiet {
            command.arg("--quiet");
        }

        command.status()
    }

    fn prompt(
        &self,
        config: &Config,
        prompt: &mut Prompt<'_>,
    ) -> Result<(), Box<dyn Error>> {
        prompt::prompt(config, prompt, self.workspace.path(), false)
    }

    fn get_repo_state(&self) -> Result<RepoState, Box<dyn Error>> {
        Err(Box::new(NotImplementedError(
            "Repository state for Git Version Control System".to_string(),
        )))
    }

    fn get_workspace(&self) -> Result<Option<VcsWorkspace>, Box<dyn Error>> {
        Err(Box::new(NotImplementedError(
            "Workspace / worktree interaction not for Git Version Control \
             System"
                .to_string(),
        )))
    }

    fn add_workspace(
        &self,
        _name: &str,
        _destination: &Path,
    ) -> Result<(), Box<dyn Error>> {
        Err(Box::new(NotImplementedError(
            "Workspace / worktree interaction not for Git Version Control \
             System"
                .to_string(),
        )))
    }

    fn remove_workspace(&self, _config: &Config) -> Result<(), Box<dyn Error>> {
        Err(Box::new(NotImplementedError(
            "Workspace / worktree interaction not for Git Version Control \
             System"
                .to_string(),
        )))
    }

    fn forget_missing_workspaces(
        &self,
    ) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
        // Workspaces are not supported, there is nothing to forget.
        Ok(Vec::new())
    }

    fn identity_changes(
        &self,
        identity: &ResolvedIdentity,
    ) -> Result<Vec<ConfigChange>, Box<dyn Error>> {
        config::identity_changes(&self.get_repository()?, identity)
    }

    fn apply_config(
        &self,
        changes: &[ConfigChange],
    ) -> Result<(), Box<dyn Error>> {
        config::apply(&self.get_repository()?, changes)
    }

    fn move_workspaces(
        &self,
        moves: &[(PathBuf, PathBuf)],
    ) -> Result<(), Box<dyn Error>> {
        // Worktrees are not supported, a repository is a single directory.
        super::rename_dirs(moves).1
    }
}
