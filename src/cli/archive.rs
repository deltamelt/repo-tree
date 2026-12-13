//! Archive a repository, or unarchive it: on its forge, and in the repo
//! tree.
use std::error::Error;

use clap::Args;

use crate::cli::clean::Moves;
use crate::cli::clean::move_repository;
use crate::cli::clean::remove_left_empty;
use crate::cli::confirm;
use crate::cli::get_current_repo_or_main;
use crate::config::Config;
use crate::forge::Forges;
use crate::repo_tree::RepoTree;
use crate::repository::Repository;
use crate::resolve::resolve_completer;
use crate::tree_space::TreeSpace;
use crate::ui::Ui;
use crate::ui_hint;

/// Archive the repository on its forge, if rt can ask it, and move it to
/// the archive tree-space. `rt unarchive` does the opposite, moving it back
/// to the dev tree-space.
#[derive(Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of the command line"
)]
pub struct ArchiveArgs {
    /// Repository identifier identifying the repository, the current one if
    /// not given.
    #[arg(add=resolve_completer())]
    repo_id: Option<String>,
    /// Print what would be done, without doing it.
    #[arg(short = 'n', long)]
    dry_run: bool,
    /// Only move the repository, without changing it on its forge.
    #[arg(long)]
    local: bool,
    /// Change the repository on its forge without asking for confirmation.
    #[arg(short, long)]
    yes: bool,
    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
}

/// Archive the repository on its forge, or unarchive it, unless it is
/// already. Without forge rt can ask, there is nothing to do. `false` when
/// the user did not confirm.
async fn set_archived_on_forge(
    ui: &Ui<'_>,
    config: &Config,
    repository: &Repository,
    args: &ArchiveArgs,
    archived: bool,
) -> Result<bool, Box<dyn Error>> {
    let mut forges = Forges::default();
    let id = &repository.id;
    let action = if archived { "archive" } else { "unarchive" };

    if !forges.has_api(config, id).unwrap_or(false) {
        ui_hint!(
            ui,
            "rt cannot {action} {} on its forge, only moving it",
            id.display(config)
        );
        return Ok(true);
    }
    if forges.repository(ui, config, id).await?.archived == archived {
        println!("- {}: already {action}d on its forge", id.name);
        return Ok(true);
    }

    println!("- {}: {action} on its forge", id.name);
    if args.dry_run {
        return Ok(true);
    }
    let host = id
        .remote
        .as_ref()
        .map_or("its forge", |remote| remote.host_url.as_str());
    let question = if archived {
        format!("Archive {} on {host}?", id.name)
    } else {
        format!("Unarchive {} on {host}?", id.name)
    };
    if !args.yes && !confirm(&question) {
        return Ok(false);
    }
    forges.set_archived(ui, config, id, archived).await?;

    Ok(true)
}

/// Get the moves bringing the workspaces of the repository to the archive
/// tree-space, or to the dev one if not `archived`. The main workspace, first
/// of the workspaces of the repository, moves first, as in `rt clean`.
fn repository_moves(
    config: &Config,
    repository: &Repository,
    archived: bool,
) -> Result<Moves, Box<dyn Error>> {
    let tree_space = if archived {
        TreeSpace::Archive
    } else {
        TreeSpace::Dev
    };
    let mut moves = Moves::new();

    for workspace in &repository.workspaces {
        let to = tree_space
            .workspace_location(config, &repository.id, workspace.name())
            .map_err(|err| {
                format!(
                    "{err}. Remove the workspace {} so that the repository \
                     can move to the {} tree-space.",
                    workspace.path().display(),
                    tree_space.name(config),
                )
            })?;
        if &to != workspace.path() {
            moves.push((workspace.path().clone(), to));
        }
    }

    Ok(moves)
}

/// Archive the repository, or unarchive it.
async fn archive(
    ui: &Ui<'_>,
    config: &Config,
    args: &ArchiveArgs,
    archived: bool,
) -> Result<i32, Box<dyn Error>> {
    let repo_tree = RepoTree::load(ui, config, args.refresh_cache);
    let Some((repository, _)) =
        get_current_repo_or_main(ui, config, &repo_tree, args.repo_id.clone())?
    else {
        return Err("No repository found".into());
    };
    if repository.id.is_local() {
        return Err(format!(
            "{} has no remote: only repositories with a remote are archived",
            repository.id.display(config)
        )
        .into());
    }

    // Before changing the forge: a repository which cannot move, as one
    // with additional workspaces into the archive, is left untouched.
    let moves = repository_moves(config, repository, archived)?;

    if !args.local
        && !set_archived_on_forge(ui, config, repository, args, archived)
            .await?
    {
        println!("Aborting.");
        return Ok(1);
    }

    move_repository(repository, None, &moves, args.dry_run)?;
    if !args.dry_run && !moves.is_empty() {
        let removed = remove_left_empty(ui, config, repository, &moves);
        // Refresh the cache.
        RepoTree::load(ui, config, true);
        if !removed {
            return Ok(1);
        }
    }

    Ok(0)
}

/// Execute the `rt archive` command, or `rt unarchive` if not `archived`.
pub async fn run(
    ui: &Ui<'_>,
    config: &Config,
    args: &ArchiveArgs,
    archived: bool,
) -> i32 {
    archive(ui, config, args, archived)
        .await
        .unwrap_or_else(|err| {
            ui.error(err);
            1
        })
}
