//! Stacks of bookmarks: the bookmarks between `trunk()` and a revision, each
//! one being the branch of a pull request based on the previous one.
use std::error::Error;
use std::fmt::Write;
use std::path::Path;

use super::GIT_REMOTE;
use super::command::JujutsuCommand;

/// Remote used when `trunk()` is on none.
const DEFAULT_REMOTE: &str = "origin";

/// Names the main branch usually has, those `trunk()` looks for by default.
const TRUNK_NAMES: [&str; 3] = ["main", "master", "trunk"];

/// Template of the names of the local bookmarks of a commit, a JSON string
/// per line. The names are quoted differently when printed as they are.
const LOCAL_BOOKMARKS: &str =
    r#"local_bookmarks.map(|b| json(b.name()) ++ "\n").join("")"#;

/// Template of the remote bookmarks of a commit, a JSON array of the name and
/// the remote per line.
const REMOTE_BOOKMARKS: &str = r#"remote_bookmarks.map(|b| "[" ++ json(b.name()) ++ "," ++ json(b.remote()) ++ "]\n").join("")"#;

/// Template of the first local bookmark of each commit, as a JSON string.
const FIRST_LOCAL_BOOKMARK: &str =
    r#"if(local_bookmarks, json(local_bookmarks.first().name()) ++ "\n", "")"#;

/// The branch pull requests are merged into.
#[derive(Debug, PartialEq, Eq)]
pub struct Trunk {
    /// Name of the branch, `None` when `trunk()` has no bookmark.
    pub branch: Option<String>,
    /// Name of the remote it is on.
    pub remote: String,
}

/// Bookmarks which are not on the remote as they are locally.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unpushed {
    /// Bookmarks which are not on the remote.
    new: Vec<String>,
    /// Bookmarks different on the remote.
    changed: Vec<String>,
}

/// Quote a string for a revset.
fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Write a bookmark name as an argument for jj in a shell: jj parses it as a
/// symbol, to be quoted when it has unusual characters.
fn shell_argument(bookmark: &str) -> String {
    if bookmark
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
    {
        bookmark.to_string()
    } else {
        format!("'{}'", quote(bookmark).replace('\'', r"'\''"))
    }
}

/// Get the lines `template` outputs for the commits of `revset`, children
/// first. The aliases of the user are not available in the revset.
fn log(
    repo_path: &Path,
    revset: &str,
    template: &str,
) -> Result<Vec<String>, Box<dyn Error>> {
    JujutsuCommand::repo_without_user_config(repo_path)?
        .arg("log")
        .arg("--no-graph")
        .arg("--revisions")
        .arg(revset)
        .arg("--template")
        .arg(template)
        .output_lines()
}

/// Get the names a template outputs, as a JSON string per line.
fn names(
    repo_path: &Path,
    revset: &str,
    template: &str,
) -> Result<Vec<String>, Box<dyn Error>> {
    log(repo_path, revset, template)?
        .iter()
        .map(|line| {
            serde_json::from_str(line).map_err(|err| {
                format!("Unexpected bookmark {line:?} from jj log: {err}")
                    .into()
            })
        })
        .collect()
}

/// Choose the trunk among the `(name, remote)` remote bookmarks and the local
/// bookmarks of its commit. The remote ones come first, as a pull request
/// needs its base on the remote. Other bookmarks can be on the same commit,
/// such as the one of a branch just merged.
fn choose_trunk(
    remote_bookmarks: &[(String, String)],
    local_bookmarks: &[String],
) -> Trunk {
    let remote = remote_bookmarks
        .iter()
        .map(|(_, remote)| remote.as_str())
        .find(|remote| *remote != GIT_REMOTE);
    let candidates: Vec<&String> = remote_bookmarks
        .iter()
        .filter(|(_, r)| Some(r.as_str()) == remote)
        .map(|(name, _)| name)
        .chain(local_bookmarks)
        .collect();

    Trunk {
        branch: candidates
            .iter()
            .find(|name| TRUNK_NAMES.contains(&name.as_str()))
            .or_else(|| candidates.first())
            .map(ToString::to_string),
        remote: remote.unwrap_or(DEFAULT_REMOTE).to_string(),
    }
}

/// Get the branch of `trunk()` and its remote.
pub fn trunk(repo_path: &Path) -> Result<Trunk, Box<dyn Error>> {
    let remote_bookmarks = log(repo_path, "trunk()", REMOTE_BOOKMARKS)?
        .iter()
        .map(|line| {
            serde_json::from_str(line).map_err(|err| {
                format!(
                    "Unexpected remote bookmark {line:?} from jj log: {err}"
                )
            })
        })
        .collect::<Result<Vec<(String, String)>, _>>()?;

    Ok(choose_trunk(
        &remote_bookmarks,
        &names(repo_path, "trunk()", LOCAL_BOOKMARKS)?,
    ))
}

