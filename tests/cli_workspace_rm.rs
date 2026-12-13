//! `rt workspace` and `rt rm`: manage the workspaces and the repositories.
mod common;

use std::path::Path;
use std::path::PathBuf;

use common::Env;
use common::stderr;
use common::stdout;

/// Run `rt args` from the directory `dir`, with `input` as standard input.
fn rt_in(
    env: &Env,
    dir: &Path,
    args: &str,
    input: &str,
) -> assert_cmd::assert::Assert {
    env.sh(&format!(
        "cd '{}' && exec \"$RT\" --color never {args}",
        dir.display()
    ))
    .write_stdin(input)
    .assert()
}

#[test]
fn workspace_add_from_the_repository() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "jujutsu-git");

    let assert = rt_in(&env, &repo, "workspace add ws", "").success();

    let ws = env.dev_path("owner/repo/ws");
    assert_eq!(stdout(&assert), format!("{}\n", ws.display()));
    assert!(ws.join(".jj").is_dir());
    assert!(env.jj(&repo, &["workspace", "list"]).contains("ws:"));
    let assert = env.rt().arg("list").assert().success();
    assert_eq!(
        common::sorted_lines(&stdout(&assert)),
        [repo.display().to_string(), ws.display().to_string()]
    );
}

#[test]
fn workspace_add_by_identifier() {
    let env = Env::new();
    env.clone("owner/repo", "jujutsu");

    env.rt()
        .args(["workspace", "add", "ws", "repo"])
        .assert()
        .success();

    assert!(env.dev_path("owner/repo/ws/.jj").is_dir());
}

#[test]
fn workspace_add_to_existing_destination_fails() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "jujutsu-git");
    common::write(&env.dev_path("owner/repo/ws/file"), "");

    let assert = rt_in(&env, &repo, "workspace add ws", "").code(1);

    assert!(
        stderr(&assert).contains("already exists"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn workspace_add_with_invalid_name_fails() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "jujutsu-git");

    for name in ["default", "a/b", ".."] {
        let assert =
            rt_in(&env, &repo, &format!("workspace add '{name}'"), "").code(1);
        assert!(
            stderr(&assert).contains("Invalid workspace name"),
            "{}",
            stderr(&assert)
        );
    }
}

