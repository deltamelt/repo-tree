//! The shell utils of rt (`rcd`, `gtr`, `repo-clone`...), run in each
//! shell rt generates them for.
mod common;

use common::Env;
use common::stderr;
use common::stdout;

/// Environment with the repositories `owner/rocket` and `owner/pocket`.
fn env() -> Env {
    let env = Env::new();
    for name in ["owner/rocket", "owner/pocket"] {
        env.git_repo(&env.dev_workspace(name), Some(&Env::remote_url(name)));
    }
    env
}

/// Run `script` in bash after loading the utils, and get its output.
fn bash(env: &Env, script: &str) -> String {
    let assert = env
        .shell("bash", &format!("source <(COMPLETE=bash rt)\n{script}"))
        .assert();
    let output = assert.get_output();
    assert!(output.status.success(), "{}", stderr(&assert));
    stdout(&assert)
}

#[test]
fn bash_utils_are_valid() {
    let env = Env::new();

    env.shell(
        "bash",
        "COMPLETE=bash rt > utils.bash && bash -n utils.bash",
    )
    .assert()
    .success();
}

#[test]
fn bash_rcd_goes_to_the_repository() {
    let env = env();

    assert_eq!(
        bash(&env, "rcd rocket && pwd"),
        format!("{}\n", env.dev_workspace("owner/rocket").display())
    );
}

#[test]
fn bash_rcd_fails_on_unknown_repository() {
    let env = env();

    env.shell("bash", "source <(COMPLETE=bash rt)\nrcd unknown")
        .assert()
        .failure();
}

#[test]
fn bash_rcd_goes_back_to_the_previous_repository() {
    let env = env();

    // The prompt runs `_update_repo_root`.
    let out = bash(
        &env,
        "rcd rocket && _update_repo_root && rcd pocket && _update_repo_root \
         && rcd - && pwd",
    );

    assert_eq!(
        out,
        format!("{}\n", env.dev_workspace("owner/rocket").display())
    );
}

#[test]
fn bash_prompt_command_is_kept() {
    let env = Env::new();

    let out = bash(
        &env,
        "echo \"${PROMPT_COMMAND}\"\nsource <(COMPLETE=bash rt)\necho \
         \"${PROMPT_COMMAND}\"",
    );

    // Loaded twice, the update is still added once.
    assert_eq!(out, "_update_repo_root\n_update_repo_root\n");
    let out = env
        .shell(
            "bash",
            "PROMPT_COMMAND='history -a'\nsource <(COMPLETE=bash rt)\necho \
             \"${PROMPT_COMMAND}\"",
        )
        .assert()
        .success();
    assert_eq!(stdout(&out), "_update_repo_root;history -a\n");
}

#[test]
fn bash_gtr_goes_to_the_root() {
    let env = env();
    let root = env.dev_workspace("owner/rocket");
    std::fs::create_dir_all(root.join("sub/dir")).expect("cannot create dirs");

    assert_eq!(
        bash(
            &env,
            &format!("cd '{}/sub/dir' && gtr && pwd", root.display())
        ),
        format!("{}\n", root.display())
    );
}

#[test]
fn bash_rcd_completes_the_repositories() {
    let env = env();

    let out = bash(
        &env,
        "COMP_WORDS=(rcd rock)\nCOMP_CWORD=1\n_rt_complete_rcd rcd rock \
         rcd\nprintf '%s\\n' \"${COMPREPLY[@]}\"",
    );

    assert!(out.lines().any(|line| line.starts_with("rocket")), "{out}");
    assert!(!out.lines().any(|line| line.starts_with("pocket")), "{out}");
}

#[test]
fn bash_repo_clone_goes_to_the_clone() {
    let env = Env::new();
    let url = env.bare_remote("owner/repo");

    let assert = env
        .shell(
            "bash",
            &format!(
                "source <(COMPLETE=bash rt)\nrepo-clone --vcs git '{url}' && \
                 pwd"
            ),
        )
        .assert()
        .success();

    assert!(
        stdout(&assert).ends_with(&format!(
            "{}\n",
            env.dev_workspace("owner/repo").display()
        )),
        "{}\n{}",
        stdout(&assert),
        stderr(&assert)
    );
}

/// Run `script` in fish after loading the utils, and get its output.
fn fish(env: &Env, script: &str) -> String {
    let assert = env
        .shell("fish", &format!("COMPLETE=fish rt | source\n{script}"))
        .assert();
    let output = assert.get_output();
    assert!(output.status.success(), "{}", stderr(&assert));
    stdout(&assert)
}

