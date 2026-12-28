# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Release highlights

- Introduction of the `tree-spaces`, you have three available ones being:

  - `dev`: Active (non-archived) repositories with a remote.
  - `local`: Repositories without a remote.
  - `archive`: Archive repositories with a remote.

- Repositories of the `dev` tree-space can have several workspaces, Jujutsu
  workspaces or Git worktrees, all in the directory of the repository: the
  main one in `default/`, the other ones named after the workspace.

### Breaking changes

- The introduction of tree-spaces re-organize the repo-tree. To migrate from a
  previous version you must do the following commands:
  ```bash
  mkdir ${REPO_TREE_DIR}/dev
  mv ${REPO_TREE_DIR}/* ${REPO_TREE_DIR}/dev
  mv ${REPO_TREE_DIR}/dev/local ${REPO_TREE_DIR}
  rt refresh-cacge
  ```
- The repositories of the `dev` tree-space move into a `default/` directory,
  `dev/github/owner/repo` becoming `dev/github/owner/repo/default`, and their
  workspaces next to it, `dev/github/owner/repo/<workspace>`. `rt clean` moves
  the repositories and their workspaces, those of the former `agent`
  tree-space included. Run `rt clean --dry-run` to see the moves first. The
  first command reports a failure to load the repositories cache, whose format
  changed, and rebuilds it.
- The host and name filters arguments used in `rt list` or `rt todo *` commands
  are now glob. Previously we were filtering on exact match for the _host_,
  which is still compatible with the glob syntax, but the _name_ filtering was
  matching on names starting with the provided pattern. The behavior for the
  _name_ filter is now fully changed you need to edit your script to add a `*`
  at the end of your name filter to obtain the previous behavior.
- Command `rt repo remote` changed behavior. This command now is a user
  interface to get a remote of the repository, if there is several choices, then
  we ask the user for which one they want.
- **jj prompt**: The `prompt.jj.bookmark.remote` color is replaced by the
  `prompt.jj.bookmark.untracked` table, with a `name` and a `remote` color to
  color the bookmark name and its remote separately.
- **jj prompt**: The `prompt.jj.tags` configuration is replaced by
  `prompt.jj.tag`, with the same structure as `prompt.jj.bookmark`. The
  `prompt.jj.bookmark.none` configuration is removed: nothing is displayed
  anymore when there is no bookmark nor tag to show.

### Deprecations

None

### New features

