//! Interact with Git worktrees.
//!
//! A linked worktree has a `.git` file pointing to its administrative
//! directory, `.git/worktrees/<name>` in the main worktree, which holds a
//! `commondir` file. A submodule also has a `.git` file, pointing to
//! `.git/modules/<name>` of its super-project, without `commondir`.
use std::error::Error;
use std::fs::create_dir_all;
use std::fs::read_dir;
use std::fs::read_to_string;
use std::path::Path;
use std::path::PathBuf;

use super::command::GitCommand;
use crate::utils::normalize;
use crate::version_control_system::VcsWorkspace;

/// Get the directory the `.git` file of `root` points to, `None` when `root`
/// has no `.git` file.
fn read_git_file(root: &Path) -> Option<PathBuf> {
    let content = read_to_string(root.join(".git")).ok()?;
    let target = content.trim_end().strip_prefix("gitdir: ")?;

    Some(normalize(&root.join(target)))
}

/// Find out if `root` is a linked worktree, rather than the main worktree or a
/// submodule.
pub fn is_linked(root: &Path) -> bool {
    read_git_file(root).is_some_and(|dir| dir.join("commondir").is_file())
}

/// Get the name of the linked worktree at `root`, `None` if `root` is not a
/// linked worktree.
pub fn name(root: &Path) -> Option<String> {
    read_git_file(root)
        .filter(|dir| dir.join("commondir").is_file())
        .and_then(|dir| dir.file_name()?.to_str().map(String::from))
}

/// Get the Git directory shared by all the worktrees of the repository
/// `root` belongs to. The Git directory of a submodule is its own.
pub fn common_dir(root: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let git = root.join(".git");

    if git.is_dir() {
        return Ok(git.canonicalize()?);
    }

    let dir = read_git_file(root)
        .ok_or_else(|| format!("{} is not a Git repository", root.display()))?;
    let link = dir.join("commondir");
    let shared = if link.is_file() {
        dir.join(read_to_string(&link)?.trim_end())
    } else {
        dir
    };

    Ok(shared.canonicalize()?)
}

/// List the linked worktrees recorded in the Git directory `common_dir`.
/// The main worktree is not listed. Only files are read, so that this is
/// cheap enough to be done for all the repositories.
pub fn list(common_dir: &Path) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
    let worktrees_dir = common_dir.join("worktrees");

    if !worktrees_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut worktrees = Vec::new();
    for entry in read_dir(&worktrees_dir)? {
        let admin_dir = entry?.path();
        let Ok(gitdir) = read_to_string(admin_dir.join("gitdir")) else {
            // Not a worktree administrative directory.
            continue;
        };
        let Some(name) = admin_dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        // The file contains the path of the `.git` file of the worktree,
        // relative to the administrative directory or absolute.
        let git_file = normalize(&admin_dir.join(gitdir.trim_end()));
        let Some(path) = git_file.parent() else {
            continue;
        };
        worktrees.push(VcsWorkspace {
            name: name.to_string(),
            path: path.to_path_buf(),
        });
    }
    worktrees.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(worktrees)
}

/// Add a linked worktree of the repository `repo_path` at `destination`.
/// Git names it after the last component of `destination`.
pub fn add(repo_path: &Path, destination: &Path) -> Result<(), Box<dyn Error>> {
    if destination.exists() {
        return Err(format!(
            "Destination {} of the worktree already exists",
            destination.display()
        )
        .into());
    }

    if let Some(parent) = destination.parent() {
        create_dir_all(parent)?;
    }

    GitCommand::repo(repo_path)?
        .arg("worktree")
        .arg("add")
        .arg(destination)
        .status()
}

/// Remove the linked worktree at `path`, from the repository `repo_path`. Git
/// refuses to remove a worktree with changes.
pub fn remove(repo_path: &Path, path: &Path) -> Result<(), Box<dyn Error>> {
    GitCommand::repo(repo_path)?
        .arg("worktree")
        .arg("remove")
        .arg(path)
        .status()
}

