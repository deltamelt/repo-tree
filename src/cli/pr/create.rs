//! Create the pull request of a branch, and the stack it belongs to.
use std::error::Error;
use std::path::Path;

use clap::Args;

use super::github::GitHub;
use super::github::PullRequest;
use super::github::Stack;
use super::github::StackPlan;
use super::github::common_stack;
use super::github::join;
use super::recover;
use crate::cli::confirm;
use crate::cli::get_cwd;
use crate::cli::gh::repo_id_from_option;
use crate::config::Config;
use crate::forge::Forge;
use crate::repo_id::RepoId;
use crate::repository::Repository;
use crate::ui::Ui;
use crate::ui_info;
use crate::ui_warning;
use crate::version_control_system::VersionControlSystem;
use crate::version_control_system::jujutsu::stack;

/// Create the GitHub pull request of a bookmark of a Jujutsu repository.
///
/// When there are other bookmarks between `trunk()` and the bookmark, the pull
/// requests are stacked: each one is based on the previous one and they are
/// grouped in a GitHub stack. Only the pull request of the head is created,
/// the lower ones must exist already.
///
/// The bookmarks must be pushed, rt never pushes them. `gh` creates the pull
/// request, with the API token of the identity of the repository.
#[derive(Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of the command line"
)]
pub struct PrCreateArgs {
    /// Revset of the head of the stack, by default the closest bookmark. The
    /// revset aliases of your configuration are not available.
    #[arg(default_value = "heads(::@ & bookmarks())")]
    head_revset: String,
    /// GitHub repository, as `[HOST/]OWNER/REPO`, by default the one of the
    /// remote of `trunk()`.
    #[arg(long)]
    repo: Option<String>,
    /// Base branch of the bottom pull request, by default the one of
    /// `trunk()`.
    #[arg(long)]
    base: Option<String>,
    /// Mark the pull requests of the stack as ready for review.
    #[arg(long)]
    open: bool,
    /// Do not fetch before checking that the bookmarks are pushed.
    #[arg(long)]
    no_fetch: bool,
    /// Do not ask anything: rewrite the stack if needed, and do not look for
    /// the input of a previous failure.
    #[arg(long)]
    yes: bool,
    /// Print the commands changing something on GitHub without running them.
    #[arg(long)]
    dry_run: bool,
    /// Options given to `gh pr create`.
    #[command(flatten)]
    gh: GhCreateArgs,
}

/// Options of `gh pr create`, given to it as they are.
#[derive(Args)]
#[command(next_help_heading = "Options of gh pr create")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of the command line"
)]
struct GhCreateArgs {
    /// Title of the pull request.
    #[arg(short, long)]
    title: Option<String>,
    /// Body of the pull request.
    #[arg(short, long)]
    body: Option<String>,
    /// File to read the body from.
    #[arg(short = 'F', long)]
    body_file: Option<String>,
    /// Milestone to add the pull request to.
    #[arg(short, long)]
    milestone: Option<String>,
    /// Template to start the body from.
    #[arg(short = 'T', long)]
    template: Option<String>,
    /// File of the input of a previous failure to recover.
    #[arg(long)]
    recover: Option<String>,
    /// Reviewer to request, can be repeated.
    #[arg(short, long)]
    reviewer: Vec<String>,
    /// Person to assign, can be repeated.
    #[arg(short, long)]
    assignee: Vec<String>,
    /// Label to add, can be repeated.
    #[arg(short, long)]
    label: Vec<String>,
    /// Project to add the pull request to, can be repeated.
    #[arg(short, long)]
    project: Vec<String>,
    /// Create a draft.
    #[arg(short, long)]
    draft: bool,
    /// Use the commits for the title and the body.
    #[arg(short, long)]
    fill: bool,
    /// Use the first commit for the title and the body.
    #[arg(long)]
    fill_first: bool,
    /// Use the messages of the commits for the body.
    #[arg(long)]
    fill_verbose: bool,
    /// Write the title and the body in the editor.
    #[arg(short, long)]
    editor: bool,
    /// Create the pull request in the browser.
    #[arg(short, long)]
    web: bool,
    /// Do not let the maintainers push to the branch.
    #[arg(long)]
    no_maintainer_edit: bool,
    /// Other arguments for `gh pr create`.
    #[arg(last = true)]
    passthrough: Vec<String>,
}

