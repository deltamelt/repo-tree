//! `rt pr create`: pull requests and stacks of the bookmarks of a repository.
mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use common::Env;
use common::stderr;
use common::write;

/// A fake `gh`, keeping its state in `$HOME/gh`:
///
/// - `log`: the commands changing something, with their input.
/// - `auth`: the authentication variables of the last command.
/// - `prs/<branch>`: output of `gh pr list` for the branch.
/// - `stacks/<number>`: answer of the API for the stacks of a pull request.
/// - `unstack`: answer of the API when dissolving a stack.
const FAKE_GH: &str = r#"
state="$HOME/gh"
printf '%s %s %s\n' "$GH_HOST" "$GH_TOKEN" "$GH_ENTERPRISE_TOKEN" \
    > "$state/auth"
case "$1 $2" in
"auth status")
    [ ! -e "$state/logged-out" ] || { echo "not logged in" >&2; exit 1; }
    ;;
"pr list")
    cat "$state/prs/$6" 2> /dev/null || echo "[]"
    ;;
"pr create")
    echo "$*" >> "$state/log"
    mkdir -p "$(dirname "$state/prs/$6")"
    printf '[{"number": 9, "baseRefName": "%s", "isCrossRepository": false}]' \
        "$8" > "$state/prs/$6"
    ;;
"pr ready")
    echo "$*" >> "$state/log"
    ;;
"api --method")
    if [ "$3" = GET ]
    then
        cat "$state/stacks/${4##*=}" 2> /dev/null || echo "[]"
        exit 0
    fi
    input=""
    [ "$5" != --input ] || input=" $(cat)"
    echo "$3 $4$input" >> "$state/log"
    case "$4" in
    */unstack) cat "$state/unstack" 2> /dev/null || true ;;
    *) echo "{}" ;;
    esac
    ;;
*)
    echo "unexpected: $*" >&2
    exit 1
    ;;
esac
"#;

/// A Jujutsu repository, with a fake `gh`.
struct Setup {
    /// Environment of the test.
    env: Env,
    /// Path of the repository.
    repo: PathBuf,
}

impl Setup {
    /// Clone a repository with `bookmarks` stacked on `main`, all pushed.
    fn new(bookmarks: &[&str]) -> Self {
        let env = Env::new();
        env.fake_bin("gh", FAKE_GH);
        for dir in ["prs", "stacks"] {
            fs::create_dir_all(env.home.join("gh").join(dir))
                .expect("cannot create the state of gh");
        }
        let repo = env.clone("owner/repo", "jujutsu-git");
        let ret = Self { env, repo };
        for bookmark in bookmarks {
            ret.commit(bookmark);
            ret.jj(&["git", "push", "--bookmark", bookmark]);
        }
        ret
    }

    /// Run `jj` in the repository.
    fn jj(&self, args: &[&str]) {
        self.env.jj(&self.repo, args);
    }

    /// Commit on top of the working copy, with a bookmark.
    fn commit(&self, bookmark: &str) {
        self.env
            .jj_commit(&self.repo, &bookmark.replace('/', "-"), "");
        self.jj(&["bookmark", "create", bookmark, "-r", "@-"]);
    }