/// Forget the linked worktrees of the repository `repo_path` whose directory
/// does not exist anymore, and return them.
pub fn prune(repo_path: &Path) -> Result<Vec<VcsWorkspace>, Box<dyn Error>> {
    let missing: Vec<VcsWorkspace> = list(&common_dir(repo_path)?)?
        .into_iter()
        .filter(|w| !w.path.exists())
        .collect();

    if !missing.is_empty() {
        GitCommand::repo(repo_path)?
            .arg("worktree")
            .arg("prune")
            .status()?;
    }

    Ok(missing)
}

/// Update the links between the main worktree `main_root` and the linked
/// worktrees at `paths`, after they moved.
pub fn repair(
    main_root: &Path,
    paths: &[PathBuf],
) -> Result<(), Box<dyn Error>> {
    // Keep the links relative when they are, as Jujutsu makes them, instead
    // of making them absolute.
    let relative = GitCommand::repo(main_root)?
        .arg("config")
        .arg("--type=bool")
        .arg("--get")
        .arg("extensions.relativeWorktrees")
        .output_lines_fallible()?
        == ["true"];
    let mut command = GitCommand::repo(main_root)?;
    if relative {
        command.arg("-c").arg("worktree.useRelativePaths=true");
    }
    command.arg("worktree").arg("repair");
    for path in paths {
        command.arg(path);
    }

    command.status()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Write `content` in the file `path`, creating its parent directories.
    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().expect("has a parent"))
            .expect("cannot create directory");
        fs::write(path, content).expect("cannot write file");
    }

    /// Lay out the files of a main worktree `main` and of a linked worktree
    /// `ws`, as Git does with relative paths.
    fn worktrees() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("cannot create directory");
        let root = dir.path();
        fs::create_dir_all(root.join("main/.git")).expect("cannot create dir");
        write(&root.join("ws/.git"), "gitdir: ../main/.git/worktrees/ws\n");
        write(&root.join("main/.git/worktrees/ws/commondir"), "../..\n");
        write(
            &root.join("main/.git/worktrees/ws/gitdir"),
            "../../../../ws/.git\n",
        );
        write(&root.join("sub/.git"), "gitdir: ../main/.git/modules/sub\n");
        fs::create_dir_all(root.join("main/.git/modules/sub"))
            .expect("cannot create directory");
        dir
    }

    #[test]
    fn linked_worktrees_are_not_submodules() {
        let dir = worktrees();

        assert!(is_linked(&dir.path().join("ws")));
        assert!(!is_linked(&dir.path().join("main")));
        assert!(!is_linked(&dir.path().join("sub")));
        assert_eq!(name(&dir.path().join("ws")).as_deref(), Some("ws"));
        assert_eq!(name(&dir.path().join("sub")), None);
    }

    #[test]
    fn worktrees_share_the_common_dir() {
        let dir = worktrees();
        let expected =
            dir.path().join("main/.git").canonicalize().expect("exists");

        assert_eq!(
            common_dir(&dir.path().join("main")).expect("main"),
            expected
        );
        assert_eq!(
            common_dir(&dir.path().join("ws")).expect("worktree"),
            expected
        );
        assert_eq!(
            common_dir(&dir.path().join("sub")).expect("submodule"),
            dir.path()
                .join("main/.git/modules/sub")
                .canonicalize()
                .expect("exists")
        );
        assert!(common_dir(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn list_linked_worktrees() {
        let dir = worktrees();
        let common_dir = dir.path().join("main/.git");

        assert_eq!(
            list(&common_dir).expect("readable"),
            [VcsWorkspace {
                name: "ws".into(),
                path: dir.path().join("ws"),
            }]
        );
        assert_eq!(list(&dir.path().join("missing")).expect("none"), []);
    }
}
