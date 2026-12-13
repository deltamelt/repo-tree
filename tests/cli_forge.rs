//! Interaction with the forge API: the repositories are organized as the
//! forge describes them, asking with the API token of their identity.
mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use common::Env;
use common::FakeServer;
use common::HOST;
use common::stderr;
use common::stdout;

/// Answer of the API for the repository `owner/repo`, archived or not.
fn repository(archived: bool) -> String {
    format!(r#"{{"full_name": "owner/repo", "archived": {archived}}}"#)
}

/// Configure the test host as a GitHub forge, with `extra` configuration.
fn configure_forge(env: &Env, extra: &str) {
    configure_forge_of(env, "GitHub", extra);
}

/// Configure the test host as a `forge`, with `extra` configuration.
fn configure_forge_of(env: &Env, forge: &str, extra: &str) {
    env.write_raw_config(&format!(
        "root = '{}'\n\n[host.'{HOST}']\nname = 'example'\nforge = \
         '{forge}'\n\n[repository]\nignore = []\nextend_ignore = []\n\n{extra}",
        env.root.display()
    ));
}

/// Configure the test host as a GitHub forge, and an identity using the
/// API token `api` for it, and write that token in the secrets file.
fn configure_token(env: &Env) {
    configure_token_of(env, "GitHub");
}

/// Configure the test host as a `forge`, and an identity using the API
/// token `api` for it, and write that token in the secrets file.
fn configure_token_of(env: &Env, forge: &str) {
    configure_forge_of(
        env,
        forge,
        &format!(
            "[identities.default]\nname = 'Name'\nemail = \
             'name@example.test'\ntokens.'{HOST}' = {{ api = 'api' }}\n"
        ),
    );
    let secrets = env.config_home.join("repo-tree/secrets.toml");
    fs::write(&secrets, "[api]\ntoken = 'secret-api-token'\n")
        .expect("cannot write the secrets");
    fs::set_permissions(&secrets, fs::Permissions::from_mode(0o600))
        .expect("cannot restrict the secrets");
}

/// Run `rt clean --dry-run` against the fake API.
fn clean(env: &Env, server: &FakeServer) -> assert_cmd::assert::Assert {
    env.rt()
        .env("RT_GITHUB_API_URL", &server.url)
        .args(["clean", "--dry-run"])
        .assert()
        .success()
}

/// Answer of the API for the repository `owner/repo` renamed
/// `new-owner/new-repo`.
const RENAMED: &str =
    r#"{"full_name": "new-owner/new-repo", "archived": false}"#;

/// Check that `rt clean` follows the rename of the repository at
/// `owner/repo` on the forge, and return the new location of the repository.
fn clean_follows_rename(env: &Env) -> std::path::PathBuf {
    configure_token(env);
    let server = FakeServer::start(&[RENAMED]);

    let assert = env
        .rt()
        .env("RT_GITHUB_API_URL", &server.url)
        .arg("clean")
        .assert()
        .success();

    let out = stdout(&assert);
    assert!(
        out.contains(&format!(
            "- owner/repo: renamed new-owner/new-repo on its forge, remote {} \
             => {}",
            Env::remote_url("owner/repo"),
            Env::remote_url("new-owner/new-repo")
        )),
        "{out}\n{}",
        stderr(&assert)
    );
    // The forge is asked once, the new name comes from the same answer.
    assert_eq!(server.received().len(), 1);
    let moved = env.dev_workspace("new-owner/new-repo");
    assert!(moved.is_dir(), "{out}");
    assert!(!env.dev_path("owner").exists(), "{out}");
    moved
}

#[test]
fn renamed_git_repository_follows_the_forge() {
    let env = Env::new();
    env.git_repo(
        &env.dev_workspace("owner/repo"),
        Some(&Env::remote_url("owner/repo")),
    );

    let moved = clean_follows_rename(&env);

    assert_eq!(
        env.git(&moved, &["remote", "get-url", "origin"]).trim(),
        Env::remote_url("new-owner/new-repo")
    );
}

#[test]
fn renamed_jj_repository_follows_the_forge() {
    let env = Env::new();
    env.jj_repo(
        &env.dev_workspace("owner/repo"),
        Some(&Env::remote_url("owner/repo")),
    );

    let moved = clean_follows_rename(&env);

    assert_eq!(
        env.jj(&moved, &["git", "remote", "list"]).trim(),
        format!("origin {}", Env::remote_url("new-owner/new-repo"))
    );
}

#[test]
fn dry_run_does_not_follow_the_rename() {
    let env = Env::new();
    configure_token(&env);
    let repo = env.dev_workspace("owner/repo");
    env.git_repo(&repo, Some(&Env::remote_url("owner/repo")));
    let server = FakeServer::start(&[RENAMED]);

    let assert = clean(&env, &server);

    assert!(stdout(&assert).contains("renamed new-owner/new-repo"));
    assert_eq!(
        env.git(&repo, &["remote", "get-url", "origin"]).trim(),
        Env::remote_url("owner/repo")
    );
    server.received();
}

#[test]
fn archived_repository_moves_to_the_archive() {
    let env = Env::new();
    configure_token(&env);
    let repo = env.dev_workspace("owner/repo");
    env.git_repo(&repo, Some(&Env::remote_url("owner/repo")));
    let answer = repository(true);
    let server = FakeServer::start(&[&answer]);

    let assert = clean(&env, &server);

    let out = stdout(&assert);
    assert!(
        out.contains(&format!(
            "- owner/repo: {} => {}",
            repo.display(),
            env.root.join("archive/example/owner/repo").display()
        )),
        "{out}\n{}",
        stderr(&assert)
    );
    let requests = server.received();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/repos/owner/repo");
    assert_eq!(
        requests[0].authorization.as_deref(),
        Some("Bearer secret-api-token")
    );
}

#[test]
fn active_repository_stays_in_dev() {
    let env = Env::new();
    configure_token(&env);
    env.git_repo(
        &env.dev_workspace("owner/repo"),
        Some(&Env::remote_url("owner/repo")),
    );
    let answer = repository(false);
    let server = FakeServer::start(&[&answer]);

    let assert = clean(&env, &server);

    assert!(
        stdout(&assert).contains("All repositories are where they belong"),
        "{}",
        stderr(&assert)
    );
    server.received();
}

#[test]
fn without_api_token_the_api_is_asked_anonymously() {
    let env = Env::new();
    configure_forge(&env, "");
    env.git_repo(
        &env.dev_workspace("owner/repo"),
        Some(&Env::remote_url("owner/repo")),
    );
    let answer = repository(false);
    let server = FakeServer::start(&[&answer]);

    clean(&env, &server);

    let requests = server.received();
    assert_eq!(requests[0].authorization, None);
}

#[test]
fn rejected_token_is_explained() {
    let env = Env::new();
    configure_token(&env);
    let repo = env.dev_workspace("owner/repo");
    env.git_repo(&repo, Some(&Env::remote_url("owner/repo")));
    let server = FakeServer::start_with_status(&[(
        401,
        r#"{"message": "Bad credentials"}"#,
    )]);

    let assert = clean(&env, &server);

    let err = stderr(&assert);
    assert!(err.contains("Bad credentials"), "{err}");
    assert!(err.contains("rt identity login"), "{err}");
    // Nothing is moved when the forge cannot tell where it belongs.
    assert!(stdout(&assert).contains("All repositories are where they belong"));
    server.received();
}

/// Answer of the repository search, finding `owner/repo` cloned from
/// `url`.
fn search_answer(url: &str) -> String {
    format!(
        r#"{{"total_count": 1, "items": [{{"full_name": "owner/repo",
            "archived": true, "description": "A repository",
            "ssh_url": "{url}", "clone_url": "https://{HOST}/owner/repo"}}]}}"#
    )
}

