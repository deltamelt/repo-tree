//! `rt identity login`: obtain a token with the OAuth device flow.
mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use common::Env;
use common::FakeServer;
use common::stderr;
use common::stdout;

/// Answer of the device code endpoint.
const DEVICE_CODE: &str = r#"{"device_code": "device", "user_code": "ABCD-1234",
    "verification_uri": "https://github.com/login/device",
    "expires_in": 900, "interval": 0}"#;

/// Answer of the token endpoint while the user has not entered the code.
const PENDING: &str = r#"{"error": "authorization_pending",
    "error_description": "The authorization request is still pending."}"#;

/// Answer of the token endpoint once the user entered the code.
const TOKEN: &str = r#"{"access_token": "ghu_access", "expires_in": 28800,
    "refresh_token": "ghr_refresh", "refresh_token_expires_in": 15897600,
    "token_type": "bearer", "scope": ""}"#;

/// Identities using the token `login` for github.com.
const IDENTITIES: &str = "
[identities.default]
name = 'Default Name'
email = 'default@example.test'
tokens.'github.com' = { git = 'login', api = 'login' }
";

/// Run `rt identity login` with `args` against the fake server.
fn login(env: &Env, server: &FakeServer, args: &[&str]) -> assert_cmd::Command {
    let mut cmd = env.rt();
    cmd.env("RT_OAUTH_URL", &server.url)
        .args(["identity", "login"])
        .args(args);
    cmd
}

#[test]
fn login_stores_the_token_for_the_identities() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    let server = FakeServer::start(&[DEVICE_CODE, PENDING, TOKEN]);

    let assert = login(&env, &server, &["login"]).assert().success();

    let err = stderr(&assert);
    assert!(
        err.contains(
            "Open https://github.com/login/device and enter the code ABCD-1234"
        ),
        "{err}"
    );
    assert!(err.contains("Logged in to github.com"), "{err}");
    // The identities already use the token.
    assert!(!err.contains("Use it in an identity"), "{err}");

    let requests = server.requests();
    assert_eq!(
        requests[0],
        "/login/device/code \
         client_id=Ov23liNv1WZ65cXFygCP&scope=repo+gist+read%\
         3Aorg+workflow+offline_access"
    );
    assert_eq!(
        requests[2],
        "/login/oauth/access_token \
         client_id=Ov23liNv1WZ65cXFygCP&device_code=device&grant_type=urn%\
         3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"
    );

    let tokens = env.tokens_file();
    let mode = fs::metadata(&tokens)
        .expect("tokens are stored")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let content = fs::read_to_string(&tokens).expect("cannot read tokens");
    assert!(content.contains("[login]"), "{content}");
    assert!(content.contains("ghr_refresh"), "{content}");

    let assert = env
        .rt()
        .args(["credential", "get"])
        .write_stdin("protocol=https\nhost=github.com\npath=owner/repo.git\n\n")
        .assert()
        .success();
    assert_eq!(
        stdout(&assert),
        "username=x-access-token\npassword=ghu_access\n"
    );
}