impl GhCreateArgs {
    /// Get the arguments to give to `gh pr create`, recovering the input of
    /// the file `recover` if any.
    fn to_args(&self, recover: Option<&String>) -> Vec<String> {
        let mut ret = Vec::new();

        for (flag, value) in [
            ("--title", self.title.as_ref()),
            ("--body", self.body.as_ref()),
            ("--body-file", self.body_file.as_ref()),
            ("--milestone", self.milestone.as_ref()),
            ("--template", self.template.as_ref()),
            ("--recover", recover),
        ] {
            if let Some(value) = value {
                ret.extend([flag.to_string(), value.clone()]);
            }
        }
        for (flag, values) in [
            ("--reviewer", &self.reviewer),
            ("--assignee", &self.assignee),
            ("--label", &self.label),
            ("--project", &self.project),
        ] {
            for value in values {
                ret.extend([flag.to_string(), value.clone()]);
            }
        }
        for (flag, set) in [
            ("--draft", self.draft),
            ("--fill", self.fill),
            ("--fill-first", self.fill_first),
            ("--fill-verbose", self.fill_verbose),
            ("--editor", self.editor),
            ("--web", self.web),
            ("--no-maintainer-edit", self.no_maintainer_edit),
        ] {
            if set {
                ret.push(flag.to_string());
            }
        }
        ret.extend(self.passthrough.iter().cloned());

        ret
    }
}

/// The branches to make pull requests of, and what GitHub knows of them.
struct Branches {
    /// Names of the branches, from the bottom to the top of the stack.
    names: Vec<String>,
    /// Base branch of the bottom one.
    base: String,
    /// Open pull request of each branch.
    prs: Vec<Option<PullRequest>>,
    /// Stack the pull requests belong to.
    stack: Option<Stack>,
}

impl Branches {
    /// Get the branches from the bottom to the top, each with its base and
    /// its pull request.
    fn iter(
        &self,
    ) -> impl Iterator<Item = (&String, &String, Option<&PullRequest>)> {
        std::iter::once(&self.base)
            .chain(&self.names)
            .zip(&self.names)
            .zip(&self.prs)
            .map(|((base, name), pr)| (name, base, pr.as_ref()))
    }
}

/// Get the GitHub repository to create the pull requests in: the one given
/// by the user, or the one of the remote `remote`.
fn target(
    config: &Config,
    repository: &Repository,
    remote: &str,
    option: Option<&str>,
) -> Result<RepoId, Box<dyn Error>> {
    let remote_id = repository
        .get_vcs_repo(repository.get_latest_workspace())
        .get_remotes()?
        .into_iter()
        .find(|r| r.name == remote)
        .map(|r| RepoId::from_remote_url(&r.url));
    let ret = match (option, remote_id) {
        (Some(option), remote_id) => {
            let host = remote_id
                .and_then(Result::ok)
                .and_then(|id| id.remote)
                .map_or("github.com".to_string(), |r| r.host_url);
            repo_id_from_option(option, &host).ok_or_else(|| {
                format!("{option:?} is not of the form [HOST/]OWNER/REPO")
            })?
        }
        (None, Some(remote_id)) => remote_id?,
        (None, None) => {
            return Err(format!(
                "The repository has no remote {remote}, give the GitHub \
                 repository with --repo"
            )
            .into());
        }
    };

    if let Some(host) = ret.remote.as_ref().map(|r| &r.host_url)
        && config.forge(host).is_some_and(|f| *f != Forge::GitHub)
    {
        return Err(format!(
            "{host} is not a GitHub host, rt only creates the pull requests \
             of GitHub"
        )
        .into());
    }

    Ok(ret)
}

