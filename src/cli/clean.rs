//! Action to clean the `repo_tree`.
//! Move the repositories where they belong to and delete empty directories.

use std::error::Error;
use std::fs::remove_dir;
use std::path::PathBuf;

use clap::Args;
use pollster::FutureExt;

use crate::config::Config;
use crate::forge::Forges;
use crate::repo_id::ExpectedTreeStrategy;
use crate::repo_id::RepoId;
use crate::repo_tree::LoadMode;
use crate::repo_tree::RepoTree;
use crate::repository::Repository;
use crate::ui::Ui;
use crate::ui_error;
use crate::ui_warning;

/// Clean the repo tree. Move the repositories where they belong and remove
/// empty directories.
#[derive(Args)]
pub struct CleanArgs {
    /// Do not perform any change on the repo tree. Simply print what would
    /// be done.
    #[arg(short, long)]
    dry_run: bool,
}

/// Moves of directories, as `(from, to)` paths.
pub type Moves = Vec<(PathBuf, PathBuf)>;

/// Get the moves of the workspaces of the repository which are not where
/// they belong, under the identifier `renamed` the forge gives it if any.
/// The main workspace, first of the workspaces of the repository, moves
/// first: a workspace moved into its directory before it moved would move
/// along with it. Nothing moves when a workspace has no place, as in an
/// archived repository.
fn repository_moves(
    ui: &mut Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    repository: &Repository,
    renamed: Option<&RepoId>,
) -> Moves {
    let tree_space = match repository
        .expected_tree(ui, config, forges, ExpectedTreeStrategy::Exact)
        .block_on()
    {
        Ok(Some(tree_space)) => tree_space,
        Ok(None) => return Vec::new(),
        Err(err) => {
            ui.error(err);
            return Vec::new();
        }
    };
    let id = renamed.unwrap_or(&repository.id);

    let mut moves = Vec::new();
    for workspace in &repository.workspaces {
        match tree_space.workspace_location(config, id, workspace.name()) {
            Ok(expected) => {
                if &expected != workspace.path() {
                    moves.push((workspace.path().clone(), expected));
                }
            }
            Err(err) => {
                ui_warning!(
                    ui,
                    "{err}. Remove the workspace {} so that the repository \
                     can move to the {} tree-space.",
                    workspace.path().display(),
                    tree_space.name(config),
                );
                return Vec::new();
            }
        }
    }
    moves
}

/// Print then, unless in `dry_run`, apply the changes bringing the
/// repository where it belongs: point its remote to the new name the forge
/// gives it if `renamed`, and move its workspaces.
pub fn move_repository(
    repository: &Repository,
    renamed: Option<&RepoId>,
    moves: &Moves,
    dry_run: bool,
) -> Result<(), Box<dyn Error>> {
    if let Some(renamed) = renamed
        && let (Some(from), Some(to)) = (&repository.id.remote, &renamed.remote)
    {
        println!(
            "- {}: renamed {} on its forge, remote {} => {}",
            repository.id.name, renamed.name, from.url, to.url
        );
    }
    for (from, to) in moves {
        println!(
            "- {}: {} => {}",
            repository.id.name,
            from.display(),
            to.display(),
        );
    }

    if dry_run {
        return Ok(());
    }

    let workspace = repository.get_main_workspace();
    if let Some(renamed) = renamed {
        repository.follow_rename(workspace, renamed)?;
    }
    if !moves.is_empty() {
        repository.get_vcs_repo(workspace).move_workspaces(moves)?;
    }

    Ok(())
}

/// Remove the directories the `moves` of the workspaces of the repository
/// left empty, reporting the failures. Whether all could be removed.
pub fn remove_left_empty(
    ui: &Ui<'_>,
    config: &Config,
    repository: &Repository,
    moves: &Moves,
) -> bool {
    let mut removed = true;

    // The directories outside the tree-spaces, as the ones of a former
    // tree-space, are not searched for empty directories.
    for workspace in repository
        .workspaces
        .iter()
        .filter(|w| moves.iter().any(|(from, _)| from == w.path()))
    {
        if let Err(err) = workspace.rm_empty_parents(config) {
            ui_error!(
                ui,
                "Cannot remove the directories left empty by the move of {}: \
                 {err}",
                workspace.path().display()
            );
            removed = false;
        }
    }

    removed
}

/// Execute the `rt clean` command.
pub fn run(ui: &mut Ui<'_>, config: &Config, args: &CleanArgs) -> i32 {
    // Do not use the cache, assure we have an up-to-date list of repositories
    // before doing any action that will modify the directories.
    let mode = if args.dry_run {
        LoadMode::ReadOnly
    } else {
        LoadMode::Update
    };
    let repo_tree =
        RepoTree::load_silent_with_empty_dirs(ui, config, true, mode).0;
    let mut forges = Forges::default();
    // Ask the forges for all the repositories at once rather than one by one.
    let to_ask: Vec<&RepoId> = repo_tree
        .repo_iter()
        .filter(|repository| !repository.is_submodule)
        .map(|repository| &repository.id)
        .collect();
    forges.prefetch(ui, config, &to_ask).block_on();
    // The workspaces of a repository are moved together, so that the links
    // between them are updated at once.
    let repos_to_move: Vec<(&Repository, Option<RepoId>, Moves)> = repo_tree
        .repo_iter()
        .filter_map(|repository| {
            let renamed = match repository
                .renamed_id(
                    ui,
                    config,
                    &mut forges,
                    ExpectedTreeStrategy::Exact,
                )
                .block_on()
            {
                Ok(renamed) => renamed,
                Err(err) => {
                    ui.error(err);
                    return None;
                }
            };
            let moves = repository_moves(
                ui,
                config,
                &mut forges,
                repository,
                renamed.as_ref(),
            );
            (renamed.is_some() || !moves.is_empty())
                .then_some((repository, renamed, moves))
        })
        .collect();

    let mut ret = 0;

    if repos_to_move.is_empty() {
        println!("All repositories are where they belong");
    } else {
        println!("Repositories to move:");
        for (repository, renamed, moves) in repos_to_move {
            if let Err(err) = move_repository(
                repository,
                renamed.as_ref(),
                &moves,
                args.dry_run,
            ) {
                ui.error(err);
                ret = 1;
                continue;
            }
            if args.dry_run {
                continue;
            }

            if !remove_left_empty(ui, config, repository, &moves) {
                ret = 1;
            }
        }
    }

    // Removing empty directories may leave their parent empty, search again
    // until there is no more empty directories, or a removal failed.
    let mut first = true;
    loop {
        // Force the cache to be refreshed at the same time as loading the empty
        // directories.
        let empty_dirs =
            RepoTree::load_silent_with_empty_dirs(ui, config, true, mode)
                .1
                .unwrap_or_default();

        if empty_dirs.is_empty() {
            if first {
                println!("No empty directories to remove");
            }
            break;
        }
        first = false;

        if args.dry_run {
            for empty_dir in empty_dirs {
                println!("Empty directory to remove: {}", empty_dir.display());
            }
            break;
        }

        let mut failed = false;
        for empty_dir in empty_dirs {
            println!("Removing empty directory: {}", empty_dir.display());
            if let Err(err) = remove_dir(&empty_dir) {
                ui_error!(ui, "Cannot remove {}: {err}", empty_dir.display());
                failed = true;
            }
        }
        if failed {
            ret = 1;
            break;
        }
    }

    ret
}
