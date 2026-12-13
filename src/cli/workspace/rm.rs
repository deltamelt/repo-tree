//! Remove a named workspace of a repository.
use std::ffi::OsStr;

use clap::Args;
use clap_complete::engine::ArgValueCompleter;
use clap_complete::engine::CompletionCandidate;

use super::super::confirm;
use super::super::get_current_repo_or_main;
use super::super::get_cwd;
use crate::config::Config;
use crate::repo_tree::RepoTree;
use crate::repository::Workspace;
use crate::resolve::resolve_completer;
use crate::ui::Ui;
use crate::ui_error;

/// Remove a workspace of a repository: the version control system forgets it
/// and its directory is deleted. The main workspace cannot be removed.
#[derive(Args)]
pub struct WorkspaceRmArgs {
    /// Name of the workspace to remove. Defaults to the workspace of the
    /// current directory.
    #[arg(add=workspace_completer())]
    name: Option<String>,
    /// Identifier of the repository of the workspace. Defaults to the
    /// repository of the current directory.
    #[arg(requires = "name", add=resolve_completer())]
    repo_id: Option<String>,
    /// Remove the workspace without asking for confirmation.
    #[arg(short, long)]
    force: bool,
    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
}

/// CLI completion candidates for the name of a workspace of the repository
/// of the current directory.
fn workspace_completer() -> ArgValueCompleter {
    ArgValueCompleter::new(|current: &OsStr| {
        let current = current.to_str().unwrap_or("");
        let Ok(config) = Config::load() else {
            return Vec::new();
        };
        let Ok(cwd) = std::env::current_dir() else {
            return Vec::new();
        };
        let ui = Ui::new(&config);
        let repo_tree = RepoTree::load_silent(&ui, &config, false);

        repo_tree
            .repo_iter()
            .find(|r| r.workspaces.iter().any(|w| cwd.starts_with(w.path())))
            .map_or_else(Vec::new, |r| {
                r.workspaces
                    .iter()
                    .filter_map(Workspace::name)
                    .filter(|name| name.starts_with(current))
                    .map(CompletionCandidate::new)
                    .collect()
            })
    })
}

/// Execute the `rt workspace rm` action.
pub fn run(ui: &Ui<'_>, config: &Config, args: WorkspaceRmArgs) -> i32 {
    let repo_tree = RepoTree::load(ui, config, args.refresh_cache);
    let (repository, current) =
        match get_current_repo_or_main(ui, config, &repo_tree, args.repo_id) {
            Ok(Some(found)) => found,
            Ok(None) => {
                ui.error(
                    "Current directory is not a repository or one within the \
                     repo-tree.",
                );
                return 2;
            }
            Err(err) => {
                ui.error(err);
                return 1;
            }
        };

    let workspace = match &args.name {
        Some(name) => repository.get_named_workspace(name),
        None => {
            // Without a name, the workspace is the current directory. The
            // workspace resolved from a repository identifier is its main
            // one.
            Some(current).filter(|w| get_cwd(ui).starts_with(w.path()))
        }
    };
    let Some(workspace) = workspace.filter(|w| !w.is_main()) else {
        match &args.name {
            Some(name) => ui_error!(
                ui,
                "The repository {} does not have a workspace named {name}",
                repository.id.display(config),
            ),
            None => ui_error!(
                ui,
                "The current directory is the main workspace of the \
                 repository {}, give the name of the workspace to remove",
                repository.id.display(config),
            ),
        }
        return 2;
    };

    if !args.force {
        // Ask the user for confirmation before removing the repository.
        if !confirm(&format!(
            "Are you sure you want to remove the workspace {} of the \
             repository {} from the repo-tree?",
            workspace.path().display(),
            repository.id.display(config),
        )) {
            println!("Aborting.");
            return 1;
        }
    }

    if let Err(err) =
        repository.get_vcs_repo(workspace).remove_workspace(config)
    {
        ui_error!(
            ui,
            "Unable to remove the workspace {}: {}",
            workspace.path().display(),
            err
        );
        return 1;
    }

    // Refresh the cache.
    RepoTree::load(ui, config, true);

    0
}
