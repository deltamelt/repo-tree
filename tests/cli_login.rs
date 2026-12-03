//! `rt identity login`: obtain a token with the OAuth device flow.
mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use common::Env;
use common::OAuthServer;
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
fn login(
    env: &Env,
    server: &OAuthServer,
    args: &[&str],
) -> assert_cmd::Command {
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
    let server = OAuthServer::start(&[DEVICE_CODE, PENDING, TOKEN]);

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
    let server = OAuthServer::start(&[DEVICE_CODE, TOKEN]);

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
    let server = OAuthServer::start(&[DEVICE_CODE, TOKEN]);

    login(&env, &server, &["enterprise", "--host", "example.test"])
        .assert()
        .success();

    assert!(
        server.requests()[0].contains("client_id=enterprise-app&"),
        "the configured app is used"
    );
}

#[test]
fn login_refuses_hosts_which_are_not_github() {
    let env = Env::new();
    let server = OAuthServer::start(&[]);

    let assert = login(&env, &server, &["lab", "--host", "gitlab.com"])
        .assert()
        .code(1);

    assert!(
        stderr(&assert).contains("gitlab.com is not a GitHub host"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn login_refuses_the_names_of_the_secrets_file() {
    let env = Env::new();
    let secrets = env.config_home.join("repo-tree/secrets.toml");
    common::write(&secrets, "[taken]\ntoken = 'token'\n");
    fs::set_permissions(&secrets, fs::Permissions::from_mode(0o600))
        .expect("cannot set the permissions of the secrets");
    let server = OAuthServer::start(&[]);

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
    let server = OAuthServer::start(&[r#"{"error": "device_flow_disabled"}"#]);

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
