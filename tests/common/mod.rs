//! Shared harness for the integration tests.
//!
//! Every test runs `rt` in an isolated environment: a temporary `HOME`,
//! configuration directory, repo-tree root, Git and Jujutsu configuration.
//! Remotes are local bare repositories reachable through
//! `ssh://example.test/<name>.git`: `GIT_SSH_COMMAND` is a fake ssh running
//! the git command locally on the bare repository, so nothing touches the
//! network while git and jj keep the remote URL as is.
#![expect(dead_code)]

use std::ffi::OsString;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::net::TcpListener;
use std::num::NonZeroU16;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Duration;

use tempfile::TempDir;

/// Host of the test remotes, configured as host `example` in the rt
/// configuration.
pub const HOST: &str = "example.test";

/// Maximum duration of an `rt` invocation, so that a regression into an
/// infinite loop fails the test instead of hanging.
const TIMEOUT: Duration = Duration::from_secs(20);

/// URL of the forge APIs when a test gives none: nothing listens there.
const UNREACHABLE_API: &str = "http://127.0.0.1:9";

/// Isolated environment in which `rt`, `git` and `jj` are run.
pub struct Env {
    /// Owner of every file of the environment, removed on drop.
    _tmp: TempDir,
    /// Value of `HOME`.
    pub home: PathBuf,
    /// Value of `XDG_CONFIG_HOME`.
    pub config_home: PathBuf,
    /// Value of `XDG_CACHE_HOME`.
    pub cache_home: PathBuf,
    /// Value of `XDG_STATE_HOME`.
    pub state_home: PathBuf,
    /// Root of the repo-tree.
    pub root: PathBuf,
    /// Directory containing the bare remote repositories.
    pub remotes: PathBuf,
    /// Directory prepended to `PATH`, holding fake executables.
    pub bin: PathBuf,
    /// Directory for repositories created outside of the repo-tree.
    pub outside: PathBuf,
    /// Global Git configuration file.
    git_config: PathBuf,
    /// Jujutsu configuration file.
    jj_config: PathBuf,
}

impl Env {
    /// Create a new environment with the default rt configuration (see
    /// [`Env::write_config`]).
    pub fn new() -> Self {
        // A prefix not starting with a dot, so that the default ignore
        // globs (`**/.*/**`) do not apply to the environment.
        let tmp = tempfile::Builder::new()
            .prefix("rt-test-")
            .tempdir()
            .expect("cannot create the temporary directory of the test");
        let base = tmp
            .path()
            .canonicalize()
            .expect("cannot canonicalize the temporary directory");

        let env = Self {
            home: base.join("home"),
            config_home: base.join("config"),
            cache_home: base.join("cache"),
            state_home: base.join("state"),
            root: base.join("tree"),
            remotes: base.join("remotes"),
            bin: base.join("bin"),
            outside: base.join("outside"),
            git_config: base.join("gitconfig"),
            jj_config: base.join("jjconfig.toml"),
            _tmp: tmp,
        };

        for dir in [
            &env.home,
            &env.config_home,
            &env.root,
            &env.remotes,
            &env.bin,
            &env.outside,
        ] {
            fs::create_dir_all(dir).expect("cannot create test directory");
        }

        write(
            &env.git_config,
            "[user]\n\tname = Test\n\temail = \
             test@example.test\n[init]\n\tdefaultBranch = main\n[protocol \
             \"file\"]\n\tallow = always\n",
        );
        write(
            &env.jj_config,
            "[user]\nname = 'Test'\nemail = \
             'test@example.test'\n[ui]\npaginate = 'never'\ncolor = \
             'never'\n[snapshot]\nauto-track = 'all()'\n",
        );
        // The last argument of ssh is the command to run on the host, on
        // the repository path given relative to the root of the remotes.
        env.fake_bin(
            "fake-ssh",
            &format!(
                "for last; do :; done\nexec sh -c \"$(printf '%s' \"$last\" | \
                 sed \"s|'/|'{}/|\")\"",
                env.remotes.display()
            ),
        );
        env.write_config("");
        env
    }