    /// Set the open pull request `number` of `branch`, based on `base`.
    fn pull_request(&self, branch: &str, number: u64, base: &str) {
        write(
            &self.env.home.join("gh/prs").join(branch),
            &format!(
                r#"[{{"number": {number}, "baseRefName": "{base}",
                    "isCrossRepository": false}}]"#
            ),
        );
    }

    /// Set the stack number 5, of the `(number, branch)` pull requests.
    fn stack(&self, prs: &[(u64, &str)]) {
        let answer = prs
            .iter()
            .map(|(_, branch)| {
                format!(r#"{{"state": "open", "head": {{"ref": "{branch}"}}}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        for (number, _) in prs {
            write(
                &self.env.home.join(format!("gh/stacks/{number}")),
                &format!(r#"[{{"number": 5, "pull_requests": [{answer}]}}]"#),
            );
        }
    }

    /// Command running `rt pr create` with `args` in the repository.
    fn create(&self, args: &[&str]) -> assert_cmd::Command {
        let mut command = self.env.rt();
        command
            .current_dir(&self.repo)
            .args(["pr", "create"])
            .args(args);
        command
    }

    /// Commands changing something `gh` received.
    fn log(&self) -> Vec<String> {
        fs::read_to_string(self.env.home.join("gh/log"))
            .unwrap_or_default()
            .lines()
            .map(ToString::to_string)
            .collect()
    }

    /// Host, token and enterprise token of the last `gh` command.
    fn auth(&self) -> String {
        fs::read_to_string(self.env.home.join("gh/auth"))
            .expect("gh was not run")
    }
}

/// Expected `gh pr create` command.
fn created(head: &str, base: &str) -> String {
    format!("pr create --repo owner/repo --head {head} --base {base}")
}

#[test]
fn single_pull_request() {
    let setup = Setup::new(&["feat/a"]);
    // Only the remote bookmark is left on trunk().
    setup.jj(&["bookmark", "forget", "main"]);
    setup.jj(&["git", "fetch"]);

    setup
        .create(&["--title", "Some title", "--draft", "--", "--other"])
        .assert()
        .success();

    assert_eq!(
        setup.log(),
        [format!(
            "{} --title Some title --draft --other",
            created("feat/a", "main")
        )]
    );
    assert_eq!(setup.auth(), "example.test  \n");
}

#[test]
fn bookmark_name_needing_quotes() {
    let setup = Setup::new(&[]);
    setup.commit("\"fix#1\"");

    // The command to push it is meant to be pasted in a shell.
    let assert = setup.create(&[]).assert().code(1);
    let stderr = stderr(&assert);
    let push = stderr.lines().last().expect("a command").trim();
    assert_eq!(push, r#"jj git push --remote origin --bookmark '"fix#1"'"#);
    setup
        .env
        .sh(push)
        .current_dir(&setup.repo)
        .assert()
        .success();

    setup.create(&["--base", "dev"]).assert().success();

    assert_eq!(setup.log(), [created("fix#1", "dev")]);
}

#[test]
fn second_pull_request_creates_the_stack() {
    let setup = Setup::new(&["a", "b"]);
    setup.pull_request("a", 1, "main");

    setup.create(&["--open"]).assert().success();

    assert_eq!(
        setup.log(),
        [
            created("b", "a"),
            r#"POST repos/owner/repo/stacks {"pull_requests":[1,9]}"#
                .to_string(),
            "pr ready 1 --repo owner/repo".to_string(),
            "pr ready 9 --repo owner/repo".to_string(),
        ]
    );
}

#[test]
fn pull_request_on_top_is_added_to_the_stack() {
    let setup = Setup::new(&["a", "b", "c"]);
    setup.pull_request("a", 1, "main");
    setup.pull_request("b", 2, "a");
    setup.stack(&[(1, "a"), (2, "b")]);

    setup.create(&[]).assert().success();

    assert_eq!(
        setup.log(),
        [
            created("c", "b"),
            r#"POST repos/owner/repo/stacks/5/add {"pull_requests":[9]}"#
                .to_string(),
        ]
    );
}

/// Set up a stack of `a` and `c`, `b` being inserted between them.
fn inserted() -> Setup {
    let setup = Setup::new(&["a", "b", "c"]);
    setup.pull_request("a", 1, "main");
    setup.pull_request("b", 2, "a");
    setup.pull_request("c", 3, "a");
    setup.stack(&[(1, "a"), (3, "c")]);
    setup
}

#[test]
fn inserted_pull_request_rewrites_the_stack() {
    let setup = inserted();

    let assert = setup.create(&[]).write_stdin("n\n").assert().code(1);
    assert!(
        stderr(&assert).contains("it will be dissolved"),
        "{}",
        stderr(&assert)
    );
    assert_eq!(setup.log(), [""; 0]);

    setup.create(&["--yes"]).assert().success();
    assert_eq!(
        setup.log(),
        [
            "POST repos/owner/repo/stacks/5/unstack",
            r#"PATCH repos/owner/repo/pulls/3 {"base":"b"}"#,
            r#"POST repos/owner/repo/stacks {"pull_requests":[1,2,3]}"#,
        ]
    );
}

#[test]
fn partially_dissolved_stack_is_an_error() {
    let setup = inserted();
    write(&setup.env.home.join("gh/unstack"), r#"{"number": 5}"#);

    let assert = setup.create(&["--yes"]).assert().code(1);

    assert!(
        stderr(&assert).contains("is not fully dissolved"),
        "{}",
        stderr(&assert)
    );
    assert_eq!(setup.log(), ["POST repos/owner/repo/stacks/5/unstack"]);
}

#[test]
fn missing_lower_pull_request_is_an_error() {
    let setup = Setup::new(&["a", "b"]);

    let assert = setup.create(&[]).assert().code(1);

    assert!(
        stderr(&assert).contains("have no open pull request: a."),
        "{}",
        stderr(&assert)
    );
    assert_eq!(setup.log(), [""; 0]);
}

#[test]
fn pull_request_of_a_fork_is_not_the_one_of_the_branch() {
    let setup = Setup::new(&["a"]);
    write(
        &setup.env.home.join("gh/prs/a"),
        r#"[{"number": 1, "baseRefName": "main", "isCrossRepository": true}]"#,
    );
    setup.stack(&[(1, "a")]);

    setup.create(&[]).assert().success();

    assert_eq!(setup.log(), [created("a", "main")]);
}

#[test]
fn unpushed_bookmarks_are_an_error() {
    let setup = Setup::new(&["a"]);
    setup.jj(&["describe", "a", "-m", "Changed"]);
    setup.commit("b");

    let assert = setup.create(&[]).assert().code(1);

    let stderr = stderr(&assert);
    assert!(stderr.contains("not on the remote: b"), "{stderr}");
    assert!(stderr.contains("different from the remote: a"), "{stderr}");
    assert!(
        stderr
            .contains("jj git push --remote origin --bookmark b --bookmark a"),
        "{stderr}"
    );
    assert_eq!(setup.log(), [""; 0]);
}

#[test]
fn dry_run_changes_nothing() {
    let setup = Setup::new(&["a", "b"]);
    setup.pull_request("a", 1, "dev");

    let assert = setup.create(&["--dry-run"]).assert().success();

    let stderr = stderr(&assert);
    for expected in [
        "gh pr create --repo owner/repo --head b --base a (dry-run)",
        r#"repos/owner/repo/pulls/1 --input - <<< {"base":"main"} (dry-run)"#,
        "would be stacked: a -> b",
    ] {
        assert!(stderr.contains(expected), "{expected}: {stderr}");
    }
    assert_eq!(setup.log(), [""; 0]);
}

#[test]
fn token_of_the_identity_is_used() {
    let setup = Setup::new(&["a"]);
    write(&setup.env.home.join("gh/logged-out"), "");
    setup.env.write_config(
        "[identities.default]\nname = 'Test'\nemail = \
         'test@example.test'\ntokens.'github.com' = { api = 'personal' \
         }\ntokens.'example.test' = { api = 'enterprise' }\n",
    );
    let secrets = setup.env.config_home.join("repo-tree/secrets.toml");
    write(
        &secrets,
        "[personal]\ntoken = 'personal-token'\n[enterprise]\ntoken = \
         'enterprise-token'\n",
    );
    fs::set_permissions(&secrets, fs::Permissions::from_mode(0o600))
        .expect("cannot set the permissions of the secrets");

    setup.create(&[]).assert().success();
    assert_eq!(setup.auth(), "example.test  enterprise-token\n");

    setup
        .create(&["--repo", "github.com/other/name"])
        .assert()
        .success();
    assert_eq!(setup.auth(), "github.com personal-token \n");
    assert!(
        setup.log()[1].starts_with("pr create --repo other/name "),
        "{:?}",
        setup.log()
    );
}

#[test]
fn without_identity_gh_must_be_logged_in() {
    let setup = Setup::new(&["a"]);
    write(&setup.env.home.join("gh/logged-out"), "");

    let assert = setup.create(&[]).assert().code(1);

    assert!(
        stderr(&assert).contains("gh auth login"),
        "{}",
        stderr(&assert)
    );
}

#[test]
fn git_repository_is_refused() {
    let setup = Setup::new(&[]);
    let repo = setup.env.dev_workspace("git");
    setup.env.git_repo(&repo, Some(&Env::remote_url("git")));

    let assert = setup.create(&[]).current_dir(&repo).assert().code(1);

    assert!(
        stderr(&assert).contains("rt gh pr create"),
        "{}",
        stderr(&assert)
    );
}
