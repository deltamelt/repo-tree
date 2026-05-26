//! Action to clean the `repo_tree`.
//! Move the repositories where they belong to and delete empty directories.

use std::fs::remove_dir;
use std::path::PathBuf;

use clap::Args;
use pollster::FutureExt;

use crate::config::Config;
use crate::forge::Forges;
use crate::repo_id::ExpectedTreeStrategy;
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

/// Get the moves of the workspaces of the repository which are not where
/// they belong, as `(from, to)` paths. The main workspace, first of the
/// workspaces of the repository, moves first: a workspace moved into its
/// directory before it moved would move along with it. Nothing moves when a
/// workspace has no place, as in an archived repository.
fn repository_moves(
    ui: &mut Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    repository: &Repository,
) -> Vec<(PathBuf, PathBuf)> {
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

    let mut moves = Vec::new();
    for workspace in &repository.workspaces {
        match tree_space.workspace_location(
            config,
            &repository.id,
            workspace.name(),
        ) {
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
    // The workspaces of a repository are moved together, so that the links
    // between them are updated at once.
    let repos_to_move: Vec<(&Repository, Vec<(PathBuf, PathBuf)>)> = repo_tree
        .repo_iter()
        .filter_map(|repository| {
            let moves = repository_moves(ui, config, &mut forges, repository);
            (!moves.is_empty()).then_some((repository, moves))
        })
        .collect();

    let mut ret = 0;

    if repos_to_move.is_empty() {
        println!("All repositories are where they belong");
    } else {
        println!("Repositories to move:");
        for (repository, moves) in repos_to_move {
            for (from, to) in &moves {
                println!(
                    "- {}: {} => {}",
                    repository.id.name,
                    from.display(),
                    to.display(),
                );
            }

            if args.dry_run {
                continue;
            }

            if let Err(err) = repository
                .get_vcs_repo(repository.get_main_workspace())
                .move_workspaces(&moves)
            {
                ui.error(err);
                ret = 1;
                continue;
            }

            // The directories outside the tree-spaces, as the ones of a
            // former tree-space, are not searched for empty directories.
            for workspace in repository
                .workspaces
                .iter()
                .filter(|w| moves.iter().any(|(from, _)| from == w.path()))
            {
                if let Err(err) = workspace.rm_empty_parents(config) {
                    ui_error!(
                        ui,
                        "Cannot remove the directories left empty by the move \
                         of {}: {err}",
                        workspace.path().display()
                    );
                    ret = 1;
                }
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
