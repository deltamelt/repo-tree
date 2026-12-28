//! Definition of the rt CLI.
use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs::canonicalize;
use std::path::PathBuf;
use std::process::exit;

use clap::Parser;
use clap::Subcommand;
use clap::ValueEnum;
use clap::builder::Styles;
use clap::builder::styling::AnsiColor;

mod archive;
mod clean;
mod clone;
mod complete_env;
pub mod credential;
mod fetch;
mod gh;
mod git;
mod identity;
mod insert;
mod list;
mod pr;
mod refresh_cache;
mod repo;
mod resolve;
mod resolve_url;
mod rm;
mod todo;
mod tree;
mod workspace;

use crate::config::Config;
use crate::repo_tree::RepoTree;
use crate::repository::Repository;
use crate::repository::Workspace;
use crate::resolve::ResolveFilter;
use crate::resolve::resolve;
use crate::ui::Ui;
use crate::ui_error;

/// Control of the colored output.
#[derive(Default, Clone, ValueEnum)]
pub enum ColorBehavior {
    /// Automatically enable or disable colors based on the type of output
    /// (default).
    #[default]
    Auto,
    /// Never color the colored output.
    Never,
    /// Always color the colored output.
    Always,
}

/// Colors of the help, as cargo and other Rust tools color theirs.
const HELP_STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().bold())
    .usage(AnsiColor::Green.on_default().bold())
    .literal(AnsiColor::Cyan.on_default().bold())
    .placeholder(AnsiColor::Cyan.on_default())
    .error(AnsiColor::Red.on_default().bold())
    .valid(AnsiColor::Cyan.on_default().bold())
    .invalid(AnsiColor::Yellow.on_default().bold());

#[allow(clippy::missing_docs_in_private_items)]
#[derive(Parser)]
#[command(version, about, long_about = None, styles = HELP_STYLES)]
struct Args {
    /// Action to perform.
    #[command(subcommand)]
    action: Action,
    /// Force recreating the cache.
    #[arg(short = 'R', long, global = true)]
    refresh_cache: bool,
    /// Force output color behavior.
    #[arg(long, global = true, value_enum, default_value_t)]
    color: ColorBehavior,
}

#[allow(clippy::missing_docs_in_private_items)]
#[derive(Subcommand)]
enum Action {
    Resolve(resolve::ResolveArgs),
    ResolveUrl(resolve_url::ResolveUrlArgs),
    Clone(clone::CloneArgs),
    Insert(insert::InsertArgs),
    List(list::ListArgs),
    Tree(tree::TreeArgs),
    Clean(clean::CleanArgs),
    /// Archive the repository on its forge and move it to the archive
    /// tree-space.
    Archive(archive::ArchiveArgs),
    /// Unarchive the repository on its forge and move it back to the dev
    /// tree-space.
    Unarchive(archive::ArchiveArgs),
    Fetch(fetch::FetchArgs),
    Todo(todo::TodoArgs),
    Repo(repo::RepoArgs),
    Workspace(workspace::WorkspaceArgs),
    Git(git::GitArgs),
    Gh(gh::GhArgs),
    Pr(pr::PrArgs),
    Identity(identity::IdentityArgs),
    Rm(rm::RmArgs),
    RefreshCache(refresh_cache::RefreshCacheArgs),
    #[command(hide = true)]
    Credential(credential::CredentialArgs),
}

/// Get the path to the current working directory.
fn get_cwd(ui: &Ui<'_>) -> PathBuf {
    env::current_dir()
        .inspect_err(|_| {
            ui.error("Current directory does not exist");
            exit(1);
        })
        .unwrap()
}

/// Process path arguments, which should default to the current working
/// directory if not specified.
fn cwd_default_path(ui: &Ui, path: Option<String>) -> PathBuf {
    let ret = path.map_or_else(|| get_cwd(ui), PathBuf::from);

    if !ret.exists() {
        ui_error!(ui, "No such directory {}", ret.display());
        exit(1);
    }

    if ret.is_absolute() {
        ret
    } else {
        canonicalize(env::current_dir().unwrap().join(ret)).unwrap()
    }
}

/// Ask the user to confirm the `question` on the standard input. Anything but
/// "y" or "Y", including a failure to read the answer, is a refusal.
fn confirm(question: &str) -> bool {
    println!("{question} [y/N]");
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).is_ok()
        && input.trim().eq_ignore_ascii_case("y")
}