/// Get the bookmarks from `trunk()` to `head_revset`, from the bottom to the
/// top of the stack, one per commit. The bookmark of the head is always there,
/// even when it is in `trunk()`.
pub fn bookmarks(
    repo_path: &Path,
    head_revset: &str,
) -> Result<Vec<String>, Box<dyn Error>> {
    let head = names(repo_path, head_revset, FIRST_LOCAL_BOOKMARK)?
        .into_iter()
        .next()
        .ok_or_else(|| {
            format!("No bookmark found for the revset {head_revset:?}")
        })?;
    let mut stack: Vec<String> = Vec::new();

    for bookmark in names(
        repo_path,
        &format!("trunk()..({head_revset}) & bookmarks()"),
        FIRST_LOCAL_BOOKMARK,
    )?
    .into_iter()
    .rev()
    {
        // A conflicted bookmark is on several commits.
        if !stack.contains(&bookmark) {
            stack.push(bookmark);
        }
    }

    Ok(if stack.contains(&head) {
        stack
    } else {
        vec![head]
    })
}

/// Fetch the remote. Unlike the queries, it runs with the configuration of
/// the user, as the commits it rebases are written with their identity.
pub fn fetch(repo_path: &Path, remote: &str) -> Result<(), Box<dyn Error>> {
    JujutsuCommand::repo_with_snapshot(repo_path)?
        .arg("git")
        .arg("fetch")
        .arg("--remote")
        .arg(format!("exact:{}", quote(remote)))
        .status()
}

/// Find the bookmarks which are not on the remote as they are locally.
pub fn unpushed(
    repo_path: &Path,
    remote: &str,
    bookmarks: &[String],
) -> Result<Unpushed, Box<dyn Error>> {
    let commits = |revset: &str| log(repo_path, revset, r#"commit_id ++ "\n""#);
    let mut ret = Unpushed::default();

    for bookmark in bookmarks {
        let name = quote(bookmark);
        let pushed = commits(&format!(
            "remote_bookmarks(exact:{name}, remote=exact:{})",
            quote(remote)
        ))?;

        if pushed.is_empty() {
            ret.new.push(bookmark.clone());
        } else if commits(&format!("bookmarks(exact:{name})"))? != pushed {
            ret.changed.push(bookmark.clone());
        }
    }

    Ok(ret)
}

impl Unpushed {
    /// Find out if all the bookmarks are pushed.
    pub fn is_empty(&self) -> bool {
        self.new.is_empty() && self.changed.is_empty()
    }

    /// Explain which bookmarks are not pushed to `remote`, and how to push
    /// them.
    pub fn describe(&self, remote: &str) -> String {
        let mut ret =
            String::from("Some bookmarks of the stack are not pushed");
        let mut command = format!("jj git push --remote {remote}");

        for (label, bookmarks) in [
            ("not on the remote", &self.new),
            ("different from the remote", &self.changed),
        ] {
            if !bookmarks.is_empty() {
                // Writing to a string cannot fail.
                let _ = write!(ret, "\n  {label}: {}", bookmarks.join(", "));
            }
            for bookmark in bookmarks {
                let _ =
                    write!(command, " --bookmark {}", shell_argument(bookmark));
            }
        }

        format!("{ret}\nPush them, then run this command again:\n  {command}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build `(name, remote)` remote bookmarks.
    fn remotes(bookmarks: &[(&str, &str)]) -> Vec<(String, String)> {
        bookmarks
            .iter()
            .map(|(name, remote)| (name.to_string(), remote.to_string()))
            .collect()
    }

    /// Build the expected trunk.
    fn expected(branch: Option<&str>, remote: &str) -> Trunk {
        Trunk {
            branch: branch.map(ToString::to_string),
            remote: remote.to_string(),
        }
    }

    #[test]
    fn trunk_with_only_a_remote_bookmark() {
        assert_eq!(
            choose_trunk(&remotes(&[("dev", "git"), ("dev", "up")]), &[]),
            expected(Some("dev"), "up")
        );
    }

    #[test]
    fn trunk_is_not_a_branch_just_merged() {
        assert_eq!(
            choose_trunk(
                &remotes(&[("feature", "origin"), ("main", "origin")]),
                &["feature".to_string()]
            ),
            expected(Some("main"), "origin")
        );
    }

    #[test]
    fn trunk_without_remote() {
        assert_eq!(
            choose_trunk(&[], &["dev".to_string()]),
            expected(Some("dev"), "origin")
        );
        assert_eq!(choose_trunk(&[], &[]), expected(None, "origin"));
    }

    #[test]
    fn quoted_strings() {
        assert_eq!(quote(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn unusual_names_are_quoted_for_the_shell() {
        assert_eq!(shell_argument("feat/a-1.x"), "feat/a-1.x");
        assert_eq!(shell_argument("fix#1"), r#"'"fix#1"'"#);
        assert_eq!(shell_argument("it's"), r#"'"it'\''s"'"#);
    }

    #[test]
    fn unpushed_bookmarks_come_with_the_command_to_push_them() {
        let unpushed = Unpushed {
            new: vec!["x".to_string()],
            changed: vec!["b".to_string(), "c".to_string()],
        };

        assert_eq!(
            unpushed.describe("origin"),
            "Some bookmarks of the stack are not pushed\n  not on the remote: \
             x\n  different from the remote: b, c\nPush them, then run this \
             command again:\n  jj git push --remote origin --bookmark x \
             --bookmark b --bookmark c"
        );
    }
}