/// Tell what rewriting the existing stack does, and ask to confirm it.
/// `false` when the user refuses.
fn confirm_rewrite(
    ui: &Ui<'_>,
    args: &PrCreateArgs,
    names: &[String],
    stack: &Stack,
) -> Result<bool, Box<dyn Error>> {
    if names.len() < 2 {
        return Err(format!(
            "{} is not the bottom of its GitHub stack #{}, and a stack needs \
             two pull requests at least",
            join(names, ", "),
            stack.number
        )
        .into());
    }

    ui_warning!(
        ui,
        "The branches are inserted or reordered in the GitHub stack #{}: it \
         will be dissolved, the base of its pull requests changed, and \
         created again",
        stack.number
    );
    let dropped: Vec<&String> = stack
        .branches
        .iter()
        .filter(|branch| !names.contains(branch))
        .collect();
    if !dropped.is_empty() {
        ui_warning!(
            ui,
            "These branches will leave the stack: {}",
            join(dropped, ", ")
        );
    }

    Ok(args.yes || args.dry_run || confirm("Rewrite the stack?"))
}

/// Fetch, then check that the bookmarks are pushed to the remote.
fn check_pushed(
    ui: &Ui<'_>,
    repo_path: &Path,
    remote: &str,
    names: &[String],
    fetch: bool,
) -> Result<(), Box<dyn Error>> {
    if fetch {
        ui_info!(ui, "Fetching {remote}");
        stack::fetch(repo_path, remote)?;
    }

    let unpushed = stack::unpushed(repo_path, remote, names)?;
    if unpushed.is_empty() {
        Ok(())
    } else {
        Err(unpushed.describe(remote).into())
    }
}

/// Run `gh pr create` for a branch.
fn create_pr(
    ui: &Ui<'_>,
    github: &GitHub<'_, '_>,
    args: &PrCreateArgs,
    name: &str,
    base: &str,
) -> Result<(), Box<dyn Error>> {
    let recover = args.gh.recover.clone().or_else(|| {
        if args.yes || args.dry_run || args.gh.web {
            None
        } else {
            recover::choose(ui)
        }
    });

    github.create(name, base, args.gh.to_args(recover.as_ref()))
}

/// Create the pull request of the head if it has none, and get the numbers of
/// all of them. The head is missing from them in a dry run.
fn create_missing(
    ui: &Ui<'_>,
    github: &GitHub<'_, '_>,
    args: &PrCreateArgs,
    branches: &Branches,
) -> Result<Vec<u64>, Box<dyn Error>> {
    // Before creating anything.
    let (_, lower) = branches
        .prs
        .split_last()
        .ok_or("There is no branch to create a pull request for")?;
    let missing: Vec<&String> = branches
        .names
        .iter()
        .zip(lower)
        .filter(|(_, pr)| pr.is_none())
        .map(|(name, _)| name)
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "These lower branches have no open pull request: {}. Create them \
             first, from the bottom, with `rt pr create <BOOKMARK>`",
            join(missing, ", ")
        )
        .into());
    }

    let mut numbers = Vec::new();
    for (name, base, pr) in branches.iter() {
        if let Some(pr) = pr {
            numbers.push(pr.number);
            continue;
        }
        create_pr(ui, github, args, name, base)?;
        if !args.dry_run {
            let pr = github.pull_request(name)?.ok_or_else(|| {
                format!(
                    "The pull request of {name} is not found, run this \
                     command again once created to add it to the stack"
                )
            })?;
            numbers.push(pr.number);
        }
    }

    Ok(numbers)
}

