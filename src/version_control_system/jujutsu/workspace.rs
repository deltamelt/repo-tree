//! Interact with jujutsu workspaces.

use std::error::Error;
use std::fs::create_dir_all;
use std::fs::read_to_string;
use std::fs::write;
use std::path::Path;
use std::path::PathBuf;

use pathdiff::diff_paths;

use super::super::VcsWorkspace;
use super::super::git::worktree;
use super::super::relocate;
use super::super::rename_dirs;
use super::command::JujutsuCommand;
use super::get_jj_dir;
use super::get_repo_dir;
use super::workspace_store::StoreEntry;
use super::workspace_store::read_store;
use super::workspace_store::write_store;
use crate::utils::normalize;

/// Name of the workspace Jujutsu creates with the repository.
pub const DEFAULT_WORKSPACE: &str = "default";

/// List all workspaces associated with the specified repository.
pub fn list_workspaces(
    repo_path: &Path,
) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
    parse_workspace_list(
        &JujutsuCommand::repo(repo_path)?
            .arg("workspace")
            .arg("list")
            .arg("--template")
            .arg(r#"name ++ "\t" ++ root ++ "\n""#)
            .output_lines()?,
    )
}

/// Parse the output of `jj workspace list`, with a template giving a
/// workspace per line, with its name and root separated by a tab.
fn parse_workspace_list(
    lines: &[String],
) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
    lines
        .iter()
        .map(|line| {
            let (name, path) = line.split_once('\t').ok_or_else(|| {
                format!("Unexpected line in jj workspace list output: {line:?}")
            })?;
            Ok(VcsWorkspace {
                name: name.to_string(),
                path: PathBuf::from(path),
            })
        })
        .collect()
}

/// Read the workspaces recorded in the workspace store of the repository the
/// workspace `workspace_path` belongs to, with their absolute path. Return
/// them with the root of the main workspace.
fn read_workspaces(
    workspace_path: &Path,
) -> Result<(PathBuf, Vec<VcsWorkspace>), Box<dyn Error>> {
    let repo_dir = get_repo_dir(&get_jj_dir(workspace_path))?.canonicalize()?;
    let main_root = repo_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| {
            format!("Unexpected Jujutsu repository {}", repo_dir.display())
        })?
        .to_path_buf();
    let workspaces = read_store(&repo_dir.join("workspace_store"))?
        .into_iter()
        .map(|entry| VcsWorkspace {
            name: entry.name,
            path: normalize(&repo_dir.join(entry.path)),
        })
        .collect();

    Ok((main_root, workspaces))
}

/// List the workspaces of the repository the workspace `workspace_path`
/// belongs to, other than the main one, from its workspace store.
pub fn list_from_store(
    workspace_path: &Path,
) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
    let (main_root, workspaces) = read_workspaces(workspace_path)?;

    Ok(workspaces
        .into_iter()
        .filter(|w| w.path != main_root)
        .collect())
}

/// Get the name of the workspace at `workspace_path`, `None` for the main
/// workspace, which holds the repository. A workspace missing from the
/// workspace store is named after its directory.
pub fn name(workspace_path: &Path) -> Result<Option<String>, Box<dyn Error>> {
    if get_jj_dir(workspace_path).join("repo").is_dir() {
        return Ok(None);
    }

    let path = workspace_path.canonicalize()?;
    let (_, workspaces) = read_workspaces(workspace_path)?;

    Ok(Some(
        workspaces
            .into_iter()
            .find(|w| w.path == path)
            .map(|w| w.name)
            .or_else(|| {
                path.file_name().and_then(|n| n.to_str()).map(String::from)
            })
            .ok_or_else(|| {
                format!("No workspace name for {}", path.display())
            })?,
    ))
}

/// Add a new workspace.
pub fn add_workspace(
    repo_path: &Path,
    name: &str,
    destination: &Path,
) -> Result<(), Box<dyn Error>> {
    if destination.exists() {
        return Err(format!(
            "Destination {} of the workspace already exists",
            destination.display()
        )
        .into());
    }

    // Create the parent directory where to put the workspace.
    if let Some(parent) = destination.parent() {
        if parent.exists() && !parent.is_dir() {
            return Err(format!(
                "Destination parent directory {} is not a directory",
                parent.display()
            )
            .into());
        }
        create_dir_all(parent)?;
    }

    JujutsuCommand::repo_with_snapshot(repo_path)?
        .arg("workspace")
        .arg("add")
        .arg("--name")
        .arg(name)
        .arg(destination)
        .status()
}

/// Forget a Jujutsu workspace.
/// This will not delete the workspace repository files and folder.
/// A workspace which repository files and folder are deleted, will not be
/// forgotten automatically by Jujutsu.
pub fn forget_workspace(
    repo_path: &Path,
    name: &str,
) -> Result<(), Box<dyn Error>> {
    if name == DEFAULT_WORKSPACE {
        return Err(format!(
            "Refusing to forget the default workspace of {}",
            repo_path.display()
        )
        .into());
    }

    JujutsuCommand::repo(repo_path)?
        .arg("workspace")
        .arg("forget")
        .arg(name)
        .status()
}