- **doc**: The documentation moves from the README to a book in `docs/`, with
  one page per topic, built with [mdBook](https://rust-lang.github.io/mdBook/)
  and published at <https://deltamelt.github.io/repo-tree/>.
- We are no more depending on the `jj-lib` crate. All `jj` interaction are done
  by calling the CLI.
- **jj prompt**: Display the list of locally deleted bookmarks pending to be either
  pushed and deleted from the remote too or to be forgotten locally about.
- **jj prompt**: Make the bookmark and tags prompt even more configurable. Might
  break local configuration.
- **jj prompt**: Display the tags with the same logic as the bookmarks: tags
  on the parent, current and descendant commits, local, tracked and remote only
  tags, and locally deleted tags pending some action.
- Add new command `rt workspace add <NAME>` and `rt workspace rm [NAME]` to add
  and remove the workspaces of a repository of the `dev` tree-space, next to
  its main one.
- **skill**: Add `skills/rt/SKILL.md`, a skill teaching AI coding agents the
  `rt` commands and to create their workspaces with `rt workspace add`.
- **cli**: The help is colored, as the help of cargo: headers, commands and
  options stand out.
- **resolve**: A repository with several workspaces resolves to its main
  workspace, with a warning listing the other ones, which `--workspace`
  selects.
- **identity**: Configure the identities to use in the repositories: a
  `default` identity and identities overriding part of it for a host, a
  directory of a host or a single repository.
- **identity**: `rt identity show` displays the identity of a repository and
  the identities it is made of.
- **identity**: `rt identity apply` writes the identity in the Jujutsu and Git
  configuration of a repository, or of all of them with `--all`, and
  `rt identity show` lists the differences.
- **identity**: `rt identity apply --dry-run` prints the changes the
  repositories need without writing them.
- **clone**: `rt clone` sets the identity of the cloned repository. Jujutsu
  repositories get it for the clone itself, so that the first working-copy
  commit already has the right author.
- **identity**: Refreshing the repositories cache, which `rt insert` also does,
  sets the identity of the repositories whose configuration differs from it,
  with a hint listing the changes.
- **identity**: After a change of the configuration file, the next `rt`
  command using the repositories cache sets the new identities in the
  repositories.
- **identity**: Identities select the tokens to use per host, kept apart in a
  `secrets.toml` file. `rt credential` is a Git credential helper giving Git
  the token of the identity of the repository, `github.com` tokens included
  for the gists of `gist.github.com`.
- **identity**: `rt identity setup-git` configures Git to use `rt credential`
  for the hosts with Git tokens, and for `gist.github.com` along with
  `github.com`.
- **gh**: `rt gh` runs the GitHub CLI with the API token of the identity of the
  repository it works on.
- **identity**: `rt identity login` logs in to GitHub in the browser, with the
  OAuth device flow, and stores the token for the identities to use like a
  token of `secrets.toml`. `host.<host>.oauth_client_id` sets the OAuth app
  of a GitHub Enterprise host.
- **identity**: The tokens of `rt identity login` expire after 8 hours.
  `rt credential` and `rt gh` renew an expired one before using it, until its
  refresh token expires after 6 months: then `rt` asks to log in again.
- **identity**: When Git rejects a token, `rt credential` tells which one,
  and for a token of `rt identity login`, how to log in again or have an
  organization approve the rt OAuth app.
- **identity**: `oauth_client_id` can be the client ID of a GitHub App, whose
  tokens have the permissions of the app.
- **utils**: The generated shell utils run `gh` through `rt gh`.
- **workspace**: Git repositories get workspaces too, as Git worktrees:
  `rt workspace add` and `rt workspace rm` create and remove them, and
  refreshing the repositories cache prunes the worktrees whose directory was
  deleted.
- **forge**: `rt clean`, `rt insert` and `rt clone` ask the GitHub API
  whether a repository is archived, to put it in the `archive` tree-space,
  authenticated with the API token of the identity of the repository. Without
  API token, only public repositories can be asked about.
- **forge**: `rt clean` lists the repositories of each owner at once instead of
  asking the forge about every repository one by one, and asks concurrently
  about the ones the listing misses (renamed, transferred or private ones).
  Requests to the forges time out after 30 seconds, and a repository the forge
  failed to answer for is no longer asked about twice.
- **forge**: `rt clean` and `rt insert` follow the repositories renamed or
  transferred on GitHub: the remote URL is updated to the new name, and the
  repository moved to the location of that name.
- **clone**: Without the URL of a repository, `rt clone` searches the forge in
  a search view: Enter searches the query typed, showing the progress of the
  search until its results, among which the repository to clone is selected.
  The argument is searched at once, `--host` selects the forge to start with,
  Tab switches forge. Only GitHub can be searched for now.
- **clone**: Cloning a fork adds the repository it is a fork of as a remote
  named after its owner, fetched, `origin` remaining the fork. Only GitHub
  tells the forks for now.
- **forge**: GitLab forges are asked as GitHub ones, with the API token of the
  identity: archive state, renames, `rt clone` search and fork parent. A
  search `group/term` searches `term` within the group.
- **forge**: Forgejo forges, such as Codeberg, are asked as GitHub ones too.
- **utils**: The shell utils (`rcd`, `repo-clone`, `gtr`, `gs`, `todo`, `gh`)
  are generated for bash too.
- **utils**: The shell utils are generated for fish too, completed as the `rt`
  commands they run.
- **tree**: On a terminal, `rt tree` shows the tree through the pager
  (`$PAGER`, `less` by default), `--no-pager` printing it.
- **archive**: `rt archive` archives a repository on its forge and moves it to
  the archive tree-space, `rt unarchive` does the opposite.
- **identity**: `rt identity login --host <host>` logs in to GitLab too, with
  the rt OAuth application on gitlab.com, and with the one set in
  `host.'<host>'.oauth_client_id` on a self-managed instance.
- **clone**: Without `--host`, the search starts on the host most
  repositories of the repo tree come from.
- **pr**: `rt pr create` creates the GitHub pull request of a bookmark of a
  Jujutsu repository, with the API token of its identity. The pull requests of
  the bookmarks between `trunk()` and this one are grouped in a GitHub stack.

### Fixed bugs

- **cli**: The help of `rt todo list` describes the command, instead of the
  one of `rt git status`, the help of `rt insert` tells that it moves the
  repository instead of cloning it, and the help of `rt clone --host` tells
  that the search starts on the host most repositories come from, instead of
  asking.
- **utils**: In zsh, `repo-clone` fails when `rt clone` fails, instead of
  succeeding without moving, and no longer runs `rt clone` again to print its
  error.
- **identity**: The empty lines of a multi-line value of the Jujutsu
  configuration of a repository are no longer lost when reading it.
- Fix computation of the expected path of a local repository, to properly use
  the configuration values.
- **rcd**: Fix bug when arguments contain -h anywhere within. The function was
  then printing the help text instead of doing the resolution.
- **fetch**: Fix the `jj` command line that was fetching the repository to use
  the default fetch configuration. Using `rt fetch` we did not fetch the tags.
- **resolve**: Fix computation of the short repository identifiers when there
  was a conflict.
- **jj prompt**: Display the untracked remote bookmarks of a local bookmark
  apart from it, instead of merging them in the local bookmark as if they were
  tracked.
- **workspace**: Fix the repositories cache sometimes still listing the
  previous workspaces after `rt workspace add` or `rt workspace rm`.
- **workspace**: Refresh the repositories cache automatically when a workspace
  is added or removed outside of `rt`.
- **rm**: Fix the confirmation messages of `rt rm` and `rt workspace rm`, which
  were broken over two lines, and name the workspace `rt workspace rm` removes.
- **rm**: Fix `rt rm` and `rt workspace rm` crashing after removing the
  repository when its parent directory was left empty. Empty parent directories
  are now removed up to the tree-space directory, and errors are reported
  instead of crashing.
- Fix the repositories cache losing the Jujutsu repositories when refreshed
  from a directory which does not exist anymore, as after `rt workspace rm`.
- **workspace**: `rt workspace rm` now forgets the workspace in Jujutsu before
  deleting its directory, and fails when asked to remove the default or the
  only workspace of a repository.
- **workspace**: When refreshing the repositories cache, forget, with a
  warning, the Jujutsu workspaces which directory has been deleted, so that
  `rt` and `jj` agree on the list of workspaces. Nothing is forgotten while a
  repository of the tree cannot be loaded, which is what a workspace moved by
  hand looks like.
- **completion**: The completion of the `todo` shell function completes the
  `rt todo` arguments instead of the `rt git status` ones.
- **rm**, **workspace**: The help of `--force` tells that it skips the
  confirmation. Failing to read the confirmation aborts instead of crashing.
- **git prompt**: Display the current branch, only the other branches pointing
  at the same commit were displayed.
- **prompt**: No longer display empty fields, for an empty status summary or a
  host without representation.
- **repo**: The errors of `rt repo remote` are printed on the standard error
  instead of the standard output, which is meant for the remote URL.
- **fetch**: Report why a repository could not be fetched. The error of a
  Jujutsu fetch was silently ignored.
- **tree**: The short option to refresh the cache is `-R`, as for the other
  commands, instead of `-r`. A repository whose submodules cannot be read is
  displayed without them instead of making `rt tree` crash.
- **list**, **todo**: The `--host local` filter, suggested by the help, now
  selects the repositories without remote. It matched nothing.
- **resolve**: The fzf preview shows the state of the workspace given with
  `--workspace`, instead of the main one, without the warnings of
  `rt resolve`.
- **resolve-url**: Return the main workspace of the repository, instead of the
  last workspace found. Exit with code 2 when nothing matches, as `rt resolve`
  does.
- **clone**: Fail when the clone location exists and is not a repository,
  instead of succeeding without printing the location. The error about an
  invalid URL names the URL.
- **insert**: Removing the directories left empty by the move of a repository
  no longer goes up outside of the repo-tree, it could remove empty directories
  of the user up to the root of the filesystem. `rt insert .` and relative paths
  no longer make `rt` crash.
- **clean**: `rt clean --dry-run` no longer loops forever when there are empty
  directories, it lists them as to be removed. `rt clean` stops with an error
  when an empty directory cannot be removed, instead of looping forever, and
  names the paths when a repository cannot be moved.
- **clean**: `rt clean --dry-run` no longer changes the repositories: the
  refresh of the cache it does forgot the workspaces whose directory was
  deleted and set the identities.
- **config**: Warn about the `repository.ignore` and
  `repository.extend_ignore` patterns which can only match within the repo
  tree. Repositories within the repo tree cannot be ignored, such patterns
  were silently without effect.
- **clean**: Moving a Jujutsu repository or one of its workspaces keeps them
  linked together. The workspaces lost their repository, and the next refresh
  of the cache forgot them as their recorded directory no longer existed.
- **cache**: The cache is now located in `XDG_CACHE_HOME` when it is set, and
  is written atomically so that a concurrent `rt` never reads a partial cache.
  The first run no longer reports an error about the missing cache.
- **cache**: A missing or unreadable repo-tree root, or an unreadable directory
  in it, is reported as an error instead of making `rt` crash. A repository
  which cannot be loaded is reported, instead of being silently explored as a
  directory of the tree, which reported and let `rt clean` remove the empty
  directories of its `.git` directory.
- **refresh-cache**: Exit with an error when the cache cannot be written.
- **resolve**: Every repository can now be resolved by the shortest end of its
  name which identifies it. A local repository named as the last component of
  another repository could not be resolved at all, a third repository sharing a
  short name with two others took over that short name, and two repositories
  with the same full name were both dropped. A name shared by repositories of
  different hosts now needs the host prefix. The warning about an alias to an
  unknown repository now names the alias.
- **tree**: The URL of a submodule configured relatively to the URL of its main
  repository (`../other.git`) is resolved as git does. One more path component
  was removed, and the URL of a main repository with a scp-like remote was
  converted into a `ssh://` URL.
- **jj prompt**: In a repository colocated with Git, a bookmark existing only
  locally is displayed as local, instead of as tracked by the `git` pseudo
  remote.
- **jj**: An unexpected output of `jj git remote list` or `jj workspace list`
  is reported as an error instead of making `rt` crash. `rt workspace add` to a
  destination which already exists, or whose parent is a file, reports an
  error instead of crashing.
- **repository**: Looking for the repository of a relative path, as done by
  `rt insert`, no longer ends up with the repository of the current directory
  when the path is not inside a repository.
- **git status**: The path of a conflicted file containing a space is no longer
  truncated at the first space. An unexpected output of `git status` is
  reported as an error naming the line, instead of making `rt` crash, and
  unknown headers of future git versions are ignored.
- **git prompt**: Untracked files are displayed once, instead of once in the
  staged and once in the unstaged colors. Conflicted files are now shown in the
  status summary, with the new `prompt.git.status.conflicted` symbol.
- **repo id**: A repository whose remote is a path on the local filesystem,
  or a `file://` URL, is now handled as a local repository. Such repositories
  could not be parsed and were ignored by the repositories search, which
  explored their `.git` directory instead. Remote URLs whose path contains `.`,
  `..` or empty components are rejected, so they cannot designate a location
  outside the repo-tree, and a scp-like URL with an absolute path no longer
  leads to an absolute location.
- **completion**: The completion of the `--host` options now proposes the host
  names starting with the typed text. It used to compare the text with the host
  URL, proposing for instance nothing for `kern` and `kernel` for `git`.
- **git prompt**: Display the "ahead" symbol, instead of the "up-to-date" one,
  when the current branch is ahead of its upstream.
- **config**: A missing `root` without `REPO_TREE_DIR`, or a relative
  `REPO_TREE_DIR`, is now reported as an error instead of making `rt` crash.
  An empty or relative `XDG_CONFIG_HOME` is ignored, as required by the XDG
  Base Directory specification.
- **config**: Every configuration table can now be partially written, the
  missing values take their default value. For instance a `[repository]`
  table with only `ignore`, or a `[tree.archive]` table with only `dir_name`
  were rejected.
- **config**: A color given as an array with other than 3 values is now
  reported as a configuration error instead of making `rt` crash. The `text`
  and `color` of a colored text can now each be omitted.
- **todo**: `rt todo next` now goes forward in the list of repositories and
  `rt todo prev` backward, from inside a repository as from outside of it. Both
  no longer hang when the current repository is not in the filtered list, and
  never propose the current repository, including from one of its workspaces.
- **errors**: The errors about a repository in an unexpected tree-space and
  about a directory which is not a repository now name the tree-space and the
  directory instead of repeating the repository or the version control system.
- **tree**: `rt tree` shows, under each git submodule, how many commits its
  checkout is ahead of and behind the commit recorded in the main repository,
  or that it is not checked out. These counts were computed from the main
  repository objects, which do not hold the submodule commits, and were never
  shown.
- **workspace**: A Git worktree, which includes the workspaces Jujutsu creates
  in a repository colocated with Git, is no longer taken for a submodule.
  Moving such a workspace with `rt clean` keeps Git able to find its
  repository too, not only Jujutsu.

## [0.2.0] - 2026-06-21

### Fixed bugs

- Fix bad prompt for jujutsu repository when the repository is not the default
  workspace.

- Support the presence of username in SSH remote URLS.

- Fix `rt todo prev` and `rt todo next` commands due to a bad iteration.

- Fixes for auto-completion:
  - remove multiple suggestion for a same repository with multiple identifiers
    for a single suggestion.
  - Be deterministic with the order of the suggestions.

## [0.1.0] - 2026-04-17

Initial release.