    /// Write the rt configuration: the root of the tree, the `example.test`
    /// host, no ignored location, followed by `extra`.
    pub fn write_config(&self, extra: &str) {
        self.write_raw_config(&format!(
            "root = '{}'\n\n[host.'{HOST}']\nname = \
             'example'\n\n[repository]\nignore = []\nextend_ignore = \
             []\n\n{extra}",
            self.root.display()
        ));
    }

    /// Write `content` as the rt configuration file.
    pub fn write_raw_config(&self, content: &str) {
        write(&self.config_file(), content);
    }

    /// Path of the rt configuration file.
    pub fn config_file(&self) -> PathBuf {
        self.config_home.join("repo-tree/config.toml")
    }

    /// Path of the file of the tokens obtained by `rt identity login`.
    pub fn tokens_file(&self) -> PathBuf {
        self.state_home.join("repo-tree/tokens.toml")
    }

    /// Path of the rt cache file.
    pub fn cache_file(&self) -> PathBuf {
        self.cache_home.join("repo-tree/repo-tree.toml")
    }

    /// Isolated environment variables, the only ones `rt`, `git` and `jj`
    /// see.
    fn env_vars(&self) -> Vec<(&'static str, OsString)> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![self.bin.clone()];
        paths.extend(std::env::split_paths(&path));

        vec![
            (
                "PATH",
                std::env::join_paths(paths).expect("invalid PATH entry"),
            ),
            ("HOME", self.home.clone().into()),
            ("XDG_CONFIG_HOME", self.config_home.clone().into()),
            ("XDG_CACHE_HOME", self.cache_home.clone().into()),
            ("XDG_STATE_HOME", self.state_home.clone().into()),
            ("GIT_CONFIG_GLOBAL", self.git_config.clone().into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_SSH_COMMAND", self.bin.join("fake-ssh").into()),
            ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z".into()),
            ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z".into()),
            ("JJ_CONFIG", self.jj_config.clone().into()),
            ("JJ_TIMESTAMP", "2026-01-01T00:00:00Z".into()),
            ("LANG", "C".into()),
            ("TERM", "dumb".into()),
            // No test reaches a real forge: the ones asking a forge give
            // the URL of their fake server.
            ("RT_GITHUB_API_URL", UNREACHABLE_API.into()),
            ("RT_GITLAB_API_URL", UNREACHABLE_API.into()),
            ("RT_FORGEJO_API_URL", UNREACHABLE_API.into()),
        ]
    }

    /// Apply the isolated environment variables to `cmd`.
    fn apply_env(&self, cmd: &mut Command) {
        cmd.env_clear().envs(self.env_vars());
    }

    /// Run `rt` with `args` in the environment, from the root of the tree,
    /// without colors, in a terminal driven by the test. `env` adds
    /// variables to the environment.
    pub fn rt_tty(&self, args: &[&str], env: &[(&str, &str)]) -> Tty {
        let mut cmd = portable_pty::CommandBuilder::new(
            assert_cmd::cargo::cargo_bin!("rt"),
        );
        cmd.env_clear();
        for (name, value) in self.env_vars() {
            cmd.env(name, value);
        }
        for (name, value) in env {
            cmd.env(name, value);
        }
        cmd.cwd(&self.root);
        cmd.args(["--color", "never"]);
        cmd.args(args);

        Tty::spawn(cmd)
    }

    /// Command running `rt` in the environment, from the root of the tree,
    /// without colors.
    pub fn rt(&self) -> assert_cmd::Command {
        let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("rt"));
        self.apply_env(&mut cmd);
        cmd.current_dir(&self.root);
        let mut cmd = assert_cmd::Command::from_std(cmd);
        cmd.timeout(TIMEOUT).arg("--color").arg("never");
        cmd
    }

    /// Command running the shell `script` in the environment, from the root
    /// of the tree. The path to `rt` is available in `${RT}`.
    pub fn sh(&self, script: &str) -> assert_cmd::Command {
        let mut cmd = Command::new("/bin/sh");
        self.apply_env(&mut cmd);
        cmd.current_dir(&self.root)
            .env("RT", assert_cmd::cargo::cargo_bin!("rt"))
            .arg("-c")
            .arg(script);
        let mut cmd = assert_cmd::Command::from_std(cmd);
        cmd.timeout(TIMEOUT);
        cmd
    }

