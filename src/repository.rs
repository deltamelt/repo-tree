//! Representation of a repository.
use std::error::Error;
use std::fs::remove_dir;
use std::fs::remove_dir_all;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::Deserialize;
use serde::Serialize;

use crate::config::Config;
use crate::config::ResolvedIdentity;
use crate::error::NoRepositoryError;
use crate::forge::Forges;
use crate::repo_id::ExpectedTreeStrategy;
use crate::repo_id::RepoId;
use crate::tree_space::TreeSpace;
use crate::ui::Ui;
use crate::ui_warning;
use crate::utils::get_last_modified;
use crate::version_control_system::VcsRepository;
use crate::version_control_system::VersionControlSystem;
use crate::version_control_system::git::SubmoduleInfo;
use crate::version_control_system::git::{self};
use crate::version_control_system::identity::ConfigChange;

/// Metadata about a file which, when modified, invalidates the cached
/// information about the repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackedFile {
    /// Path to the file.
    file: PathBuf,
    /// Last time the file was modified.
    last_modified: Timestamp,
}

impl TrackedFile {
    /// Create a new `TrackedFile` structure.
    pub fn new(file: PathBuf) -> Result<Self, Box<dyn Error>> {
        let last_modified = get_last_modified(&file)?;

        Ok(Self {
            file,
            last_modified,
        })
    }

    /// Does the file have been modified compared to the `last_modified` value
    /// we have.
    pub fn has_been_modified(&self) -> Result<bool, Box<dyn Error>> {
        Ok(self.last_modified != get_last_modified(&self.file)?)
    }
}

/// A workspace of a repository: one of the directories where its files are
/// checked out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// Path to the root of the workspace.
    path: PathBuf,
    /// Tree-space the workspace is located in, `None` when it is outside of
    /// the tree-spaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tree_space: Option<TreeSpace>,
    /// Name of the workspace, `None` for the main workspace of the
    /// repository, which holds the files of the version control system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

impl Workspace {
    /// Create a new workspace.
    pub fn new(
        tree_space: Option<TreeSpace>,
        path: PathBuf,
        name: Option<String>,
    ) -> Self {
        Self {
            path,
            tree_space,
            name,
        }
    }

    /// Is the workspace the main workspace of its repository?
    pub fn is_main(&self) -> bool {
        self.name.is_none()
    }

    /// Get the name of the workspace, `None` for the main workspace.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Get the tree-space associated with the workspace if applicable.
    pub fn tree_space(&self) -> Option<&TreeSpace> {
        self.tree_space.as_ref()
    }

    /// Get the path to the workspace.
    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// Remove the workspace directory, then its parent directories left empty,
    /// up to the tree-space directory containing it (or the repo tree root for
    /// a workspace outside any tree-space).
    pub fn rm(&self, config: &Config) -> io::Result<()> {
        remove_dir_all(self.path())?;
        self.rm_empty_parents(config)?;

        Ok(())
    }

    /// Remove the parent directories of the workspace left empty, up to the
    /// tree-space directory containing it (or the repo tree root for a
    /// workspace outside any tree-space).
    pub fn rm_empty_parents(&self, config: &Config) -> io::Result<()> {
        let stop = match &self.tree_space {
            Some(tree_space) => {
                config.root.join(tree_space.category(config).dir_name())
            }
            None => config.root.clone(),
        };

        remove_empty_parents(self.path(), &stop)?;

        Ok(())
    }
}

/// Remove the parent directories of `path` left empty, up to `stop`, which is
/// kept. Nothing is removed if `path` is not within `stop`. Returns the
/// removed directories.
pub fn remove_empty_parents(
    path: &Path,
    stop: &Path,
) -> io::Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    let mut dir = path.parent();
    while let Some(current) = dir
        && current.starts_with(stop)
        && current != stop
    {
        // Already removed along with another directory.
        if !current.exists() {
            dir = current.parent();
            continue;
        }
        if current.read_dir()?.next().is_some() {
            break;
        }
        remove_dir(current)?;
        removed.push(current.to_path_buf());
        dir = current.parent();
    }

    Ok(removed)
}

