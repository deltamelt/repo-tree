//! `rt clean`: move the repositories where they belong and remove the empty
//! directories.
mod common;

use std::path::Path;

use common::Env;
use common::stderr;
use common::stdout;

#[test]
fn clean_tree_has_nothing_to_do() {
    let env = Env::new();
    env.git_repo(
        &env.dev_workspace("owner/repo"),
        Some(&Env::remote_url("owner/repo")),
    );
    env.git_repo(&env.root.join("local/project"), None);

    let assert = env.rt().arg("clean").assert().success();

    assert_eq!(
        stdout(&assert),
        "All repositories are where they belong\nNo empty directories to \
         remove\n"
    );
}

#[test]
fn misplaced_repositories_are_moved() {
    let env = Env::new();
    let misplaced = env.dev_path("wrong/place");
    env.git_repo(&misplaced, Some(&Env::remote_url("owner/repo")));
    let local = env.dev_path("local-project");
    env.git_repo(&local, None);

    let assert = env.rt().arg("clean").assert().success();

    let out = stdout(&assert);
    assert!(out.contains("Repositories to move:"), "{out}");
    assert!(
        out.contains(&format!(
            "- owner/repo: {} => {}",
            misplaced.display(),
            env.dev_workspace("owner/repo").display()
        )),
        "{out}"
    );
    assert!(env.dev_workspace("owner/repo").join(".git").is_dir());
    assert!(env.root.join("local/local-project/.git").is_dir());
    // The directories left empty by the moves are removed.
    assert!(!env.dev_path("wrong").exists());
}

#[test]
fn dry_run_changes_nothing_and_terminates() {
    let env = Env::new();
    let misplaced = env.dev_path("wrong/place");
    env.git_repo(&misplaced, Some(&Env::remote_url("owner/repo")));
    let empty = env.dev_path("empty/nested");
    std::fs::create_dir_all(&empty).expect("cannot create directory");

    let assert = env.rt().args(["clean", "--dry-run"]).assert().success();

    let out = stdout(&assert);
    assert!(out.contains("Repositories to move:"), "{out}");
    assert!(
        out.contains(&format!(
            "Empty directory to remove: {}",
            empty.display()
        )),
        "{out}"
    );
    assert!(misplaced.join(".git").is_dir());
    assert!(empty.is_dir());
}

#[test]
fn dry_run_forgets_no_workspace() {
    let env = Env::new();
    let main = env.dev_workspace("owner/repo");
    env.jj_repo(&main, Some(&Env::remote_url("owner/repo")));
    let ws = env.jj_workspace(&main, "ws");
    std::fs::remove_dir_all(&ws).expect("cannot remove the workspace");

    env.rt().args(["clean", "--dry-run"]).assert().success();

    let workspaces = env.jj(&main, &["workspace", "list"]);
    assert!(workspaces.contains("ws:"), "{workspaces}");
}

#[test]
fn nested_empty_directories_are_removed() {
    let env = Env::new();
    let repo = env.dev_workspace("owner/repo");
    env.git_repo(&repo, Some(&Env::remote_url("owner/repo")));
    std::fs::create_dir_all(env.dev_path("a/b/c")).expect("cannot create");

    env.rt().arg("clean").assert().success();

    assert!(!env.dev_path("a").exists());
    assert!(repo.join(".git").is_dir());
    // Git keeps empty directories in its own directory, they are not touched.
    assert!(repo.join(".git/refs/tags").is_dir());
}

#[test]
fn named_workspaces_are_where_they_belong() {
    let env = Env::new();
    let main = env.dev_workspace("owner/repo");
    env.jj_repo(&main, Some(&Env::remote_url("owner/repo")));
    let ws = env.jj_workspace(&main, "ws");

    let assert = env.rt().arg("clean").assert().success();

    assert!(
        stdout(&assert).starts_with("All repositories are where they belong"),
        "{}",
        stdout(&assert)
    );
    assert!(ws.join(".jj").is_dir());
}

/// Check that the jj workspaces `workspaces` of the repository `main` are
/// the ones listed by Jujutsu, and that both Jujutsu and Git find the
/// repository from each of them.
fn assert_linked(env: &Env, main: &Path, workspaces: &[(&str, &Path)]) {
    let listed = env.jj(
        main,
        &[
            "workspace",
            "list",
            "-T",
            "name ++ \" \" ++ root ++ \"\\n\"",
        ],
    );
    for (name, path) in workspaces {
        assert!(
            listed.contains(&format!("{name} {}\n", path.display())),
            "{listed}"
        );
        env.jj(path, &["status"]);
        env.git(path, &["status"]);
    }
}