    /// `PATH` of the shells, with `rt` first as the utils of the shells
    /// expect it.
    fn shell_path(&self) -> OsString {
        let rt = assert_cmd::cargo::cargo_bin!("rt");
        let mut paths =
            vec![rt.parent().expect("rt is in a directory").to_path_buf()];
        paths.extend(std::env::split_paths(
            &self
                .env_vars()
                .into_iter()
                .find(|(name, _)| *name == "PATH")
                .expect("the environment has a PATH")
                .1,
        ));

        std::env::join_paths(paths).expect("valid PATH")
    }

    /// Command running `script` with the shell `shell` (`bash`, `fish`) in
    /// the environment, from the root of the tree, with `rt` in the `PATH`.
    pub fn shell(&self, shell: &str, script: &str) -> assert_cmd::Command {
        let mut cmd = Command::new(shell);
        self.apply_env(&mut cmd);
        cmd.current_dir(&self.root)
            .env("PATH", self.shell_path())
            .arg("-c")
            .arg(script);
        let mut cmd = assert_cmd::Command::from_std(cmd);
        cmd.timeout(TIMEOUT);
        cmd
    }

    /// Run `script` with the shell `shell` as [`Env::shell`], in a terminal
    /// driven by the test.
    pub fn shell_tty(&self, shell: &str, script: &str) -> Tty {
        let mut cmd = portable_pty::CommandBuilder::new(shell);
        cmd.env_clear();
        for (name, value) in self.env_vars() {
            cmd.env(name, value);
        }
        cmd.env("PATH", self.shell_path());
        cmd.cwd(&self.root);
        cmd.args(["-c", script]);

        Tty::spawn(cmd)
    }

    /// Run `program` with `args` in `dir`, panicking with its output if it
    /// fails. Returns its standard output.
    fn run(&self, program: &str, dir: &Path, args: &[&str]) -> String {
        let mut cmd = Command::new(program);
        self.apply_env(&mut cmd);
        let output = cmd
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap_or_else(|e| panic!("cannot run {program}: {e}"));
        assert!(
            output.status.success(),
            "{program} {args:?} in {} failed:\n{}{}",
            dir.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        String::from_utf8(output.stdout).expect("non UTF-8 output")
    }

    /// Run `git` with `args` in `dir`.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        self.run("git", dir, args)
    }

    /// Run `jj` with `args` in `dir`.
    pub fn jj(&self, dir: &Path, args: &[&str]) -> String {
        self.run("jj", dir, args)
    }

    /// URL of the remote `name`, as seen by rt.
    pub fn remote_url(name: &str) -> String {
        format!("ssh://{HOST}/{name}.git")
    }

    /// Path in the tree of the directory of a repository of the `dev`
    /// tree-space cloned from the remote `name`, which holds its workspaces.
    pub fn dev_path(&self, name: &str) -> PathBuf {
        self.root.join("dev/example").join(name)
    }

    /// Path in the tree of the main workspace of a repository of the `dev`
    /// tree-space cloned from the remote `name`.
    pub fn dev_workspace(&self, name: &str) -> PathBuf {
        self.dev_path(name).join("default")
    }

    /// Create the bare remote `name` (e.g. `owner/repo`) with one commit on
    /// `main`. Returns its URL as seen by rt.
    pub fn bare_remote(&self, name: &str) -> String {
        let bare = self.remotes.join(format!("{name}.git"));
        fs::create_dir_all(&bare).expect("cannot create the remote");
        self.git(&bare, &["init", "--bare", "--quiet"]);

        let work = self
            .outside
            .join(format!("seed-{}", name.replace('/', "-")));
        fs::create_dir_all(&work).expect("cannot create the seed directory");
        self.git(&work, &["init", "--quiet"]);
        write(&work.join("README"), &format!("{name}\n"));
        self.git(&work, &["add", "README"]);
        self.git(&work, &["commit", "--quiet", "-m", "Initial commit"]);
        self.git(
            &work,
            &[
                "push",
                "--quiet",
                bare.to_str().expect("non UTF-8 test path"),
                "main",
            ],
        );
        fs::remove_dir_all(&work).expect("cannot remove the seed directory");
        Self::remote_url(name)
    }