#[test]
fn fish_utils_are_valid() {
    let env = Env::new();

    env.shell(
        "fish",
        "COMPLETE=fish rt > utils.fish && fish --no-execute utils.fish",
    )
    .assert()
    .success();
}

#[test]
fn completing_does_not_print_the_utils() {
    let env = env();

    // As the completion of fish runs rt, without `_CLAP_COMPLETE_INDEX`.
    let assert = env
        .rt()
        .env("COMPLETE", "fish")
        .args(["--", "rt", "resolve", "rock"])
        .assert()
        .success();

    let out = stdout(&assert);
    // fish filters the candidates itself.
    assert!(out.lines().any(|line| line.starts_with("rocket")), "{out}");
    assert!(!out.contains("function"), "{out}");
}

#[test]
fn fish_rcd_goes_to_the_repository() {
    let env = env();

    assert_eq!(
        fish(&env, "rcd rocket && pwd"),
        format!("{}\n", env.dev_workspace("owner/rocket").display())
    );
}

#[test]
fn fish_rcd_fails_on_unknown_repository() {
    let env = env();

    env.shell("fish", "COMPLETE=fish rt | source\nrcd unknown")
        .assert()
        .failure();
}

#[test]
fn fish_rcd_goes_back_to_the_previous_repository() {
    let env = env();

    // The prompt runs `_update_repo_root`.
    let out = fish(
        &env,
        "rcd rocket && _update_repo_root && rcd pocket && _update_repo_root \
         && rcd - && pwd",
    );

    assert_eq!(
        out,
        format!("{}\n", env.dev_workspace("owner/rocket").display())
    );
}

#[test]
fn fish_gtr_goes_to_the_root() {
    let env = env();
    let root = env.dev_workspace("owner/rocket");
    std::fs::create_dir_all(root.join("sub/dir")).expect("cannot create dirs");

    assert_eq!(
        fish(
            &env,
            &format!("cd '{}/sub/dir' && gtr && pwd", root.display())
        ),
        format!("{}\n", root.display())
    );
}

#[test]
fn fish_rcd_completes_the_repositories() {
    let env = env();

    let out = fish(&env, "complete --do-complete 'rcd rock'");

    assert!(out.lines().any(|line| line.starts_with("rocket")), "{out}");
    assert!(!out.lines().any(|line| line.starts_with("pocket")), "{out}");
}

#[test]
fn fish_repo_clone_goes_to_the_clone() {
    let env = Env::new();
    let url = env.bare_remote("owner/repo");

    assert!(
        fish(&env, &format!("repo-clone --vcs git '{url}' && pwd")).ends_with(
            &format!("{}\n", env.dev_workspace("owner/repo").display())
        )
    );
}

/// Run `script` in zsh after loading the utils, which need the completion
/// system.
fn zsh(env: &Env, script: &str) -> assert_cmd::assert::Assert {
    env.shell(
        "zsh",
        &format!(
            "autoload -Uz compinit && compinit -u\nsource <(COMPLETE=zsh \
             rt)\n{script}"
        ),
    )
    .assert()
}

#[test]
fn zsh_repo_clone_goes_to_the_clone() {
    let env = Env::new();
    let url = env.bare_remote("owner/repo");

    let assert = zsh(&env, &format!("repo-clone --vcs git '{url}' && pwd"));

    assert!(
        stdout(&assert).ends_with(&format!(
            "{}\n",
            env.dev_workspace("owner/repo").display()
        )),
        "{}\n{}",
        stdout(&assert),
        stderr(&assert)
    );
}

#[test]
fn zsh_repo_clone_fails_when_the_clone_fails() {
    let env = Env::new();

    // In a terminal, for `tee /dev/tty` to succeed. Nothing to clone at
    // this URL.
    let tty = env.shell_tty(
        "zsh",
        &format!(
            "autoload -Uz compinit && compinit -u\nsource <(COMPLETE=zsh \
             rt)\nrepo-clone --vcs git '{}'\necho \"status=$?\"\necho \
             \"pwd=$PWD\"",
            Env::remote_url("owner/missing")
        ),
    );
    let (_, screen) = tty.wait();

    assert!(screen.contains("status=1"), "{screen}");
    assert!(
        screen.contains(&format!("pwd={}", env.root.display())),
        "{screen}"
    );
}