/// Path of `path` relative to `base`.
fn relative(path: &Path, base: &Path) -> Result<PathBuf, Box<dyn Error>> {
    diff_paths(path, base).ok_or_else(|| {
        format!(
            "Cannot express {} relative to {}",
            path.display(),
            base.display()
        )
        .into()
    })
}

/// Move workspaces of the repository the workspace `workspace_path`
/// belongs to, given as `(from, to)` paths.
///
/// A Jujutsu workspace finds the repository through the relative path in
/// its `.jj/repo` file, and the repository records the path of each
/// workspace in its workspace store, relative to the repository directory
/// `.jj/repo`. Both are updated after the moves, for
/// all the workspaces of the repository: moving the main workspace changes
/// the paths relative to it too. In a repository `colocated` with Git, the
/// workspaces are Git worktrees too, whose links Git repairs.
pub fn move_workspaces(
    workspace_path: &Path,
    moves: &[(PathBuf, PathBuf)],
    colocated: bool,
) -> Result<(), Box<dyn Error>> {
    let repo_dir = get_repo_dir(&get_jj_dir(workspace_path))?.canonicalize()?;
    let main_root = repo_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| {
            format!("Unexpected Jujutsu repository {}", repo_dir.display())
        })?
        .to_path_buf();
    let store_dir = repo_dir.join("workspace_store");
    // Read before moving anything, to refuse a store which cannot be
    // updated, and to resolve the paths from the former location.
    let workspaces: Vec<(String, PathBuf)> = read_store(&store_dir)?
        .into_iter()
        .map(|entry| (entry.name, normalize(&repo_dir.join(entry.path))))
        .collect();

    let (done, result) = rename_dirs(moves);
    if done.is_empty() {
        return result;
    }

    let main_root = relocate(&done, &main_root);
    let repo_dir = main_root.join(".jj").join("repo");
    let store_dir = repo_dir.join("workspace_store");
    let mut roots = Vec::new();

    if !workspaces.is_empty() {
        let mut entries = Vec::new();
        for (name, path) in workspaces {
            let path = relocate(&done, &path);
            entries.push(StoreEntry {
                name,
                path: relative(&path, &repo_dir)?,
            });
            roots.push(path);
        }
        write_store(&store_dir, &entries)?;
    }
    roots.extend(done.into_iter().map(|m| m.to));
    roots.sort();
    roots.dedup();

    // The other workspaces point to the repository of the main one.
    for root in &roots {
        let jj_dir = get_jj_dir(root);
        let link = jj_dir.join("repo");
        if *root == main_root || !link.is_file() {
            continue;
        }
        let target = relative(&repo_dir, &jj_dir)?;
        let target = target.to_str().ok_or_else(|| {
            format!("The path {} is not valid UTF-8", target.display())
        })?;
        // Jujutsu reads the path as it is, without a final new line.
        if read_to_string(&link)? != target {
            write(&link, target)?;
        }
    }

    if colocated {
        let worktrees: Vec<PathBuf> = roots
            .into_iter()
            .filter(|root| {
                // The link of a moved worktree may be broken: only check
                // that it is one.
                *root != main_root && root.join(".git").is_file()
            })
            .collect();
        if !worktrees.is_empty() {
            worktree::repair(&main_root, &worktrees)?;
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_workspaces() {
        assert_eq!(
            parse_workspace_list(&[
                "default\t/tree/dev/example/o/r".to_string(),
                "agent\t/tree/agent/example/o/r with space".to_string(),
            ])
            .expect("valid workspaces"),
            [
                VcsWorkspace {
                    name: "default".into(),
                    path: PathBuf::from("/tree/dev/example/o/r"),
                },
                VcsWorkspace {
                    name: "agent".into(),
                    path: PathBuf::from("/tree/agent/example/o/r with space"),
                },
            ]
        );
    }

    #[test]
    fn parse_malformed_workspace_fails() {
        assert!(parse_workspace_list(&["default /tree".to_string()]).is_err());
    }

    #[test]
    fn add_workspace_to_existing_destination_fails() {
        let dir = tempfile::tempdir().expect("cannot create directory");
        let file = dir.path().join("file");
        std::fs::write(&file, "").expect("cannot create file");

        for destination in [dir.path().to_path_buf(), file.clone()] {
            let error = add_workspace(dir.path(), "agent", &destination)
                .expect_err("existing destination");
            assert!(error.to_string().contains("already exists"), "{error}");
        }

        let error = add_workspace(dir.path(), "agent", &file.join("ws"))
            .expect_err("parent is a file");
        assert!(error.to_string().contains("not a directory"), "{error}");
    }
}
