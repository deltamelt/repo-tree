//! Manage the workspaces of the repositories.
use clap::Args;
use clap::Subcommand;

use crate::config::Config;
use crate::ui::Ui;

mod add;
mod rm;

/// Manage the workspaces of a repository: the directories, next to its main
/// workspace, where other versions of it are checked out.
#[allow(clippy::missing_docs_in_private_items)]
#[derive(Args)]
pub struct WorkspaceArgs {
    #[command(subcommand)]
    action: WorkspaceAction,
    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
}

#[allow(clippy::missing_docs_in_private_items)]
#[derive(Subcommand)]
enum WorkspaceAction {
    Add(add::WorkspaceAddArgs),
    Rm(rm::WorkspaceRmArgs),
}

/// Execute `rt workspace` sub-commands.
pub fn run(ui: &Ui<'_>, config: &Config, args: WorkspaceArgs) -> i32 {
    match args.action {
        WorkspaceAction::Add(args) => add::run(ui, config, args),
        WorkspaceAction::Rm(args) => rm::run(ui, config, args),
    }
}