/// Identity a repository should use, and how its configuration differs.
pub struct IdentityStatus {
    /// Identity the repository should use.
    pub identity: ResolvedIdentity,
    /// Changes the repository configuration needs to use the identity.
    pub changes: Vec<ConfigChange>,
}

/// Representation of a repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Repository {
    /// Paths to the different workspaces in the repo tree for that repository.
    pub workspaces: Vec<Workspace>,
    /// Identifier of the repository.
    pub id: RepoId,
    /// Type of version control system the repository uses.
    pub vcs: VersionControlSystem,
    /// Boolean indicating if the repository is a git submodule or not.
    pub is_submodule: bool,
    /// File containing the remote information.
    remote_config: TrackedFile,
    /// File the version control system updates when a workspace is added, if
    /// it has one.
    workspace_store: Option<TrackedFile>,
    /// Directory of the version control system shared by all the workspaces
    /// of the repository, which tells them apart from another clone.
    common_dir: PathBuf,
}

impl Repository {
    /// Search for a repository at the given path without printing any warning
    /// about the repository location.
    pub fn discover_silent(
        config: &Config,
        path: &Path,
    ) -> Result<Self, Box<dyn Error>> {
        let mut current_path = Some(path);

        while let Some(root) = current_path {
            match Self::try_new(config, root) {
                Ok(repo) => {
                    return Ok(repo);
                }
                Err(err) => {
                    if err.downcast_ref::<NoRepositoryError>().is_none() {
                        return Err(err);
                    }
                }
            }
            current_path = root.parent();
        }

        Err(Box::new(NoRepositoryError(path.to_path_buf())))
    }

    /// Search for a repository at the given path.
    pub async fn discover(
        ui: &mut Ui<'_>,
        config: &Config,
        path: &Path,
        strategy: ExpectedTreeStrategy,
    ) -> Result<Self, Box<dyn Error>> {
        let repository = Self::discover_silent(config, path)?;
        let workspace = repository.get_latest_workspace();

        if let Some(expected_root) = repository
            .expected_root(
                ui,
                config,
                &mut Forges::default(),
                workspace,
                strategy,
            )
            .await?
        {
            let root = workspace.path();

            if root != &expected_root && !config.should_be_ignored(root) {
                ui_warning!(
                    ui,
                    "⚠️Unexpected location for the repository {}. Currently \
                     in \"{}\" should be in \"{}\". Run `{}` to fix it.",
                    repository.id.name,
                    root.display(),
                    expected_root.display(),
                    if root.starts_with(&config.root) {
                        "rt clean".to_string()
                    } else {
                        format!("rt insert \"{}\"", root.display())
                    }
                );
            }
        }
        Ok(repository)
    }

    /// Try loading a repository which root is the one provided.
    pub fn try_new(
        config: &Config,
        root: &Path,
    ) -> Result<Repository, Box<dyn Error>> {
        if let Some((vcs, is_submodule)) = VersionControlSystem::try_new(root) {
            let mut workspace = Workspace::new(
                TreeSpace::from_path(config, root),
                root.to_path_buf(),
                None,
            );
            let (remote_config, id, workspace_store, common_dir, name) = {
                let vcs_repo = vcs.get_repo(&workspace);
                let (remote_config, remote_url) = vcs_repo.get_remote_url()?;
                (
                    remote_config,
                    RepoId::from_repo(&root, remote_url.as_ref())?,
                    vcs_repo
                        .get_workspace_store()?
                        .map(TrackedFile::new)
                        .transpose()?,
                    vcs_repo.common_dir()?,
                    vcs_repo.workspace_name()?,
                )
            };
            workspace.name = name;

            Ok(Self {
                workspaces: Vec::from([workspace]),
                id,
                vcs,
                is_submodule,
                remote_config: TrackedFile::new(remote_config)?,
                workspace_store,
                common_dir,
            })
        } else {
            Err(Box::new(NoRepositoryError(root.to_path_buf())))
        }
    }
}