#[test]
fn workspace_add_twice_fails() {
    let env = Env::new();
    let (repo, _) = repo_with_workspace(&env);
    std::fs::remove_dir_all(env.dev_path("owner/repo/ws"))
        .expect("cannot remove the workspace");
    std::fs::create_dir_all(env.dev_path("owner/repo/ws"))
        .expect("cannot create directory");

    let assert = rt_in(&env, &repo, "workspace add ws", "").code(1);

    assert!(
        stderr(&assert).contains("already has a workspace named ws"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn workspace_of_git_repository_is_a_worktree() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "git");

    rt_in(&env, &repo, "workspace add feature", "").success();

    let ws = env.dev_path("owner/repo/feature");
    assert!(ws.join(".git").is_file());
    let worktrees = env.git(&repo, &["worktree", "list", "--porcelain"]);
    assert!(
        worktrees.contains(&format!("worktree {}\n", ws.display())),
        "{worktrees}"
    );
    let assert = env.rt().arg("list").assert().success();
    assert_eq!(
        common::sorted_lines(&stdout(&assert)),
        [repo.display().to_string(), ws.display().to_string()]
    );

    rt_in(&env, &ws, "workspace rm --force", "").success();

    assert!(!ws.exists());
    assert!(repo.join(".git").is_dir());
    let worktrees = env.git(&repo, &["worktree", "list", "--porcelain"]);
    assert!(!worktrees.contains("feature"), "{worktrees}");
}

#[test]
fn workspace_add_to_local_repository_fails() {
    let env = Env::new();
    let repo = env.root.join("local/project");
    env.jj_repo(&repo, None);

    let assert = rt_in(&env, &repo, "workspace add ws", "").code(1);

    assert!(
        stderr(&assert).contains(
            "The repository project must be in the dev tree-space to have \
             workspaces"
        ),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn workspace_add_outside_of_a_repository_fails() {
    let env = Env::new();

    let assert = rt_in(&env, &env.outside, "workspace add ws", "").code(2);

    assert!(
        stderr(&assert).contains("Current directory is not a repository"),
        "{}",
        stderr(&assert)
    );
}

/// Repository `owner/repo` with the workspace `ws`, and the path of both.
fn repo_with_workspace(env: &Env) -> (PathBuf, PathBuf) {
    let repo = env.clone("owner/repo", "jujutsu-git");
    rt_in(env, &repo, "workspace add ws", "").success();
    (repo, env.dev_path("owner/repo/ws"))
}

#[test]
fn workspace_rm_asks_for_confirmation() {
    let env = Env::new();
    let (repo, ws) = repo_with_workspace(&env);

    for input in ["n\n", "", "yes\n"] {
        let assert = rt_in(&env, &repo, "workspace rm ws", input).code(1);
        assert!(stdout(&assert).contains("[y/N]"), "{}", stdout(&assert));
        assert!(stdout(&assert).contains("Aborting."), "{}", stdout(&assert));
        assert!(ws.is_dir(), "{input:?}");
    }

    rt_in(&env, &repo, "workspace rm ws", "Y\n").success();

    assert!(!ws.exists());
    assert!(repo.is_dir());
    assert!(!env.jj(&repo, &["workspace", "list"]).contains("ws:"));
}

#[test]
fn workspace_rm_of_the_current_workspace() {
    let env = Env::new();
    let (repo, ws) = repo_with_workspace(&env);

    let assert = rt_in(&env, &ws, "workspace rm --force", "").success();

    assert!(!stdout(&assert).contains("[y/N]"), "{}", stdout(&assert));
    assert!(!ws.exists());
    let assert = env.rt().arg("list").assert().success();
    assert_eq!(stdout(&assert), format!("{}\n", repo.display()));
}

#[test]
fn workspace_rm_by_identifier() {
    let env = Env::new();
    let (_, ws) = repo_with_workspace(&env);

    env.rt()
        .args(["workspace", "rm", "--force", "ws", "owner/repo"])
        .assert()
        .success();

    assert!(!ws.exists());
}

#[test]
fn workspace_rm_of_the_main_workspace_fails() {
    let env = Env::new();
    let (repo, _) = repo_with_workspace(&env);

    let assert = rt_in(&env, &repo, "workspace rm --force", "").code(2);

    assert!(
        stderr(&assert).contains("is the main workspace of the repository"),
        "{}",
        stderr(&assert)
    );
    assert!(repo.join(".jj").is_dir());
}

#[test]
fn workspace_rm_without_workspace_fails() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "jujutsu-git");

    let assert = rt_in(&env, &repo, "workspace rm --force ws", "").code(2);

    assert!(
        stderr(&assert).contains("does not have a workspace named ws"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn rm_asks_for_confirmation() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "git");

    let assert = env
        .rt()
        .args(["rm", "repo"])
        .write_stdin("n\n")
        .assert()
        .code(1);

    assert!(stdout(&assert).contains("Aborting."), "{}", stdout(&assert));
    assert!(repo.join(".git").is_dir());
    assert!(
        stderr(&assert)
            .contains("Unable to check if the repository has unpushed"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn rm_removes_every_workspace() {
    let env = Env::new();
    let (repo, ws) = repo_with_workspace(&env);
    env.clone("owner/other", "git");

    env.rt()
        .args(["rm", "--force", "owner/repo"])
        .assert()
        .success();

    assert!(!repo.exists());
    assert!(!ws.exists());
    assert!(!env.dev_path("owner/repo").exists());
    assert!(env.dev_workspace("owner/other").join(".git").is_dir());
    let assert = env.rt().arg("list").assert().success();
    assert_eq!(
        stdout(&assert),
        format!("{}\n", env.dev_workspace("owner/other").display())
    );
}

#[test]
fn rm_warns_about_unpushed_commits() {
    let env = Env::new();
    let repo = env.clone("owner/repo", "jujutsu-git");
    env.jj_commit(&repo, "file", "change\n");

    let assert = env
        .rt()
        .args(["rm", "repo"])
        .write_stdin("y\n")
        .assert()
        .success();

    assert!(
        stderr(&assert).contains("The repository has unpushed commits"),
        "{}",
        stderr(&assert)
    );
    assert!(!repo.exists());
}

#[test]
fn rm_unknown_repository_fails() {
    let env = Env::new();
    env.clone("owner/repo", "git");

    let assert = env.rt().args(["rm", "--force", "zzzz"]).assert().code(2);

    assert!(
        stderr(&assert).contains("No repository found matching"),
        "{}",
        stderr(&assert)
    );
    assert!(env.dev_workspace("owner/repo").is_dir());
}
