//! Insert a repository existing outside the repo tree, within it.
use std::error::Error;
use std::fs::canonicalize;

use clap::Args;
use clap_complete::ArgValueCompleter;
use clap_complete::PathCompleter;

use crate::config::Config;
use crate::forge::Forges;
use crate::repo_id::ExpectedTreeStrategy;
use crate::repo_tree::RepoTree;
use crate::repository::Repository;
use crate::repository::remove_empty_parents;
use crate::tree_space::ForceTreeSpace;
use crate::tree_space::TreeSpace;
use crate::ui::Ui;
use crate::ui_error;

/// Move a repository existing outside the repo tree where it belongs
/// within it.
#[derive(Args)]
pub struct InsertArgs {
    /// Path to the repository to insert.
    #[arg(add=ArgValueCompleter::new(PathCompleter::dir()))]
    path: String,
    /// If the repository to insert, has a remote and doubt subsist as if is an
    /// archived or not repository tree-space.
    #[arg(long, short)]
    force_tree: Option<ForceTreeSpace>,
    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
}

/// Refresh the repo tree cache based on the `refresh_cache` boolean value.
fn refresh_cache(ui: &Ui<'_>, config: &Config, refresh_cache: bool) {
    if refresh_cache {
        RepoTree::load(ui, config, true);
    }
}

/// Point the remote of the repository to the name its forge gives it, if
/// it was renamed there.
async fn follow_rename(
    ui: &Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    repository: &Repository,
    strategy: ExpectedTreeStrategy,
) -> Result<(), Box<dyn Error>> {
    if let Some(renamed) =
        repository.renamed_id(ui, config, forges, strategy).await?
    {
        repository
            .follow_rename(repository.get_latest_workspace(), &renamed)?;
        if let Some(remote) = renamed.remote {
            println!("Remote renamed to {}", remote.url);
        }
    }

    Ok(())
}

/// Execute the `rt insert` command.
pub async fn run(ui: &mut Ui<'_>, config: &Config, args: InsertArgs) -> i32 {
    let path = match canonicalize(&args.path) {
        Ok(path) => path,
        Err(err) => {
            ui_error!(ui, "Invalid path {}: {err}", args.path);
            return 1;
        }
    };
    let repository = match Repository::discover_silent(config, &path) {
        Ok(r) => r,
        Err(err) => {
            ui.error(err);
            return 1;
        }
    };

    let workspace = repository.get_latest_workspace();
    let mut forges = Forges::default();
    let strategy: ExpectedTreeStrategy = args.force_tree.into();

    let expected_root = match repository
        .expected_root(ui, config, &mut forges, workspace, strategy)
        .await
    {
        Ok(Some(value)) => value,
        Ok(None) => {
            ui.error(
                "Repository is a submodule, cannot insert it into the repo \
                 tree.",
            );
            return 1;
        }
        Err(err) => {
            ui.error(err);
            return 1;
        }
    };

    if let Err(err) =
        follow_rename(ui, config, &mut forges, &repository, strategy).await
    {
        ui.error(err);
        return 1;
    }

    let root = workspace.path();
    if root == &expected_root {
        ui.info("Repository already at the correct location");
        refresh_cache(ui, config, args.refresh_cache);
        return 0;
    }

    // Moving the workspace keeps the links with the other workspaces of
    // the repository.
    if let Err(err) = repository
        .get_vcs_repo(workspace)
        .move_workspaces(&[(root.clone(), expected_root.clone())])
    {
        ui.error(err);
        refresh_cache(ui, config, args.refresh_cache);
        return 1;
    }
    println!("{} moved to {}", root.display(), expected_root.display());

    // Directories outside the repo tree belong to the user, only clean up
    // the ones of the repo tree, without removing its tree-spaces.
    let stop = TreeSpace::from_path(config, root).map_or_else(
        || config.root.clone(),
        |tree_space| config.root.join(tree_space.category(config).dir_name()),
    );
    match remove_empty_parents(root, &stop) {
        Ok(removed) => {
            for dir in removed {
                println!("\"{}\" removed", dir.display());
            }
        }
        Err(err) => ui_error!(
            ui,
            "Cannot remove the empty parents of {}: {err}",
            root.display()
        ),
    }

    // Repo tree changed, refresh the cache.
    refresh_cache(ui, config, true);

    0
}