impl Repository {
    /// Find out if the remote configuration of the repository changed, or if
    /// a workspace has been added or removed since the repository was loaded.
    pub fn has_been_modified(&self) -> bool {
        self.remote_config.has_been_modified().unwrap_or(true)
            || self
                .workspace_store
                .as_ref()
                .is_some_and(|f| f.has_been_modified().unwrap_or(true))
            || self.workspaces.iter().any(|w| !w.path().exists())
    }

    /// Find out if `other` is a workspace of the same repository, rather
    /// than another clone of it.
    pub fn is_same_repository(&self, other: &Self) -> bool {
        self.id == other.id && self.common_dir == other.common_dir
    }

    /// Add the workspaces of `other`, a workspace of the same repository. The
    /// main workspace stays first.
    pub fn add_workspace(&mut self, other: Self) {
        self.workspaces.extend(other.workspaces);
        self.workspaces.sort_by_key(|w| !w.is_main());
    }

    /// Find out if the repository has the specified workspace.
    fn has_workspace(&self, workspace: &Workspace) -> bool {
        self.workspaces.iter().any(|w| w == workspace)
    }

    /// Get the workspace named `name`.
    pub fn get_named_workspace(&self, name: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.name() == Some(name))
    }

    /// Get the main workspace of the repository. Without main workspace,
    /// which happens for a repository found from one of its other workspaces,
    /// get the first workspace.
    pub fn get_main_workspace(&self) -> &Workspace {
        self.workspaces
            .iter()
            .find(|w| w.is_main())
            .or_else(|| self.workspaces.first())
            .expect("a repository always has at least one workspace")
    }

    /// Get the workspace which has been added to the repository last. Should
    /// correspond to the last workspace discovered for that repository.
    pub fn get_latest_workspace(&self) -> &Workspace {
        self.workspaces
            .iter()
            .last()
            .expect("Must have at least 1 element")
    }

    /// Get the tree-space the repository should be in. A submodule has to be
    /// at its place within its main repository, so there is none for it.
    // TODO: Cache the result of that function. This might do API access which
    // we should not have to do uselessly multiple times.
    pub async fn expected_tree(
        &self,
        ui: &mut Ui<'_>,
        config: &Config,
        forges: &mut Forges,
        strategy: ExpectedTreeStrategy,
    ) -> Result<Option<TreeSpace>, Box<dyn Error>> {
        if self.is_submodule {
            return Ok(None);
        }

        Ok(Some(
            self.id
                .expected_tree(
                    ui,
                    config,
                    forges,
                    Some(self.get_main_workspace().path()),
                    strategy,
                )
                .await?,
        ))
    }

    /// Get the identifier of the repository as its forge names it, when it
    /// differs from the one of its remote URL: the repository was renamed
    /// or transferred on the forge. The forge is only asked with the
    /// [`ExpectedTreeStrategy::Exact`] strategy.
    pub async fn renamed_id(
        &self,
        ui: &Ui<'_>,
        config: &Config,
        forges: &mut Forges,
        strategy: ExpectedTreeStrategy,
    ) -> Result<Option<RepoId>, Box<dyn Error>> {
        if self.is_submodule
            || !matches!(strategy, ExpectedTreeStrategy::Exact)
            // Forges rt cannot ask are reported by `RepoId::expected_tree()`.
            || !forges.has_api(config, &self.id).unwrap_or(false)
        {
            return Ok(None);
        }

        let full_name =
            &forges.repository(ui, config, &self.id).await?.full_name;

        Ok(if full_name == &self.id.name {
            None
        } else {
            Some(self.id.renamed(full_name)?)
        })
    }

    /// Get the expected path to the root of the workspace within the repo
    /// tree. If the repository is a submodule then, it has to be at its place
    /// within its main repository and therefore we return None. With the
    /// [`ExpectedTreeStrategy::Exact`] strategy, the location follows the
    /// name of the repository on its forge.
    pub async fn expected_root(
        &self,
        ui: &mut Ui<'_>,
        config: &Config,
        forges: &mut Forges,
        workspace: &Workspace,
        strategy: ExpectedTreeStrategy,
    ) -> Result<Option<PathBuf>, Box<dyn Error>> {
        assert!(self.has_workspace(workspace));
        if self.is_submodule {
            return Ok(None);
        }

        let renamed = self.renamed_id(ui, config, forges, strategy).await?;
        let id = renamed.as_ref().unwrap_or(&self.id);

        self.expected_tree(ui, config, forges, strategy)
            .await?
            .map(|tree_space| {
                tree_space.workspace_location(config, id, workspace.name())
            })
            .transpose()
    }

    /// Point the remote of the repository to the URL of `renamed`, the
    /// identifier of the repository on its forge.
    pub fn follow_rename(
        &self,
        workspace: &Workspace,
        renamed: &RepoId,
    ) -> Result<(), Box<dyn Error>> {
        let (Some(current), Some(new)) = (&self.id.remote, &renamed.remote)
        else {
            return Err(format!(
                "{} has no remote to rename",
                workspace.path().display()
            )
            .into());
        };
        let vcs = self.get_vcs_repo(workspace);
        let remote = vcs
            .get_remotes()?
            .into_iter()
            .find(|remote| remote.url == current.url)
            .ok_or_else(|| {
                format!(
                    "No remote of {} has the URL {}",
                    workspace.path().display(),
                    current.url
                )
            })?;

        vcs.set_remote_url(&remote.name, &new.url)
    }

    /// Get the git submodules present in the repository.
    pub fn submodules(
        &self,
        workspace: &Workspace,
    ) -> Result<Vec<SubmoduleInfo>, Box<dyn Error>> {
        assert!(self.has_workspace(workspace));

        Ok(if self.vcs.is_git() {
            git::submodules::get(workspace.path(), self.id.remote.as_ref())?
        } else {
            Vec::new()
        })
    }

    /// Get the struct to use to interact with the version control system of the
    /// repository.
    pub fn get_vcs_repo<'workspace>(
        &self,
        workspace: &'workspace Workspace,
    ) -> Box<dyn VcsRepository + 'workspace> {
        assert!(self.has_workspace(workspace));

        self.vcs.get_repo(workspace)
    }

    /// Add the workspace `name` to the repository, next to its main
    /// workspace. Returns the path of the new workspace.
    pub fn add_named_workspace(
        &self,
        config: &Config,
        name: &str,
    ) -> Result<PathBuf, Box<dyn Error>> {
        let main = self.get_main_workspace();
        let Some(tree_space) = main
            .tree_space()
            .filter(|tree_space| tree_space.has_workspaces())
        else {
            return Err(format!(
                "The repository {} must be in the {} tree-space to have \
                 workspaces",
                self.id.name,
                TreeSpace::Dev.name(config)
            )
            .into());
        };
        if self.get_named_workspace(name).is_some() {
            return Err(format!(
                "The repository {} already has a workspace named {name}",
                self.id.name
            )
            .into());
        }
        let destination =
            tree_space.workspace_location(config, &self.id, Some(name))?;

        self.get_vcs_repo(main).add_workspace(name, &destination)?;

        Ok(destination)
    }

    /// Get the identity the repository should use, and the changes its
    /// configuration needs to use it. `None` when no identity is configured.
    pub fn identity_changes(
        &self,
        config: &Config,
    ) -> Result<Option<IdentityStatus>, Box<dyn Error>> {
        let Some(identity) = config.identities.resolve(&self.id) else {
            return Ok(None);
        };
        // The configuration is shared by all the workspaces.
        let Some(workspace) = self.workspaces.first() else {
            return Ok(None);
        };

        let changes =
            self.get_vcs_repo(workspace).identity_changes(&identity)?;

        Ok(Some(IdentityStatus { identity, changes }))
    }

    /// Track again the files the repository depends on, after rt changed
    /// them itself, so that its own changes do not make the cache look
    /// outdated.
    pub fn update_tracked_files(&mut self) -> Result<(), Box<dyn Error>> {
        self.remote_config = TrackedFile::new(self.remote_config.file.clone())?;
        Ok(())
    }

    /// Set the identity the repository should use in its configuration.
    /// Return the changes made.
    pub fn apply_identity(
        &self,
        config: &Config,
    ) -> Result<Vec<ConfigChange>, Box<dyn Error>> {
        let Some(IdentityStatus { changes, .. }) =
            self.identity_changes(config)?
        else {
            return Ok(Vec::new());
        };
        let Some(workspace) = self.workspaces.first() else {
            return Ok(Vec::new());
        };

        if !changes.is_empty() {
            self.get_vcs_repo(workspace).apply_config(&changes)?;
        }

        Ok(changes)
    }
}