#[test]
fn clone_searches_the_forge_for_its_argument() {
    let env = Env::new();
    configure_token(&env);
    let url = env.bare_remote("owner/repo");
    let answer = search_answer(&url);
    let server = FakeServer::start(&[&answer]);

    let mut tty = env.rt_tty(
        &["clone", "--host", HOST, "--vcs", "git", "repo user:owner"],
        &[("RT_GITHUB_API_URL", &server.url)],
    );
    let screen = tty.wait_for("1 repository");
    assert!(
        screen.contains("> owner/repo [archived]  A repository"),
        "{screen}"
    );
    tty.send("\r");
    let (code, screen) = tty.wait();

    assert_eq!(code, 0, "{screen}");
    // The search found it archived.
    let clone = env.root.join("archive/example/owner/repo");
    assert!(screen.contains(&clone.display().to_string()), "{screen}");
    assert_eq!(
        env.git(&clone, &["remote", "get-url", "origin"]).trim(),
        url
    );
    // The search answer is enough to clone, without asking for the
    // repository.
    let requests = server.received();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].path,
        "/search/repositories?q=repo+user%3Aowner&per_page=50"
    );
    assert_eq!(
        requests[0].authorization.as_deref(),
        Some("Bearer secret-api-token")
    );
}

#[test]
fn clone_searches_the_forge_on_enter_only() {
    let env = Env::new();
    configure_token(&env);
    let server = FakeServer::start(&[
        r#"[{"full_name": "me/mine", "description": null}]"#,
        &search_answer("unused"),
    ]);

    let mut tty = env.rt_tty(
        &["clone", "--host", HOST],
        &[("RT_GITHUB_API_URL", &server.url)],
    );
    tty.wait_for("Type the query, then Enter to search");
    // Without query, Enter lists the repositories of the user.
    tty.send("\r");
    tty.wait_for("me/mine");
    tty.send("rep");
    tty.wait_for("rep");
    // Typing alone searches nothing.
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        tty.screen().contains("Your repositories"),
        "{}",
        tty.screen()
    );
    tty.send("o\r");
    tty.wait_for("owner/repo");
    tty.send("\x1b");
    let (code, screen) = tty.wait();

    assert_eq!(code, 1, "{screen}");
    assert!(screen.contains("Nothing selected"), "{screen}");
    let requests = server.received();
    assert_eq!(requests[0].path, "/user/repos?sort=updated&per_page=100");
    assert_eq!(requests[1].path, "/search/repositories?q=repo&per_page=50");
}