/// Create the missing pull request, and make the branches a stack.
fn create_stack(
    ui: &Ui<'_>,
    github: &GitHub<'_, '_>,
    args: &PrCreateArgs,
    branches: &Branches,
    plan: &StackPlan,
) -> Result<(), Box<dyn Error>> {
    let numbers = create_missing(ui, github, args, branches)?;

    // The base of a stacked pull request cannot be changed.
    let stacked = match (&branches.stack, plan) {
        (Some(stack), StackPlan::Rewrite) => {
            github.unstack(stack)?;
            &[]
        }
        (Some(stack), _) => stack.branches.as_slice(),
        (None, _) => &[],
    };
    for (name, base, pr) in branches.iter() {
        let Some(pr) = pr.filter(|pr| pr.base_ref_name != *base) else {
            continue;
        };
        if stacked.contains(name) {
            return Err(format!(
                "The base of the pull request #{} ({name}) is {} instead of \
                 {base}, and cannot be changed as it is stacked",
                pr.number, pr.base_ref_name
            )
            .into());
        }
        github.set_base(pr.number, base)?;
    }

    if *plan == StackPlan::Nothing {
        ui.info("The stack is up to date");
    } else if numbers.len() < branches.names.len() {
        ui_info!(
            ui,
            "The pull requests would be stacked: {}",
            join(&branches.names, " -> ")
        );
    } else if let (StackPlan::Append(from), Some(stack)) =
        (plan, &branches.stack)
    {
        github.append_to_stack(stack, &numbers[*from..])?;
    } else {
        github.create_stack(&numbers)?;
    }

    if args.open {
        for number in numbers {
            github.mark_ready(number)?;
        }
    }

    Ok(())
}

/// Create the pull request.
async fn create(
    ui: &Ui<'_>,
    config: &Config,
    args: &PrCreateArgs,
) -> Result<i32, Box<dyn Error>> {
    let repository = Repository::discover_silent(config, &get_cwd(ui))?;
    if repository.vcs == VersionControlSystem::Git {
        return Err("rt pr create needs the bookmarks of a Jujutsu \
                    repository, use `rt gh pr create` in a Git one"
            .into());
    }
    let repo_path = repository.get_latest_workspace().path();

    let trunk = stack::trunk(repo_path)?;
    let base = args.base.clone().or(trunk.branch).ok_or(
        "trunk() has no bookmark to base the pull request on, give a branch \
         with --base",
    )?;
    let remote = trunk.remote;
    let repo_id = target(config, &repository, &remote, args.repo.as_deref())?;
    let names = stack::bookmarks(repo_path, &args.head_revset)?;
    ui_info!(
        ui,
        "Repository: {}, remote: {remote}\nBranches: {base} <- {}",
        repo_id.name,
        join(&names, " <- ")
    );

    let github = GitHub::new(ui, config, &repo_id, args.dry_run).await?;
    let prs = names
        .iter()
        .map(|name| github.pull_request(name))
        .collect::<Result<Vec<_>, _>>()?;
    let existing = common_stack(&prs)?;
    let plan = StackPlan::new(&names, existing.as_ref());

    if let (StackPlan::Rewrite, Some(stack)) = (&plan, &existing)
        && !confirm_rewrite(ui, args, &names, stack)?
    {
        ui.info("Aborting.");
        return Ok(1);
    }
    check_pushed(ui, repo_path, &remote, &names, !args.no_fetch)?;

    if let ([name], None) = (names.as_slice(), &existing) {
        create_pr(ui, &github, args, name, &base)?;
    } else {
        let branches = Branches {
            names,
            base,
            prs,
            stack: existing,
        };
        create_stack(ui, &github, args, &branches, &plan)?;
    }

    Ok(0)
}

/// Execute the `rt pr create` command.
pub async fn run(ui: &Ui<'_>, config: &Config, args: &PrCreateArgs) -> i32 {
    create(ui, config, args).await.unwrap_or_else(|err| {
        ui.error(err);
        1
    })
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    /// Parser of the options of `gh pr create` only.
    #[derive(Parser)]
    struct TestArgs {
        /// The options.
        #[command(flatten)]
        gh: GhCreateArgs,
    }

    #[test]
    fn gh_options_are_given_to_gh() {
        let args = TestArgs::parse_from([
            "test", "-t", "Title", "-b", "", "-r", "x", "-r", "y", "-d", "--",
            "--other",
        ]);

        assert_eq!(
            args.gh.to_args(Some(&"file".to_string())),
            [
                "--title",
                "Title",
                "--body",
                "",
                "--recover",
                "file",
                "--reviewer",
                "x",
                "--reviewer",
                "y",
                "--draft",
                "--other"
            ]
        );
    }
}
