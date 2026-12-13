//! Create a named workspace of a repository, next to its main workspace.

use clap::Args;

use super::super::get_current_repo_or_main;
use crate::config::Config;
use crate::repo_tree::RepoTree;
use crate::resolve::resolve_completer;
use crate::ui::Ui;

/// Create a workspace of a repository of the dev tree-space, in the directory
/// of the repository next to its main workspace (`default`). Print its path.
#[derive(Args)]
pub struct WorkspaceAddArgs {
    /// Name of the workspace, which is also the name of its directory.
    name: String,

    /// Identifier of the repository to create a workspace for. Defaults to
    /// the repository of the current directory.
    #[arg(add=resolve_completer())]
    repo_id: Option<String>,

    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
}

/// Execute the `rt workspace add` action.
pub fn run(ui: &Ui<'_>, config: &Config, args: WorkspaceAddArgs) -> i32 {
    let repo_tree = RepoTree::load(ui, config, args.refresh_cache);

    let repository =
        match get_current_repo_or_main(ui, config, &repo_tree, args.repo_id) {
            Ok(Some((r, _w))) => r,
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

    let path = match repository.add_named_workspace(config, &args.name) {
        Ok(path) => path,
        Err(err) => {
            ui.error(err);
            return 1;
        }
    };

    // Refresh the cache.
    RepoTree::load(ui, config, true);

    println!("{}", path.display());

    0
}