/// Answer of the API for the repository `owner/repo`, fork of
/// `upstream/repo`.
const FORK: &str = r#"{"full_name": "owner/repo", "archived": false,
    "fork": true, "parent": {"full_name": "upstream/repo"}}"#;

/// Clone the fork `owner/repo` of `upstream/repo` from its URL with `vcs`,
/// and check the forge was asked about it once. Returns the clone.
fn clone_fork(env: &Env, vcs: &str) -> std::path::PathBuf {
    configure_token(env);
    let url = env.bare_remote("owner/repo");
    env.bare_remote("upstream/repo");
    let server = FakeServer::start(&[FORK]);

    let assert = env
        .rt()
        .env("RT_GITHUB_API_URL", &server.url)
        .args(["clone", "--vcs", vcs, &url])
        .assert()
        .success();

    assert!(
        stderr(&assert).contains(
            "owner/repo is a fork of upstream/repo, added as the remote \
             upstream"
        ),
        "{}",
        stderr(&assert)
    );
    let requests = server.received();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/repos/owner/repo");
    env.dev_workspace("owner/repo")
}

#[test]
fn git_clone_of_a_fork_adds_its_parent_as_remote() {
    let env = Env::new();

    let clone = clone_fork(&env, "git");

    assert_eq!(
        env.git(&clone, &["remote", "get-url", "origin"]).trim(),
        Env::remote_url("owner/repo")
    );
    assert_eq!(
        env.git(&clone, &["remote", "get-url", "upstream"]).trim(),
        Env::remote_url("upstream/repo")
    );
    // The parent is fetched.
    env.git(&clone, &["rev-parse", "--verify", "upstream/main"]);
}

#[test]
fn jj_clone_of_a_fork_adds_its_parent_as_remote() {
    let env = Env::new();

    let clone = clone_fork(&env, "jujutsu-git");

    assert_eq!(
        env.jj(&clone, &["git", "remote", "list"]),
        format!(
            "origin {}\nupstream {}\n",
            Env::remote_url("owner/repo"),
            Env::remote_url("upstream/repo")
        )
    );
    // The parent is fetched.
    env.jj(&clone, &["log", "-r", "main@upstream"]);
}