/// Get the repository in the current working directory or, if a repository ID
/// is provided get the asked repository.
fn get_current_repo_or_main<'repo_tree>(
    ui: &Ui<'_>,
    config: &Config,
    repo_tree: &'repo_tree RepoTree,
    repo_id: Option<String>,
) -> Result<
    Option<(&'repo_tree Repository, &'repo_tree Workspace)>,
    Box<dyn Error>,
> {
    if let Some(repo_id) = repo_id {
        resolve(ui, config, repo_tree, Some(repo_id), &ResolveFilter::All)
    } else {
        Ok(repo_tree.get_workspace(&get_cwd(ui)))
    }
}

/// Entry point for the executable.
pub async fn run() -> i32 {
    complete_env::complete();

    // `rt gh` hands all its arguments to gh: parsing them would take gh
    // options for rt ones, such as `-R`.
    let raw_args: Vec<OsString> = env::args_os().collect();
    if raw_args.get(1).is_some_and(|arg| arg == "gh") {
        let config = match Config::load() {
            Ok(c) => c,
            Err(err) => {
                eprintln!("{err}");
                return 1;
            }
        };
        return gh::run(&Ui::new(&config), &config, &raw_args[2..]).await;
    }

    let args = Args::parse();
    let config = match Config::load() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}");
            return 1;
        }
    };
    let mut ui = Ui::new(&config);

    match args.color {
        ColorBehavior::Auto => (),
        ColorBehavior::Always => colored::control::set_override(true),
        ColorBehavior::Never => colored::control::set_override(false),
    }

    for warning in config.warnings() {
        ui.warning(warning);
    }

    match args.action {
        Action::Resolve(args) => resolve::run(&ui, &config, args),
        Action::ResolveUrl(args) => resolve_url::run(&ui, &config, &args),
        Action::List(args) => list::run(&ui, &config, &args),
        Action::Tree(args) => tree::run(&ui, &config, &args),
        Action::Clean(args) => clean::run(&mut ui, &config, &args),
        Action::Archive(args) => archive::run(&ui, &config, &args, true).await,
        Action::Unarchive(args) => {
            archive::run(&ui, &config, &args, false).await
        }
        Action::Fetch(args) => fetch::run(&ui, &config, &args),
        Action::Todo(args) => todo::run(&mut ui, &config, args).await,
        Action::Repo(args) => repo::run(&mut ui, &config, args).await,
        Action::Workspace(args) => workspace::run(&ui, &config, args),
        Action::Git(args) => git::run(&mut ui, &config, args).await,
        Action::Gh(args) => gh::run(&ui, &config, &args.args).await,
        Action::Pr(args) => pr::run(&ui, &config, args).await,
        Action::Identity(args) => identity::run(&mut ui, &config, args).await,
        Action::Clone(args) => clone::run(&mut ui, &config, args).await,
        Action::Rm(args) => rm::run(&ui, &config, args),
        Action::RefreshCache(args) => refresh_cache::run(&ui, &config, args),
        Action::Insert(args) => insert::run(&mut ui, &config, args).await,
        Action::Credential(args) => credential::run(&ui, &config, &args).await,
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn help_is_colored() {
        let help = Args::command().render_help().ansi().to_string();
        let header = AnsiColor::Green.on_default().bold();
        let literal = AnsiColor::Cyan.on_default().bold();

        assert!(
            help.contains(&format!("{header}Usage:{header:#}")),
            "{help}"
        );
        assert!(
            help.contains(&format!("{literal}clean{literal:#}")),
            "{help}"
        );
    }

    /// The command reference of the documentation is the help of the
    /// commands. With `UPDATE_DOCS` set, rewrite it instead.
    #[test]
    fn command_reference_is_up_to_date() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/src/commands.md");
        let options = clap_markdown::MarkdownOptions::new()
            .title("Commands".to_string())
            .show_footer(false);
        let reference = clap_markdown::help_markdown_command_custom(
            &Args::command().name("rt").bin_name("rt"),
            &options,
        );

        if std::env::var_os("UPDATE_DOCS").is_some() {
            std::fs::write(path, &reference)
                .expect("the documentation directory should be writable");
            return;
        }
        let documented = std::fs::read_to_string(path)
            .expect("the command reference should be in the documentation");
        assert!(
            documented == reference,
            "{path} differs from the help of the commands, rewrite it with \
             UPDATE_DOCS=1 cargo test command_reference_is_up_to_date"
        );
    }
}