    /// Initialize a Git repository at `path` with one commit and, if given,
    /// an `origin` remote with `url`.
    pub fn git_repo(&self, path: &Path, url: Option<&str>) {
        fs::create_dir_all(path).expect("cannot create the repository");
        self.git(path, &["init", "--quiet"]);
        write(&path.join("file"), "content\n");
        self.git(path, &["add", "file"]);
        self.git(path, &["commit", "--quiet", "-m", "Initial commit"]);
        if let Some(url) = url {
            self.git(path, &["remote", "add", "origin", url]);
        }
    }

    /// Initialize a colocated Jujutsu repository at `path` and, if given, an
    /// `origin` remote with `url`.
    pub fn jj_repo(&self, path: &Path, url: Option<&str>) {
        fs::create_dir_all(path).expect("cannot create the repository");
        self.jj(path, &["git", "init", "--colocate", "--quiet"]);
        if let Some(url) = url {
            self.jj(path, &["git", "remote", "add", "origin", url]);
        }
    }

    /// Clone the remote `name` with `rt clone` using `vcs`, returning the
    /// path of the clone.
    pub fn clone(&self, name: &str, vcs: &str) -> PathBuf {
        let url = self.bare_remote(name);
        self.rt()
            .args(["clone", "--vcs", vcs, &url])
            .assert()
            .success();
        self.dev_workspace(name)
    }

    /// Change ID of the revision `revision` of the jj repository `repo`.
    pub fn jj_change_id(&self, repo: &Path, revision: &str) -> String {
        self.jj(
            repo,
            &["log", "--no-graph", "-r", revision, "-T", "change_id"],
        )
    }

    /// Create in the jj repository `repo` a commit writing `content` in
    /// `file`, on top of the working copy.
    pub fn jj_commit(&self, repo: &Path, file: &str, content: &str) {
        write(&repo.join(file), content);
        self.jj(repo, &["commit", "-m", &format!("Write {file}")]);
    }

    /// Make the working copy of the jj repository `repo` a conflicted merge
    /// of two commits on top of `trunk()`.
    pub fn jj_conflict(&self, repo: &Path) {
        self.jj(repo, &["new", "trunk()"]);
        self.jj_commit(repo, "conflict", "a\n");
        let a = self.jj_change_id(repo, "@-");
        self.jj(repo, &["new", "trunk()"]);
        self.jj_commit(repo, "conflict", "b\n");
        let b = self.jj_change_id(repo, "@-");
        self.jj(repo, &["new", &a, &b]);
    }

    /// Add the workspace `name` of the jj repository `main`, next to it,
    /// returning its path.
    pub fn jj_workspace(&self, main: &Path, name: &str) -> PathBuf {
        let path = main.parent().expect("has a parent").join(name);
        self.jj(
            main,
            &[
                "workspace",
                "add",
                "--name",
                name,
                path.to_str().expect("UTF-8 path"),
            ],
        );
        path
    }

    /// Install a fake executable `name` running the shell `script`.
    pub fn fake_bin(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;

        let path = self.bin.join(name);
        write(&path, &format!("#!/bin/sh\n{script}\n"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("cannot make the fake executable executable");
    }
}

/// Write `content` to `path`, creating the parent directories.
pub fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("cannot create parent directory");
    }
    fs::write(path, content)
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

/// Standard output of an `rt` assertion, as a string.
pub fn stdout(assert: &assert_cmd::assert::Assert) -> String {
    String::from_utf8(assert.get_output().stdout.clone())
        .expect("non UTF-8 standard output")
}

/// Standard error of an `rt` assertion, as a string.
pub fn stderr(assert: &assert_cmd::assert::Assert) -> String {
    String::from_utf8(assert.get_output().stderr.clone())
        .expect("non UTF-8 standard error")
}

/// Sorted lines of `text`.
pub fn sorted_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines.sort();
    lines
}

/// Accept a connection, failing after [`TIMEOUT`] so that a test expecting
/// more requests than rt sends fails instead of hanging.
fn accept(listener: &TcpListener) -> std::net::TcpStream {
    listener
        .set_nonblocking(true)
        .expect("cannot make the listener non blocking");
    let start = std::time::Instant::now();

    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream
                    .set_nonblocking(false)
                    .expect("cannot make the connection blocking");
                return stream;
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(start.elapsed() < TIMEOUT, "no request received");
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("cannot accept a request: {err}"),
        }
    }
}