#[test]
fn clone_of_a_repository_which_is_no_fork_adds_no_remote() {
    let env = Env::new();
    configure_token(&env);
    let url = env.bare_remote("owner/repo");
    let answer = repository(false);
    let server = FakeServer::start(&[&answer]);

    env.rt()
        .env("RT_GITHUB_API_URL", &server.url)
        .args(["clone", "--vcs", "git", &url])
        .assert()
        .success();

    assert_eq!(
        env.git(&env.dev_workspace("owner/repo"), &["remote"])
            .trim(),
        "origin"
    );
    server.received();
}

#[test]
fn clone_of_a_fork_found_by_the_search_adds_its_parent_as_remote() {
    let env = Env::new();
    configure_token(&env);
    let url = env.bare_remote("owner/repo");
    env.bare_remote("upstream/repo");
    let found = format!(
        r#"{{"total_count": 1, "items": [{{"full_name": "owner/repo",
            "fork": true, "ssh_url": "{url}"}}]}}"#
    );
    let server = FakeServer::start(&[&found, FORK]);

    let mut tty = env.rt_tty(
        &["clone", "--host", HOST, "--vcs", "git", "repo"],
        &[("RT_GITHUB_API_URL", &server.url)],
    );
    tty.wait_for("owner/repo [fork]");
    tty.send("\r");
    let (code, screen) = tty.wait();

    assert_eq!(code, 0, "{screen}");
    assert_eq!(
        env.git(
            &env.dev_workspace("owner/repo"),
            &["remote", "get-url", "upstream"]
        )
        .trim(),
        Env::remote_url("upstream/repo")
    );
    // The search does not tell the parent: the fork is asked for.
    let requests = server.received();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].path, "/repos/owner/repo");
}

#[test]
fn clone_refuses_hosts_it_cannot_search() {
    let env = Env::new();
    configure_token(&env);

    let assert = env
        .rt()
        .args(["clone", "--host", "bitbucket.org", "repo"])
        .assert()
        .failure();

    assert!(
        stderr(&assert).contains("cannot search the forge of bitbucket.org")
    );
}

/// Answer of the GitLab API for the project `group/repo`, archived or not,
/// with `extra` fields.
fn gitlab_project(archived: bool, extra: &str) -> String {
    format!(
        r#"{{"id": 1, "path_with_namespace": "group/repo",
            "archived": {archived}{extra}}}"#
    )
}

#[test]
fn archived_gitlab_project_moves_to_the_archive() {
    let env = Env::new();
    configure_token_of(&env, "GitLab");
    let repo = env.dev_workspace("group/repo");
    env.git_repo(&repo, Some(&Env::remote_url("group/repo")));
    let answer = gitlab_project(true, "");
    let server = FakeServer::start(&[&answer]);

    let assert = env
        .rt()
        .env("RT_GITLAB_API_URL", &server.url)
        .args(["clean", "--dry-run"])
        .assert()
        .success();

    let out = stdout(&assert);
    assert!(
        out.contains(&format!(
            "- group/repo: {} => {}",
            repo.display(),
            env.root.join("archive/example/group/repo").display()
        )),
        "{out}\n{}",
        stderr(&assert)
    );
    let requests = server.received();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/projects/group%2Frepo");
    assert_eq!(
        requests[0].authorization.as_deref(),
        Some("Bearer secret-api-token")
    );
}

