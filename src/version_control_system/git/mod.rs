//! Functions related to interact with a Git VCS.
mod command;
pub mod config;
pub mod prompt;
mod status;
pub mod submodules;
pub mod worktree;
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
        // The configuration of a worktree is the one of the repository.
        repo.commondir().join("config"),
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

/// Get the root of the main worktree of the repository `root` belongs to.
fn main_root(root: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let common_dir = worktree::common_dir(root)?;

    Ok(common_dir
        .parent()
        .ok_or_else(|| {
            format!("Unexpected Git directory {}", common_dir.display())
        })?
        .to_path_buf())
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
        // Git adds an entry in this directory for each worktree. It only
        // exists once a worktree has been added.
        let worktrees =
            worktree::common_dir(self.workspace.path())?.join("worktrees");

        Ok(worktrees.is_dir().then_some(worktrees))
    }

    fn common_dir(&self) -> Result<PathBuf, Box<dyn Error>> {
        worktree::common_dir(self.workspace.path())
    }

    fn workspace_name(&self) -> Result<Option<String>, Box<dyn Error>> {
        Ok(worktree::name(self.workspace.path()))
    }

    fn list_workspaces(&self) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
        worktree::list(&worktree::common_dir(self.workspace.path())?)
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

    fn add_remote(&self, name: &str, url: &str) -> Result<(), Box<dyn Error>> {
        GitCommand::repo(self.workspace.path())?
            .arg("remote")
            .arg("add")
            .arg(name)
            .arg(url)
            .status()?;
        GitCommand::repo(self.workspace.path())?
            .arg("fetch")
            .arg(name)
            .status()
    }

    fn set_remote_url(
        &self,
        name: &str,
        url: &str,
    ) -> Result<(), Box<dyn Error>> {
        Ok(self.get_repository()?.remote_set_url(name, url)?)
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
        // The main worktree has no name.
        Ok(
            worktree::name(self.workspace.path()).map(|name| VcsWorkspace {
                name,
                path: self.workspace.path().clone(),
            }),
        )
    }

    fn add_workspace(
        &self,
        _name: &str,
        destination: &Path,
    ) -> Result<(), Box<dyn Error>> {
        worktree::add(self.workspace.path(), destination)
    }

    fn remove_workspace(&self, config: &Config) -> Result<(), Box<dyn Error>> {
        let path = self.workspace.path();

        if !worktree::is_linked(path) {
            return Err(format!(
                "{} is the main worktree of the repository",
                path.display()
            )
            .into());
        }

        worktree::remove(&main_root(path)?, path)?;
        self.workspace.rm_empty_parents(config)?;

        Ok(())
    }

    fn forget_missing_workspaces(
        &self,
    ) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
        worktree::prune(self.workspace.path())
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
        // Read the worktrees before moving anything, from their former
        // location.
        let main_root = main_root(self.workspace.path())?;
        let worktrees =
            worktree::list(&worktree::common_dir(self.workspace.path())?)?;

        let (done, result) = super::rename_dirs(moves);
        if done.is_empty() || worktrees.is_empty() {
            return result;
        }

        let main_root = super::relocate(&done, &main_root);
        let paths: Vec<PathBuf> = worktrees
            .iter()
            .map(|w| super::relocate(&done, &w.path))
            .collect();
        worktree::repair(&main_root, &paths)?;

        result
    }
}