/// A request received by the [`FakeServer`].
#[derive(Debug, Clone)]
pub struct Request {
    /// Method of the request.
    pub method: String,
    /// Path of the request, with its query.
    pub path: String,
    /// Body of the request.
    pub body: String,
    /// Value of the `Authorization` header, if any.
    pub authorization: Option<String>,
}

/// Read a request from `stream`.
fn read_request(stream: &std::net::TcpStream) -> Request {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .expect("cannot read the request");
    let mut length = 0;
    let mut authorization = None;
    loop {
        let mut header = String::new();
        reader
            .read_line(&mut header)
            .expect("cannot read the headers");
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().expect("length");
            } else if name.eq_ignore_ascii_case("authorization") {
                authorization = Some(value.trim().to_string());
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("cannot read body");

    let mut parts = request_line.split(' ');
    Request {
        method: parts.next().expect("request with a method").to_string(),
        path: parts.next().expect("request with a path").to_string(),
        body: String::from_utf8_lossy(&body).into_owned(),
        authorization,
    }
}

/// Answer of the [`FakeServer`] to the requests of a path.
#[derive(Clone, Copy)]
pub struct Route {
    /// Path of the request, with its query.
    pub path: &'static str,
    /// Status of the answer.
    pub status: u16,
    /// Body of the answer.
    pub body: &'static str,
    /// Path of the next page, announced in the `Link` header.
    pub next: Option<&'static str>,
}

/// Fake HTTP server, answering the requests in order with JSON bodies, for
/// the OAuth endpoints (`RT_OAUTH_URL`) and the forge API
/// (`RT_GITHUB_API_URL`).
pub struct FakeServer {
    /// Base URL of the server.
    pub url: String,
    /// Thread answering the requests, giving back the requests.
    thread: JoinHandle<Vec<Request>>,
}

impl FakeServer {
    /// Start a server giving the `answers` to the requests, one per
    /// connection, with the status 200.
    pub fn start(answers: &[&str]) -> Self {
        let answers: Vec<(u16, &str)> =
            answers.iter().map(|answer| (200, *answer)).collect();
        Self::start_with_status(&answers)
    }

    /// Start a server giving the `answers`, as status and body, to the
    /// requests, one per connection.
    pub fn start_with_status(answers: &[(u16, &str)]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("cannot listen");
        let url = format!(
            "http://{}",
            listener.local_addr().expect("cannot get the address")
        );
        let answers: Vec<(u16, String)> = answers
            .iter()
            .map(|(status, body)| (*status, (*body).to_string()))
            .collect();

        let thread = std::thread::spawn(move || {
            answers
                .iter()
                .map(|(status, answer)| {
                    let stream = accept(&listener);
                    let request = read_request(&stream);

                    write!(
                        &stream,
                        "HTTP/1.1 {status} Fake\r\nContent-Type: \
                         application/json\r\nContent-Length: \
                         {}\r\nConnection: close\r\n\r\n{answer}",
                        answer.len()
                    )
                    .expect("cannot answer");

                    request
                })
                .collect()
        });

        Self { url, thread }
    }

    /// Start a server answering `count` requests by their path, with its
    /// query, whatever their order: the 404 status for the paths without a
    /// route.
    pub fn start_routed(routes: &[Route], count: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("cannot listen");
        let url = format!(
            "http://{}",
            listener.local_addr().expect("cannot get the address")
        );
        let routes: Vec<Route> = routes.to_vec();
        let base = url.clone();

        let thread = std::thread::spawn(move || {
            (0..count)
                .map(|_| {
                    let stream = accept(&listener);
                    let request = read_request(&stream);
                    let route =
                        routes.iter().find(|route| route.path == request.path);
                    let (status, body, link) = route.map_or(
                        (404, r#"{"message": "Not Found"}"#, None),
                        |route| (route.status, route.body, route.next),
                    );
                    let link = link.map_or(String::new(), |next| {
                        format!("Link: <{base}{next}>; rel=\"next\"\r\n")
                    });

                    write!(
                        &stream,
                        "HTTP/1.1 {status} Fake\r\nContent-Type: \
                         application/json\r\n{link}Content-Length: \
                         {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .expect("cannot answer");

                    request
                })
                .collect()
        });

        Self { url, thread }
    }

    /// Wait for all the answers to be given, and get the requests.
    pub fn received(self) -> Vec<Request> {
        self.thread.join().expect("the server failed")
    }

    /// Wait for all the answers to be given, and get the requests as their
    /// path and body.
    pub fn requests(self) -> Vec<String> {
        self.received()
            .into_iter()
            .map(|request| format!("{} {}", request.path, request.body))
            .collect()
    }
}

/// Lines of the terminal driven by the tests.
const TTY_ROWS: NonZeroU16 =
    NonZeroU16::new(30).expect("the terminal has lines");

/// Columns of the terminal driven by the tests.
const TTY_COLUMNS: NonZeroU16 =
    NonZeroU16::new(120).expect("the terminal has columns");

/// A program running in a terminal driven by the test: keys are sent to it,
/// and its screen is read as the user would see it.
pub struct Tty {
    /// Terminal side of the test, kept open while the program runs.
    _master: Box<dyn portable_pty::MasterPty + Send>,
    /// Input of the program.
    input: Box<dyn Write + Send>,
    /// Screen of the terminal, updated from the output of the program.
    screen: Arc<Mutex<vt100::Parser>>,
    /// The program.
    child: Box<dyn portable_pty::Child + Send + Sync>,
}

impl Tty {
    /// Run `cmd` in a new terminal.
    fn spawn(cmd: portable_pty::CommandBuilder) -> Self {
        let pair = portable_pty::native_pty_system()
            .openpty(portable_pty::PtySize {
                rows: TTY_ROWS.get(),
                cols: TTY_COLUMNS.get(),
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("cannot open a terminal");
        let child = pair
            .slave
            .spawn_command(cmd)
            .expect("cannot run the program in the terminal");
        // The program holds the only other end: its exit ends the output.
        drop(pair.slave);

        let screen =
            Arc::new(Mutex::new(vt100::Parser::new(TTY_ROWS, TTY_COLUMNS, 0)));
        let mut output = pair
            .master
            .try_clone_reader()
            .expect("cannot read the terminal");
        let parser = Arc::clone(&screen);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            // The terminal fails to read once the program exited.
            while let Ok(length) = output.read(&mut buffer) {
                if length == 0 {
                    break;
                }
                parser
                    .lock()
                    .expect("the screen is not poisoned")
                    .process(&buffer[..length]);
            }
        });
        let input = pair.master.take_writer().expect("cannot write keys");

        Self {
            _master: pair.master,
            input,
            screen,
            child,
        }
    }

    /// Text on the screen.
    pub fn screen(&self) -> String {
        self.screen
            .lock()
            .expect("the screen is not poisoned")
            .screen()
            .contents()
    }

    /// Wait for `text` to be on the screen, and get the screen.
    pub fn wait_for(&self, text: &str) -> String {
        let start = std::time::Instant::now();

        loop {
            let screen = self.screen();
            if screen.contains(text) {
                return screen;
            }
            assert!(
                start.elapsed() < TIMEOUT,
                "\"{text}\" never shown on the screen:\n{screen}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Type `keys`, given as the bytes the terminal sends.
    pub fn send(&mut self, keys: &str) {
        self.input
            .write_all(keys.as_bytes())
            .and_then(|()| self.input.flush())
            .expect("cannot send the keys");
    }

    /// Wait for the program to exit, and get its exit code and its last
    /// screen.
    pub fn wait(mut self) -> (u32, String) {
        let start = std::time::Instant::now();

        let status = loop {
            if let Some(status) =
                self.child.try_wait().expect("cannot wait for the program")
            {
                break status;
            }
            if start.elapsed() > TIMEOUT {
                let _ = self.child.kill();
                panic!("the program never exited:\n{}", self.screen());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // Let the last output reach the screen.
        std::thread::sleep(Duration::from_millis(100));

        (status.exit_code(), self.screen())
    }
}
