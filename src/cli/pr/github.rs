//! Pull requests and stacks of a GitHub repository, through `gh`.
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Display;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::process::Output;
use std::process::Stdio;

use colored::Colorize;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use which::which;

use crate::cli::gh::auth_env;
use crate::config::Config;
use crate::error::CommandError;
use crate::repo_id::RepoId;
use crate::ui::Ui;

/// A stack of pull requests, as known by GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    /// Number identifying the stack in the repository.
    pub number: u64,
    /// Branches of the open pull requests, from the bottom to the top.
    pub branches: Vec<String>,
}

/// An open pull request.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    /// Number of the pull request.
    pub number: u64,
    /// Branch it is to be merged into.
    pub base_ref_name: String,
    /// Whether its branch is in another repository, a fork.
    is_cross_repository: bool,
    /// Stack it belongs to.
    #[serde(skip)]
    pub stack: Option<Stack>,
}

/// A stack in the answers of the API.
#[derive(Deserialize)]
struct StackAnswer {
    /// Number of the stack.
    number: u64,
    /// Pull requests of the stack, from the bottom to the top.
    #[serde(default)]
    pull_requests: Vec<StackedAnswer>,
}

/// A pull request of a stack in the answers of the API.
#[derive(Deserialize)]
struct StackedAnswer {
    /// State of the pull request, `open` or not.
    state: String,
    /// Branch of the pull request.
    head: HeadAnswer,
}

/// The branch of a pull request in the answers of the API.
#[derive(Deserialize)]
struct HeadAnswer {
    /// Name of the branch.
    #[serde(rename = "ref")]
    name: String,
}

impl From<StackAnswer> for Stack {
    fn from(answer: StackAnswer) -> Self {
        Self {
            number: answer.number,
            branches: answer
                .pull_requests
                .into_iter()
                .filter(|pr| pr.state == "open")
                .map(|pr| pr.head.name)
                .collect(),
        }
    }
}

/// What is to be done on GitHub for the branches to be a stack.
///
/// Pull requests can only be added on top of a stack. To insert, reorder or
/// remove some, the stack has to be dissolved and created again.
#[derive(Debug, PartialEq, Eq)]
pub enum StackPlan {
    /// Nothing to do.
    Nothing,
    /// Create a stack of all the branches.
    Create,
    /// Add the branches from this index on to the existing stack.
    Append(usize),
    /// Dissolve the existing stack, then create it again.
    Rewrite,
}

impl StackPlan {
    /// Find out how to make a stack of `branches`, given the `existing` one.
    pub fn new(branches: &[String], existing: Option<&Stack>) -> Self {
        match existing {
            None if branches.len() < 2 => Self::Nothing,
            None => Self::Create,
            Some(stack) if stack.branches.starts_with(branches) => {
                Self::Nothing
            }
            Some(stack) if branches.starts_with(&stack.branches) => {
                Self::Append(stack.branches.len())
            }
            Some(_) => Self::Rewrite,
        }
    }
}

/// Run `gh` on a GitHub repository.
pub struct GitHub<'ui, 'config> {
    /// User interface the commands are printed on.
    ui: &'ui Ui<'config>,
    /// Path to `gh`.
    program: PathBuf,
    /// Environment variables selecting the host and the API token.
    env: Vec<(&'static str, String)>,
    /// Name of the repository, `owner/name`.
    repository: String,
    /// Only print the commands changing something.
    dry_run: bool,
}

impl<'ui, 'config> GitHub<'ui, 'config> {
    /// Prepare to run `gh` on the repository, with the API token of its
    /// identity, or the accounts of `gh` when no identity is configured.
    pub async fn new(
        ui: &'ui Ui<'config>,
        config: &Config,
        repo_id: &RepoId,
        dry_run: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let host = &repo_id
            .remote
            .as_ref()
            .ok_or_else(|| {
                format!("{} has no remote, it is not on GitHub", repo_id.name)
            })?
            .host_url;
        let program =
            which("gh").map_err(|err| format!("Unable to run gh: {err}"))?;
        let mut env = vec![("GH_HOST", host.clone())];
        env.extend(auth_env(ui, config, repo_id).await?);

        let ret = Self {
            ui,
            program,
            env,
            repository: repo_id.name.clone(),
            dry_run,
        };
        if config.identities.is_empty() {
            ret.check(
                ret.command(&["auth", "status", "--hostname", host])
                    .output(),
                "gh is not authenticated, log in with `gh auth login`",
            )?;
        }

        Ok(ret)
    }

    /// Build a `gh` command.
    fn command<S: AsRef<str>>(&self, args: &[S]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(args.iter().map(AsRef::as_ref))
            .envs(self.env.iter().map(|(name, value)| (name, value)));
        command
    }