#[test]
fn login_hints_at_the_identity_configuration() {
    let env = Env::new();
    let server = FakeServer::start(&[DEVICE_CODE, TOKEN]);

    let assert = login(&env, &server, &["new"]).assert().success();

    assert!(
        stderr(&assert).contains(
            "Use it in an identity: tokens.'github.com' = { git = 'new', api \
             = 'new' }"
        ),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn login_uses_the_configured_oauth_app() {
    let env = Env::new();
    env.write_raw_config(&format!(
        "root = '{}'\n\n[host.'example.test']\nname = 'example'\nforge = \
         'GitHub'\noauth_client_id = 'enterprise-app'\n",
        env.root.display()
    ));
    let server = FakeServer::start(&[DEVICE_CODE, TOKEN]);

    login(&env, &server, &["enterprise", "--host", "example.test"])
        .assert()
        .success();

    assert!(
        server.requests()[0].contains("client_id=enterprise-app&"),
        "the configured app is used"
    );
}

#[test]
fn login_refuses_hosts_which_are_neither_github_nor_gitlab() {
    let env = Env::new();
    let server = FakeServer::start(&[]);

    let assert = login(&env, &server, &["berg", "--host", "codeberg.org"])
        .assert()
        .code(1);

    assert!(
        stderr(&assert)
            .contains("codeberg.org is neither a GitHub nor a GitLab host"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn login_to_gitlab_com_uses_the_rt_oauth_application() {
    let env = Env::new();
    let server = FakeServer::start(&[DEVICE_CODE, GITLAB_TOKEN]);

    login(&env, &server, &["lab", "--host", "gitlab.com"])
        .assert()
        .success();

    assert_eq!(
        server.requests()[0],
        "/oauth/authorize_device \
         client_id=e4aac427bbc1936b671dcc329fecd7e3767c4f45ec214f319cb4553a13cc5118\
         &scope=api+read_repository+write_repository"
    );
}

#[test]
fn login_to_a_gitlab_instance_needs_an_oauth_application() {
    let env = Env::new();
    env.write_raw_config(&format!(
        "root = '{}'\n\n[host.'example.test']\nname = 'example'\nforge = \
         'GitLab'\n",
        env.root.display()
    ));
    let server = FakeServer::start(&[]);

    let assert = login(&env, &server, &["lab", "--host", "example.test"])
        .assert()
        .code(1);

    assert!(
        stderr(&assert).contains("host.'example.test'.oauth_client_id"),
        "{}",
        stderr(&assert)
    );
}

/// Configuration of the test host as a GitLab forge with the OAuth
/// application `lab-app`, and an identity using the token `lab` for it.
fn gitlab_config(env: &Env) -> String {
    format!(
        "root = '{}'\n\n[host.'example.test']\nname = 'example'\nforge = \
         'GitLab'\noauth_client_id = 'lab-app'\n\n[identities.default]\nname \
         = 'Name'\nemail = 'name@example.test'\ntokens.'example.test' = {{ \
         git = 'lab', api = 'lab' }}\n",
        env.root.display()
    )
}

/// Answer of the GitLab token endpoint: its tokens last 2 hours, the
/// refresh token does not expire.
const GITLAB_TOKEN: &str = r#"{"access_token": "glo_access",
    "token_type": "Bearer", "expires_in": 7200,
    "refresh_token": "glr_refresh", "scope": "api", "created_at": 1}"#;

/// Run `rt credential get` for an example.test repository against the fake
/// server.
fn gitlab_credential(env: &Env, server: &FakeServer) -> String {
    let assert = env
        .rt()
        .env("RT_OAUTH_URL", &server.url)
        .args(["credential", "get"])
        .write_stdin(
            "protocol=https\nhost=example.test\npath=group/repo.git\n\n",
        )
        .assert()
        .success();
    stdout(&assert)
}

#[test]
fn login_to_gitlab_with_its_device_flow() {
    let env = Env::new();
    env.write_raw_config(&gitlab_config(&env));
    let server = FakeServer::start(&[
        r#"{"device_code": "device", "user_code": "WXYZ",
            "verification_uri": "https://example.test/oauth/device",
            "expires_in": 300, "interval": 0}"#,
        GITLAB_TOKEN,
    ]);

    let assert = login(&env, &server, &["lab", "--host", "example.test"])
        .assert()
        .success();

    assert!(
        stderr(&assert).contains(
            "Open https://example.test/oauth/device and enter the code WXYZ"
        ),
        "{}",
        stderr(&assert)
    );
    let requests = server.requests();
    assert_eq!(
        requests[0],
        "/oauth/authorize_device \
         client_id=lab-app&scope=api+read_repository+write_repository"
    );
    assert_eq!(
        requests[1],
        "/oauth/token \
         client_id=lab-app&device_code=device&grant_type=urn%3Aietf%3Aparams%\
         3Aoauth%3Agrant-type%3Adevice_code"
    );
    assert_eq!(
        gitlab_credential(&env, &FakeServer::start(&[])),
        "username=oauth2\npassword=glo_access\n"
    );
}

#[test]
fn expired_gitlab_token_is_renewed_by_gitlab() {
    let env = Env::new();
    env.write_raw_config(&gitlab_config(&env));
    let tokens = env.tokens_file();
    common::write(
        &tokens,
        "[lab]\nforge = 'GitLab'\nhost = 'example.test'\nclient_id = \
         'lab-app'\naccess_token = 'glo_old'\nexpires_at = \
         '2026-01-01T00:00:00Z'\nrefresh_token = 'glr_old'\n",
    );
    fs::set_permissions(&tokens, fs::Permissions::from_mode(0o600))
        .expect("cannot set the permissions of the tokens");
    let server = FakeServer::start(&[GITLAB_TOKEN]);

    assert_eq!(
        gitlab_credential(&env, &server),
        "username=oauth2\npassword=glo_access\n"
    );
    assert_eq!(
        server.requests(),
        ["/oauth/token \
          client_id=lab-app&grant_type=refresh_token&refresh_token=glr_old"]
    );
}

#[test]
fn login_refuses_the_names_of_the_secrets_file() {
    let env = Env::new();
    let secrets = env.config_home.join("repo-tree/secrets.toml");
    common::write(&secrets, "[taken]\ntoken = 'token'\n");
    fs::set_permissions(&secrets, fs::Permissions::from_mode(0o600))
        .expect("cannot set the permissions of the secrets");
    let server = FakeServer::start(&[]);

    let assert = login(&env, &server, &["taken"]).assert().code(1);

    assert!(
        stderr(&assert).contains("already has a token \"taken\""),
        "{}",
        stderr(&assert)
    );
    assert!(!env.tokens_file().exists());
}

#[test]
fn login_reports_a_disabled_device_flow() {
    let env = Env::new();
    let server = FakeServer::start(&[r#"{"error": "device_flow_disabled"}"#]);

    let assert = login(&env, &server, &["login"]).assert().code(1);

    assert!(
        stderr(&assert).contains(
            "The device flow is not enabled for the OAuth app \
             Ov23liNv1WZ65cXFygCP"
        ),
        "{}",
        stderr(&assert)
    );
}

/// Store the token `login` for github.com, its access token expiring at
/// `expires_at` and its refresh token at `refresh_expires_at`.
fn store_token(env: &Env, expires_at: &str, refresh_expires_at: &str) {
    let tokens = env.tokens_file();
    common::write(
        &tokens,
        &format!(
            "[login]\nhost = 'github.com'\nclient_id = 'app'\naccess_token = \
             'ghu_old'\nexpires_at = '{expires_at}'\nrefresh_token = \
             'ghr_old'\nrefresh_token_expires_at = '{refresh_expires_at}'\n"
        ),
    );
    fs::set_permissions(&tokens, fs::Permissions::from_mode(0o600))
        .expect("cannot set the permissions of the tokens");
}

/// Run `rt credential get` for a github.com repository against the fake
/// server.
fn credential_get(env: &Env, server: &FakeServer) -> assert_cmd::Command {
    let mut cmd = env.rt();
    cmd.env("RT_OAUTH_URL", &server.url)
        .args(["credential", "get"])
        .write_stdin(
            "protocol=https\nhost=github.com\npath=owner/repo.git\n\n",
        );
    cmd
}

#[test]
fn valid_token_is_used_as_it_is() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    store_token(&env, "2100-01-01T00:00:00Z", "2100-01-01T00:00:00Z");
    let server = FakeServer::start(&[]);

    let assert = credential_get(&env, &server).assert().success();

    assert_eq!(
        stdout(&assert),
        "username=x-access-token\npassword=ghu_old\n"
    );
}

#[test]
fn expired_token_is_renewed_when_used() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    store_token(&env, "2026-01-01T00:00:00Z", "2100-01-01T00:00:00Z");
    let server = FakeServer::start(&[TOKEN]);

    let assert = credential_get(&env, &server).assert().success();

    assert_eq!(
        stdout(&assert),
        "username=x-access-token\npassword=ghu_access\n"
    );
    assert_eq!(
        server.requests(),
        ["/login/oauth/access_token \
          client_id=app&grant_type=refresh_token&refresh_token=ghr_old"]
    );
    let content =
        fs::read_to_string(env.tokens_file()).expect("cannot read tokens");
    assert!(content.contains("ghr_refresh"), "{content}");
    assert!(!content.contains("ghr_old"), "{content}");
}

#[test]
fn gh_gets_the_renewed_token() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    env.fake_bin("gh", "printf 'GH_TOKEN=%s\\n' \"$GH_TOKEN\"");
    store_token(&env, "2026-01-01T00:00:00Z", "2100-01-01T00:00:00Z");
    let server = FakeServer::start(&[TOKEN]);

    let assert = env
        .rt()
        .env("RT_OAUTH_URL", &server.url)
        .args(["gh", "api", "user"])
        .assert()
        .success();

    assert_eq!(stdout(&assert), "GH_TOKEN=ghu_access\n");
}

#[test]
fn expired_refresh_token_asks_to_log_in_again() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    store_token(&env, "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z");
    let server = FakeServer::start(&[]);

    let assert = credential_get(&env, &server).assert().code(1);

    assert!(
        stderr(&assert).contains(
            "The token expired and cannot be renewed: log in again with `rt \
             identity login login`"
        ),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn revoked_refresh_token_asks_to_log_in_again() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    store_token(&env, "2026-01-01T00:00:00Z", "2100-01-01T00:00:00Z");
    let server = FakeServer::start(&[r#"{"error": "bad_refresh_token"}"#]);

    let assert = credential_get(&env, &server).assert().code(1);

    assert!(
        stderr(&assert).contains("log in again with `rt identity login login`"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn rejected_login_token_asks_to_log_in_again() {
    let env = Env::new();
    env.write_config(IDENTITIES);
    store_token(&env, "2100-01-01T00:00:00Z", "2100-01-01T00:00:00Z");

    let assert = env
        .rt()
        .args(["credential", "erase"])
        .write_stdin(
            "protocol=https\nhost=github.com\npath=org/repo.git\nusername=x\\
             npassword=ghu_old\n\n",
        )
        .assert()
        .success();

    let err = stderr(&assert);
    assert!(
        err.contains(
            "github.com rejected the token \"login\". Log in again with `rt \
             identity login login`"
        ),
        "{err}"
    );
    assert!(
        err.contains(
            "https://github.com/settings/connections/applications/app"
        ),
        "{err}"
    );
}

#[test]
fn github_apps_get_their_own_permissions() {
    let env = Env::new();
    env.write_raw_config(&format!(
        "root = '{}'\n\n[host.'github.com']\nname = 'github'\nforge = \
         'GitHub'\noauth_client_id = 'Iv23liApp'\n{}",
        env.root.display(),
        IDENTITIES.replace("'login'", "'app'")
    ));
    let server = FakeServer::start(&[DEVICE_CODE, TOKEN]);

    login(&env, &server, &["app"]).assert().success();

    assert_eq!(
        server.requests()[0],
        "/login/device/code client_id=Iv23liApp&scope=offline_access"
    );

    let assert = env
        .rt()
        .args(["credential", "erase"])
        .write_stdin("protocol=https\nhost=github.com\npath=org/repo.git\n\n")
        .assert()
        .success();
    let err = stderr(&assert);
    assert!(
        err.contains(
            "The GitHub App must be installed on the organization or the \
             repository first"
        ),
        "{err}"
    );
}