#[test]
fn moved_workspaces_stay_linked() {
    let env = Env::new();
    // The repository was renamed on the forge: the main workspace and the
    // other one both move.
    let main = env.dev_workspace("old/repo");
    env.jj_repo(&main, Some(&Env::remote_url("new/repo")));
    let ws = env.jj_workspace(&main, "ws");
    // A workspace outside the repo tree does not move, but the main one
    // does.
    let outside = env.outside.join("review");
    env.jj(
        &main,
        &[
            "workspace",
            "add",
            "--name",
            "review",
            outside.to_str().expect("UTF-8 path"),
        ],
    );

    env.rt().arg("clean").assert().success();

    let main = env.dev_workspace("new/repo");
    let ws_moved = env.dev_path("new/repo/ws");
    assert!(!ws.exists());
    assert!(!env.dev_path("old").exists());
    assert_linked(
        &env,
        &main,
        &[("default", &main), ("ws", &ws_moved), ("review", &outside)],
    );
    let worktrees = env.git(&main, &["worktree", "list", "--porcelain"]);
    assert!(
        worktrees.contains(&format!("worktree {}\n", ws_moved.display())),
        "{worktrees}"
    );

    // Refreshing the cache keeps the workspaces.
    env.rt().arg("refresh-cache").assert().success();
    let workspaces = env.jj(&main, &["workspace", "list"]);
    assert!(workspaces.contains("ws:"), "{workspaces}");
}

#[test]
fn flat_tree_is_migrated() {
    let env = Env::new();
    // A jj repository with a workspace next to it, and one in the former
    // agent tree-space.
    let main = env.dev_path("owner/repo");
    env.jj_repo(&main, Some(&Env::remote_url("owner/repo")));
    let sibling = main.with_file_name("repo-ws");
    env.jj(
        &main,
        &[
            "workspace",
            "add",
            "--name",
            "ws",
            sibling.to_str().expect("UTF-8"),
        ],
    );
    let agent = env.root.join("agent/example/owner/repo");
    std::fs::create_dir_all(agent.parent().expect("has a parent"))
        .expect("cannot create directory");
    env.jj(
        &main,
        &[
            "workspace",
            "add",
            "--name",
            "agent",
            agent.to_str().expect("UTF-8"),
        ],
    );
    // A Git repository with a worktree next to it.
    let plain = env.dev_path("owner/plain");
    env.git_repo(&plain, Some(&Env::remote_url("owner/plain")));
    let feature = plain.with_file_name("plain-feature");
    env.git(
        &plain,
        &["worktree", "add", feature.to_str().expect("UTF-8")],
    );

    let assert = env.rt().arg("clean").assert().success();

    let out = stdout(&assert);
    let main_moved = env.dev_workspace("owner/repo");
    assert!(
        out.contains(&format!(
            "- owner/repo: {} => {}",
            main.display(),
            main_moved.display()
        )),
        "{out}"
    );
    assert_linked(
        &env,
        &main_moved,
        &[
            ("default", &main_moved),
            ("ws", &env.dev_path("owner/repo/ws")),
            ("agent", &env.dev_path("owner/repo/agent")),
        ],
    );
    assert!(!sibling.exists());
    assert!(!env.root.join("agent").exists());
    // Git keeps the relative links Jujutsu made.
    let git_file = std::fs::read_to_string(env.dev_path("owner/repo/ws/.git"))
        .expect("the workspace is a Git worktree");
    assert!(git_file.starts_with("gitdir: ../"), "{git_file}");

    let plain_moved = env.dev_workspace("owner/plain");
    let feature_moved = env.dev_path("owner/plain/plain-feature");
    let worktrees = env.git(&plain_moved, &["worktree", "list", "--porcelain"]);
    assert!(
        worktrees.contains(&format!("worktree {}\n", feature_moved.display())),
        "{worktrees}"
    );
    env.git(&feature_moved, &["status"]);
    assert!(!feature.exists());

    let assert = env.rt().arg("clean").assert().success();
    assert!(
        stdout(&assert).starts_with("All repositories are where they belong"),
        "{}",
        stdout(&assert)
    );
}

#[test]
fn workspaces_of_an_archived_repository_do_not_move() {
    let env = Env::new();
    let main = env.root.join("archive/example/owner/repo");
    env.jj_repo(&main, Some(&Env::remote_url("owner/repo")));
    let ws = env.jj_workspace(&main, "ws");

    let assert = env.rt().arg("clean").assert().success();

    assert!(
        stdout(&assert).starts_with("All repositories are where they belong"),
        "{}",
        stdout(&assert)
    );
    assert!(
        stderr(&assert).contains("have no workspaces. Remove the workspace"),
        "{}",
        stderr(&assert)
    );
    assert!(main.join(".jj").is_dir());
    assert!(ws.join(".jj").is_dir());
}

#[test]
fn failing_move_is_reported() {
    let env = Env::new();
    let misplaced = env.dev_path("wrong/place");
    env.git_repo(&misplaced, Some(&Env::remote_url("owner/repo")));
    // Something already lives at the expected location.
    common::write(&env.dev_workspace("owner/repo").join("file"), "");

    let assert = env.rt().arg("clean").assert().code(1);

    assert!(
        stderr(&assert).contains(&format!(
            "Cannot move {} to {}",
            misplaced.display(),
            env.dev_workspace("owner/repo").display()
        )),
        "{}",
        stderr(&assert)
    );
    assert!(misplaced.join(".git").is_dir());
}

#[test]
fn failing_removal_is_reported_and_terminates() {
    use std::os::unix::fs::PermissionsExt;

    let env = Env::new();
    let parent = env.dev_path("locked");
    std::fs::create_dir_all(parent.join("empty")).expect("cannot create");
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555))
        .expect("cannot change permissions");

    let assert = env.rt().arg("clean").assert();

    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755))
        .expect("cannot change permissions");
    let assert = assert.code(1);
    assert!(
        stderr(&assert).contains("Cannot remove"),
        "{}",
        stderr(&assert)
    );
}