    /// Print a command about to run, with its input if any.
    fn print<S: AsRef<str>>(
        &self,
        args: &[S],
        input: Option<&Value>,
        dry_run: bool,
    ) {
        let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
        let input =
            input.map_or_else(String::new, |input| format!(" <<< {input}"));
        let suffix = if dry_run { " (dry-run)" } else { "" };

        self.ui
            .info(format!("$ gh {}{input}{suffix}", args.join(" ")).dimmed());
    }

    /// Check that a command succeeded, or fail with `message` and its error
    /// output.
    #[expect(
        clippy::unused_self,
        reason = "every gh command is handled by the struct"
    )]
    fn check(
        &self,
        output: std::io::Result<Output>,
        message: &str,
    ) -> Result<Output, Box<dyn Error>> {
        let output = output.map_err(|err| format!("{message}: {err}"))?;

        if output.status.success() {
            Ok(output)
        } else {
            Err(format!(
                "{message}:\n{}",
                String::from_utf8_lossy(&output.stderr).trim_end()
            )
            .into())
        }
    }

    /// Run a command changing something, which can interact with the user.
    fn interact<S: AsRef<str>>(
        &self,
        args: &[S],
    ) -> Result<(), Box<dyn Error>> {
        self.print(args, None, self.dry_run);
        if self.dry_run {
            return Ok(());
        }

        let mut command = self.command(args);
        let status = command
            .status()
            .map_err(|err| format!("Unable to run gh: {err}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(Box::new(CommandError::new(&command, status, None)))
        }
    }

    /// Send a request to the REST API on `path`, relative to the repository,
    /// and get the answer, `None` when it is empty.
    fn api(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Option<Value>, Box<dyn Error>> {
        let endpoint = format!("repos/{}/{path}", self.repository);
        let mut args = vec!["api", "--method", method, &endpoint];
        if body.is_some() {
            args.extend(["--input", "-"]);
        }
        let dry_run = self.dry_run && method != "GET";
        self.print(&args, body, dry_run);
        if dry_run {
            return Ok(None);
        }

        let message = format!("GitHub refused {method} {endpoint}");
        let mut child = self
            .command(&args)
            .stdin(if body.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| format!("Unable to run gh: {err}"))?;
        if let (Some(body), Some(mut stdin)) = (body, child.stdin.take()) {
            stdin
                .write_all(body.to_string().as_bytes())
                .map_err(|err| {
                    format!("Unable to send the request to gh: {err}")
                })?;
        }
        let output = self.check(child.wait_with_output(), &message)?;

        if output.stdout.trim_ascii().is_empty() {
            return Ok(None);
        }
        serde_json::from_slice(&output.stdout)
            .map(Some)
            .map_err(|err| {
                format!("Unexpected answer to {method} {endpoint}: {err}")
                    .into()
            })
    }

    /// Get the open pull request of a branch of the repository, if any.
    pub fn pull_request(
        &self,
        branch: &str,
    ) -> Result<Option<PullRequest>, Box<dyn Error>> {
        let args = [
            "pr",
            "list",
            "--repo",
            &self.repository,
            "--head",
            branch,
            "--state",
            "open",
            "--json",
            "number,baseRefName,isCrossRepository",
        ];
        self.print(&args, None, false);
        let output = self.check(
            self.command(&args).output(),
            &format!("Unable to list the pull requests of {branch}"),
        )?;
        let prs: Vec<PullRequest> = serde_json::from_slice(&output.stdout)
            .map_err(|err| format!("Unexpected output of gh pr list: {err}"))?;

        // The forks can have a branch of the same name.
        let Some(mut pr) = prs.into_iter().find(|pr| !pr.is_cross_repository)
        else {
            return Ok(None);
        };
        pr.stack = self.stack(pr.number)?;

        Ok(Some(pr))
    }

    /// Get the stack of a pull request, if any.
    fn stack(&self, number: u64) -> Result<Option<Stack>, Box<dyn Error>> {
        let Some(answer) =
            self.api("GET", &format!("stacks?pull_request={number}"), None)?
        else {
            return Ok(None);
        };
        let stacks: Vec<StackAnswer> =
            serde_json::from_value(answer).map_err(|err| {
                format!("Unexpected stacks of the pull request {number}: {err}")
            })?;

        Ok(stacks.into_iter().next().map(Stack::from))
    }

    /// Run `gh pr create` for `branch`, to be merged into `base`, with the
    /// additional arguments `args`.
    pub fn create(
        &self,
        branch: &str,
        base: &str,
        args: Vec<String>,
    ) -> Result<(), Box<dyn Error>> {
        let mut command: Vec<String> = [
            "pr",
            "create",
            "--repo",
            &self.repository,
            "--head",
            branch,
            "--base",
            base,
        ]
        .map(String::from)
        .into();
        command.extend(args);

        self.interact(&command)
    }

    /// Change the base branch of a pull request, which must not be stacked.
    pub fn set_base(
        &self,
        number: u64,
        base: &str,
    ) -> Result<(), Box<dyn Error>> {
        self.api(
            "PATCH",
            &format!("pulls/{number}"),
            Some(&json!({ "base": base })),
        )
        .map(|_| ())
    }

    /// Create a stack of pull requests, from the bottom to the top.
    pub fn create_stack(&self, numbers: &[u64]) -> Result<(), Box<dyn Error>> {
        self.api("POST", "stacks", Some(&json!({ "pull_requests": numbers })))
            .map(|_| ())
    }

    /// Add pull requests on top of a stack.
    pub fn append_to_stack(
        &self,
        stack: &Stack,
        numbers: &[u64],
    ) -> Result<(), Box<dyn Error>> {
        self.api(
            "POST",
            &format!("stacks/{}/add", stack.number),
            Some(&json!({ "pull_requests": numbers })),
        )
        .map(|_| ())
    }

    /// Dissolve a stack.
    pub fn unstack(&self, stack: &Stack) -> Result<(), Box<dyn Error>> {
        let remaining = self.api(
            "POST",
            &format!("stacks/{}/unstack", stack.number),
            None,
        )?;

        // The answer is empty once dissolved, or the pull requests left.
        if remaining.is_some() {
            return Err(format!(
                "The stack #{} is not fully dissolved: some pull requests are \
                 locked, such as the ones queued for merge. Fix it on GitHub",
                stack.number
            )
            .into());
        }
        Ok(())
    }

    /// Mark a pull request as ready for review.
    pub fn mark_ready(&self, number: u64) -> Result<(), Box<dyn Error>> {
        self.interact(&[
            "pr",
            "ready",
            &number.to_string(),
            "--repo",
            &self.repository,
        ])
    }
}

/// Get the only stack the pull requests belong to, if any.
pub fn common_stack(
    prs: &[Option<PullRequest>],
) -> Result<Option<Stack>, Box<dyn Error>> {
    let stacks: BTreeMap<u64, &Stack> = prs
        .iter()
        .flatten()
        .filter_map(|pr| pr.stack.as_ref())
        .map(|stack| (stack.number, stack))
        .collect();

    if stacks.len() > 1 {
        return Err(format!(
            "The branches belong to several GitHub stacks ({}). Fix it on \
             GitHub",
            join(stacks.keys(), ", ")
        )
        .into());
    }

    Ok(stacks.into_values().next().cloned())
}

/// Join displayable items.
pub fn join<T: Display>(
    items: impl IntoIterator<Item = T>,
    separator: &str,
) -> String {
    items
        .into_iter()
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(separator)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a list of branches.
    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    /// Plan to make a stack of `branches` from a stack of `existing`.
    fn plan(branches: &[&str], existing: &[&str]) -> StackPlan {
        StackPlan::new(
            &names(branches),
            Some(&Stack {
                number: 1,
                branches: names(existing),
            }),
        )
    }

    /// Build a pull request in the stack `number`.
    fn stacked(number: u64) -> PullRequest {
        PullRequest {
            number: 1,
            base_ref_name: "main".to_string(),
            is_cross_repository: false,
            stack: Some(Stack {
                number,
                branches: names(&["a"]),
            }),
        }
    }

    #[test]
    fn plan_without_stack() {
        assert_eq!(StackPlan::new(&names(&["a"]), None), StackPlan::Nothing);
        assert_eq!(
            StackPlan::new(&names(&["a", "b"]), None),
            StackPlan::Create
        );
    }

    #[test]
    fn plan_same_or_lower_branches() {
        assert_eq!(plan(&["a", "b"], &["a", "b"]), StackPlan::Nothing);
        assert_eq!(plan(&["a", "b"], &["a", "b", "c"]), StackPlan::Nothing);
    }

    #[test]
    fn plan_branches_on_top() {
        assert_eq!(
            plan(&["a", "b", "c", "d"], &["a", "b"]),
            StackPlan::Append(2)
        );
    }

    #[test]
    fn plan_inserted_or_reordered_branches() {
        assert_eq!(plan(&["a", "x", "b"], &["a", "b"]), StackPlan::Rewrite);
        assert_eq!(plan(&["b", "a"], &["a", "b"]), StackPlan::Rewrite);
    }

    #[test]
    fn closed_pull_requests_are_not_in_the_stack() {
        let answer: StackAnswer = serde_json::from_str(
            r#"{"number": 7, "pull_requests": [
                {"state": "closed", "head": {"ref": "a"}},
                {"state": "open", "head": {"ref": "b"}}]}"#,
        )
        .expect("valid answer");

        assert_eq!(
            Stack::from(answer),
            Stack {
                number: 7,
                branches: names(&["b"])
            }
        );
    }

    #[test]
    fn several_stacks_are_refused() {
        assert!(common_stack(&[None]).expect("no stack").is_none());
        assert_eq!(
            common_stack(&[Some(stacked(1)), None, Some(stacked(1))])
                .expect("one stack")
                .map(|stack| stack.number),
            Some(1)
        );
        assert!(common_stack(&[Some(stacked(1)), Some(stacked(2))]).is_err());
    }
}
