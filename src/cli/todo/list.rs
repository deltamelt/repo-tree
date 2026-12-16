//! List the operation to be done by the user in each repository.
use clap::ArgAction;
use clap::Args;
use colored::Colorize;
use globset::Glob;

use crate::config::Config;
use crate::error::NotImplementedError;
use crate::repo_tree::RepoTree;
use crate::ui::Ui;

/// List the repositories where you have something to do to keep them
/// up-to-date, and what.
#[derive(Args)]
pub struct ListArgs {
    /// Filter the repositories to list by their host. For example, "github" or
    /// "local". You can specify glob patterns. Can be specified multiple times
    /// as an union filter.
    #[arg(
        short='H', long="host", action=ArgAction::Append,
        add=Config::host_completer()
        )
    ]
    hosts: Vec<Glob>,
    /// Filter the repositories to list by their name. You can specify glob
    /// patterns. For example to filter only GitHub repositories from a certain
    /// organization (e.g. 'owner'), you could use the 'owner/*' as value for
    /// this argument, and "github" as value of the --host argument. Can be
    /// specified multiple times as an union filter.
    #[arg(short = 'N', long = "name", action=ArgAction::Append)]
    names: Vec<Glob>,
    /// Filter the repositories to list by the tree-space they belong to. You
    /// can specify glob patterns. For example to filter only archived
    /// repositories you could use the "archive" value for this argument. Can
    /// be specified multiple times as an union filter.
    #[arg(short = 'T', long = "tree", action=ArgAction::Append)]
    trees: Vec<Glob>,
    /// Show a state for all repositories.
    #[arg(short, long, action=ArgAction::SetTrue)]
    verbose: bool,
    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
}

/// Execute the `rt todo list` command.
pub fn run(ui: &Ui<'_>, config: &Config, args: &ListArgs) -> i32 {
    let mut todo: usize = 0;
    let mut ok: usize = 0;
    let mut n_a: usize = 0;
    let mut skipped: usize = 0;

    for (repository, workspace) in &RepoTree::load(
        ui,
        config,
        args.refresh_cache,
    )
    .filtered(ui, config, &args.hosts, &args.names, &args.trees)
    {
        let remote_host_repr =
            if let Some(repr) = repository.id.remote_host_repr(config) {
                format!("{repr}")
            } else {
                " ".to_string()
            };

        let name = format!("{:20}", repository.id.name);

        if repository.id.is_local() {
            if args.verbose {
                ui.clear_current_line();
                println!(
                    "{remote_host_repr} {name} {}",
                    "Ignored (local)".bright_black()
                );
            }
            skipped += 1;
            continue;
        }

        if config.command.todo.ignore.contains(&repository.id.name) {
            if args.verbose {
                ui.clear_current_line();
                println!(
                    "{remote_host_repr} {name} {}",
                    "Ignored (configuration)".bright_black()
                );
            }
            skipped += 1;
            continue;
        }

        ui.clear_and_print_current_line(&repository.id.name);

        if let Some(repo_state) =
            match &repository.get_vcs_repo(workspace).get_repo_state() {
                Ok(v) => Some(v),
                Err(err) => {
                    if err.downcast_ref::<NotImplementedError>().is_some() {
                        None
                    } else {
                        eprintln!("{err}");

                        return 1;
                    }
                }
            }
        {
            if repo_state.is_ok() {
                ok += 1;
                if args.verbose {
                    ui.clear_current_line();
                    println!("{remote_host_repr} {name} {repo_state}");
                }
            } else {
                todo += 1;
                ui.clear_current_line();
                println!("{remote_host_repr} {name} {repo_state}");
            }
        } else {
            n_a += 1;
            if args.verbose {
                ui.clear_current_line();
                println!("{remote_host_repr} {name} {}", "N/A".bright_yellow());
            }
        }
    }

    ui.clear_current_line();
    println!("{todo} todo, {ok} OK, {n_a} N/A, {skipped} skipped");
    0
}
