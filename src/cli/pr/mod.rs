//! Manage the pull requests of a repository.
use clap::Args;
use clap::Subcommand;

use crate::config::Config;
use crate::ui::Ui;

mod create;
mod github;
mod recover;

/// Manage the GitHub pull requests of a Jujutsu repository.
#[allow(clippy::missing_docs_in_private_items)]
#[derive(Args)]
pub struct PrArgs {
    #[command(subcommand)]
    action: PrAction,
}

#[allow(clippy::missing_docs_in_private_items)]
#[derive(Subcommand)]
enum PrAction {
    Create(Box<create::PrCreateArgs>),
}

/// Execute the `rt pr` sub-commands.
pub async fn run(ui: &Ui<'_>, config: &Config, args: PrArgs) -> i32 {
    match args.action {
        PrAction::Create(args) => create::run(ui, config, &args).await,
    }
}