#[cfg(test)]
impl Repository {
    /// Create a repository for tests, without reading anything on disk.
    pub fn for_test(
        id: RepoId,
        vcs: VersionControlSystem,
        workspaces: Vec<Workspace>,
    ) -> Self {
        Self {
            workspaces,
            id,
            vcs,
            is_submodule: false,
            remote_config: TrackedFile {
                file: PathBuf::from("/nonexistent/config"),
                last_modified: Timestamp::UNIX_EPOCH,
            },
            workspace_store: None,
            common_dir: PathBuf::from("/nonexistent/common"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use pollster::FutureExt;

    use super::*;

    /// Configuration whose root is a new temporary directory.
    fn config() -> (tempfile::TempDir, Config) {
        let dir = tempfile::tempdir().expect("cannot create directory");
        let mut config = Config::test_default();
        config.root = dir.path().to_path_buf();
        (dir, config)
    }

    /// Create the directories `paths` in the root of `config`.
    fn create_dirs(config: &Config, paths: &[&str]) {
        for path in paths {
            fs::create_dir_all(config.root.join(path))
                .expect("cannot create directory");
        }
    }

    #[test]
    fn rm_removes_empty_parents_up_to_the_tree_space() {
        let (_dir, config) = config();
        create_dirs(&config, &["dev/test/owner/repo/ws/src", "dev/other"]);
        let workspace = Workspace::new(
            Some(TreeSpace::Dev),
            config.root.join("dev/test/owner/repo/ws"),
            Some("ws".into()),
        );

        workspace.rm(&config).expect("removable workspace");

        assert!(!config.root.join("dev/test").exists());
        assert!(config.root.join("dev/other").is_dir());
    }

    #[test]
    fn rm_keeps_the_tree_space_directory() {
        let (_dir, config) = config();
        create_dirs(&config, &["dev/test/owner/repo/default"]);
        let workspace = Workspace::new(
            Some(TreeSpace::Dev),
            config.root.join("dev/test/owner/repo/default"),
            None,
        );

        workspace.rm(&config).expect("removable workspace");

        assert!(config.root.join("dev").is_dir());
        assert!(!config.root.join("dev/test").exists());
    }

    #[test]
    fn rm_stops_at_the_first_non_empty_parent() {
        let (_dir, config) = config();
        create_dirs(&config, &["dev/test/owner/repo", "dev/test/owner/other"]);
        let workspace = Workspace::new(
            Some(TreeSpace::Dev),
            config.root.join("dev/test/owner/repo"),
            None,
        );

        workspace.rm(&config).expect("removable workspace");

        assert!(!config.root.join("dev/test/owner/repo").exists());
        assert!(config.root.join("dev/test/owner/other").is_dir());
    }

    #[test]
    fn rm_outside_the_tree_removes_only_the_workspace() {
        let (dir, config) = config();
        let outside = tempfile::tempdir().expect("cannot create directory");
        let path = outside.path().join("parent/repo");
        fs::create_dir_all(&path).expect("cannot create directory");

        Workspace::new(None, path.clone(), None)
            .rm(&config)
            .expect("removable");

        assert!(!path.exists());
        assert!(outside.path().join("parent").is_dir());
        assert!(dir.path().is_dir());
    }

    #[test]
    fn rm_of_missing_workspace_fails() {
        let (_dir, config) = config();
        let workspace = Workspace::new(
            Some(TreeSpace::Dev),
            config.root.join("dev/test/missing"),
            None,
        );

        assert!(workspace.rm(&config).is_err());
    }

    /// Repository `o/r` with a workspace per name of `names`, `None` for the
    /// main one.
    fn repository(names: &[Option<&str>]) -> Repository {
        Repository::for_test(
            RepoId::from_remote_url("https://test.com/o/r").expect("valid URL"),
            VersionControlSystem::Git,
            names
                .iter()
                .map(|name| {
                    Workspace::new(
                        Some(TreeSpace::Dev),
                        PathBuf::from(format!(
                            "/r/{}",
                            name.unwrap_or("default")
                        )),
                        name.map(String::from),
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn main_and_named_workspaces() {
        let repository = repository(&[Some("ws"), None, Some("other")]);

        assert_eq!(
            repository.get_main_workspace().path(),
            &PathBuf::from("/r/default")
        );
        assert_eq!(
            repository.get_named_workspace("ws").map(Workspace::path),
            Some(&PathBuf::from("/r/ws"))
        );
        assert!(repository.get_named_workspace("default").is_none());
        assert!(repository.get_named_workspace("missing").is_none());
    }

    #[test]
    fn main_workspace_without_main_falls_back_to_the_first() {
        let repository = repository(&[Some("ws"), Some("other")]);

        assert_eq!(
            repository.get_main_workspace().path(),
            &PathBuf::from("/r/ws")
        );
    }

    #[test]
    fn added_workspaces_keep_the_main_first() {
        let mut repository = repository(&[Some("ws")]);
        repository.add_workspace(Repository::for_test(
            repository.id.clone(),
            VersionControlSystem::Git,
            vec![Workspace::new(None, PathBuf::from("/r/default"), None)],
        ));

        assert_eq!(
            repository
                .workspaces
                .iter()
                .map(Workspace::name)
                .collect::<Vec<_>>(),
            [None, Some("ws")]
        );
    }

    #[test]
    fn workspaces_of_other_clones_are_not_the_same_repository() {
        let a = repository(&[None]);
        let mut b = repository(&[None]);
        assert!(a.is_same_repository(&b));

        b.common_dir = PathBuf::from("/elsewhere");

        assert!(!a.is_same_repository(&b));
    }

    #[test]
    fn expected_root_of_workspaces() {
        let config = Config::test_default();
        let mut ui = Ui::new(&config);
        let repository = repository(&[None, Some("ws")]);
        let mut expected = |workspace| {
            repository
                .expected_root(
                    &mut ui,
                    &config,
                    &mut Forges::default(),
                    workspace,
                    ExpectedTreeStrategy::ForceDev,
                )
                .block_on()
                .expect("valid location")
        };

        assert_eq!(
            expected(&repository.workspaces[0]),
            Some(PathBuf::from("/home/user/work/dev/test/o/r/default"))
        );
        assert_eq!(
            expected(&repository.workspaces[1]),
            Some(PathBuf::from("/home/user/work/dev/test/o/r/ws"))
        );
        assert!(
            repository
                .expected_root(
                    &mut ui,
                    &config,
                    &mut Forges::default(),
                    &repository.workspaces[1],
                    ExpectedTreeStrategy::ForceArchive,
                )
                .block_on()
                .is_err()
        );
    }
}