#[test]
fn renamed_gitlab_project_follows_the_forge() {
    let env = Env::new();
    configure_token_of(&env, "GitLab");
    let repo = env.dev_workspace("old/repo");
    env.git_repo(&repo, Some(&Env::remote_url("old/repo")));
    let server = FakeServer::start(&[r#"{"id": 1,
        "path_with_namespace": "group/sub/repo", "archived": false}"#]);

    env.rt()
        .env("RT_GITLAB_API_URL", &server.url)
        .arg("clean")
        .assert()
        .success();

    let moved = env.dev_workspace("group/sub/repo");
    assert_eq!(
        env.git(&moved, &["remote", "get-url", "origin"]).trim(),
        Env::remote_url("group/sub/repo")
    );
    assert_eq!(server.received()[0].path, "/projects/old%2Frepo");
}

#[test]
fn clone_searches_gitlab() {
    let env = Env::new();
    configure_token_of(&env, "GitLab");
    let url = env.bare_remote("group/repo");
    let found = format!(
        "[{}]",
        gitlab_project(
            false,
            &format!(r#", "description": "", "ssh_url_to_repo": "{url}""#)
        )
    );
    let server = FakeServer::start(&[&found]);

    let mut tty = env.rt_tty(
        &["clone", "--host", HOST, "--vcs", "git", "group/re"],
        &[("RT_GITLAB_API_URL", &server.url)],
    );
    tty.wait_for("> group/repo");
    tty.send("\r");
    let (code, screen) = tty.wait();

    assert_eq!(code, 0, "{screen}");
    assert_eq!(
        env.git(
            &env.dev_workspace("group/repo"),
            &["remote", "get-url", "origin"]
        )
        .trim(),
        url
    );
    let requests = server.received();
    assert_eq!(
        requests[0].path,
        "/groups/group/projects?search=re&include_subgroups=true&\
         order_by=last_activity_at&per_page=50"
    );
}

#[test]
fn clone_of_a_gitlab_fork_adds_its_parent_as_remote() {
    let env = Env::new();
    configure_token_of(&env, "GitLab");
    let url = env.bare_remote("group/repo");
    env.bare_remote("group/upstream/repo");
    let answer = gitlab_project(
        false,
        r#", "forked_from_project":
            {"path_with_namespace": "group/upstream/repo"}"#,
    );
    let server = FakeServer::start(&[&answer]);

    let assert = env
        .rt()
        .env("RT_GITLAB_API_URL", &server.url)
        .args(["clone", "--vcs", "git", &url])
        .assert()
        .success();

    // Named after the direct namespace of the parent.
    assert!(
        stderr(&assert).contains(
            "group/repo is a fork of group/upstream/repo, added as the remote \
             upstream"
        ),
        "{}",
        stderr(&assert)
    );
    assert_eq!(
        env.git(
            &env.dev_workspace("group/repo"),
            &["remote", "get-url", "upstream"]
        )
        .trim(),
        Env::remote_url("group/upstream/repo")
    );
    server.received();
}

#[test]
fn archived_forgejo_repository_moves_to_the_archive() {
    let env = Env::new();
    configure_token_of(&env, "Forgejo");
    let repo = env.dev_workspace("owner/repo");
    env.git_repo(&repo, Some(&Env::remote_url("owner/repo")));
    let answer = repository(true);
    let server = FakeServer::start(&[&answer]);

    let assert = env
        .rt()
        .env("RT_FORGEJO_API_URL", &server.url)
        .args(["clean", "--dry-run"])
        .assert()
        .success();

    assert!(
        stdout(&assert).contains(&format!(
            "- owner/repo: {} => {}",
            repo.display(),
            env.root.join("archive/example/owner/repo").display()
        )),
        "{}",
        stderr(&assert)
    );
    let requests = server.received();
    assert_eq!(requests[0].path, "/repos/owner/repo");
    assert_eq!(
        requests[0].authorization.as_deref(),
        Some("token secret-api-token")
    );
}

#[test]
fn clone_searches_forgejo_and_adds_the_parent_of_a_fork() {
    let env = Env::new();
    configure_token_of(&env, "Forgejo");
    let url = env.bare_remote("owner/repo");
    env.bare_remote("upstream/repo");
    let found = format!(
        r#"{{"ok": true, "data": [{{"full_name": "owner/repo",
            "fork": true, "ssh_url": "{url}"}}]}}"#
    );
    let server = FakeServer::start(&[&found, FORK]);

    let mut tty = env.rt_tty(
        &["clone", "--host", HOST, "--vcs", "git", "repo"],
        &[("RT_FORGEJO_API_URL", &server.url)],
    );
    tty.wait_for("> owner/repo [fork]");
    tty.send("\r");
    let (code, screen) = tty.wait();

    assert_eq!(code, 0, "{screen}");
    assert_eq!(
        env.git(
            &env.dev_workspace("owner/repo"),
            &["remote", "get-url", "upstream"]
        )
        .trim(),
        Env::remote_url("upstream/repo")
    );
    let requests = server.received();
    assert_eq!(requests[0].path, "/repos/search?q=repo&limit=50");
    assert_eq!(requests[1].path, "/repos/owner/repo");
}
