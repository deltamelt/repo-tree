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
    env.write_raw_config(&format!(
        "root = '{}'\n\n[host.'{HOST}']\nname = 'example'\nforge = \
         'GitHub'\n\n[repository]\nignore = []\nextend_ignore = []\n\n{extra}",
        env.root.display()
    ));
}

/// Configure an identity using the API token `api` for the test host, and
/// write that token in the secrets file.
fn configure_token(env: &Env) {
    configure_forge(
        env,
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
