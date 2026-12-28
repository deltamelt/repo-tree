# Commands

This document contains the help content for the `rt` command-line program.

**Command Overview:**

* [`rt`↴](#rt)
* [`rt resolve`↴](#rt-resolve)
* [`rt resolve-url`↴](#rt-resolve-url)
* [`rt clone`↴](#rt-clone)
* [`rt insert`↴](#rt-insert)
* [`rt list`↴](#rt-list)
* [`rt tree`↴](#rt-tree)
* [`rt clean`↴](#rt-clean)
* [`rt archive`↴](#rt-archive)
* [`rt unarchive`↴](#rt-unarchive)
* [`rt fetch`↴](#rt-fetch)
* [`rt todo`↴](#rt-todo)
* [`rt todo list`↴](#rt-todo-list)
* [`rt todo next`↴](#rt-todo-next)
* [`rt todo prev`↴](#rt-todo-prev)
* [`rt repo`↴](#rt-repo)
* [`rt repo root`↴](#rt-repo-root)
* [`rt repo remote`↴](#rt-repo-remote)
* [`rt repo state`↴](#rt-repo-state)
* [`rt repo prompt`↴](#rt-repo-prompt)
* [`rt workspace`↴](#rt-workspace)
* [`rt workspace add`↴](#rt-workspace-add)
* [`rt workspace rm`↴](#rt-workspace-rm)
* [`rt git`↴](#rt-git)
* [`rt git status`↴](#rt-git-status)
* [`rt gh`↴](#rt-gh)
* [`rt pr`↴](#rt-pr)
* [`rt pr create`↴](#rt-pr-create)
* [`rt identity`↴](#rt-identity)
* [`rt identity show`↴](#rt-identity-show)
* [`rt identity apply`↴](#rt-identity-apply)
* [`rt identity setup-git`↴](#rt-identity-setup-git)
* [`rt identity login`↴](#rt-identity-login)
* [`rt rm`↴](#rt-rm)
* [`rt refresh-cache`↴](#rt-refresh-cache)

## `rt`

Repo-tree - Local Repository manager

**Usage:** `rt [OPTIONS] <COMMAND>`

###### **Subcommands:**

* `resolve` — Resolve the name of a repository into its path
* `resolve-url` — Resolve the URL of a repository into its path
* `clone` — Clone a repository within the repo tree. Without the URL of a repository, search the forge for the repository to clone
* `insert` — Move a repository existing outside the repo tree where it belongs within it
* `list` — List all repositories in the repo tree
* `tree` — Display a tree of your repo tree
* `clean` — Clean the repo tree. Move the repositories where they belong and remove empty directories
* `archive` — Archive the repository on its forge and move it to the archive tree-space
* `unarchive` — Unarchive the repository on its forge and move it back to the dev tree-space
* `fetch` — Fetch all the repositories within the repo tree
* `todo` — Commands related to the repository state. Find out if there is something to do in any of the repositories of your repo tree, and help tackles then down
* `repo` — Actions for any type of repository
* `workspace` — Manage the workspaces of a repository: the directories, next to its main workspace, where other versions of it are checked out
* `git` — Actions for git repositories
* `gh` — Run `gh` with the API token of the identity of the repository it works on: the one given with `-R/--repo`, or the repository of the current directory, or the default identity for github.com. Without any identity configured, `gh` runs as it is
* `pr` — Manage the GitHub pull requests of a Jujutsu repository
* `identity` — Manage the identities used in the repositories
* `rm` — Remove a repository from the repo tree
* `refresh-cache` — Refresh the repositories cache

###### **Options:**

* `-R`, `--refresh-cache` — Force recreating the cache
* `--color <COLOR>` — Force output color behavior

  Default value: `auto`

  Possible values:
  - `auto`:
    Automatically enable or disable colors based on the type of output (default)
  - `never`:
    Never color the colored output
  - `always`:
    Always color the colored output




## `rt resolve`

Resolve the name of a repository into its path

**Usage:** `rt resolve [OPTIONS] [REPO_ID]`

###### **Arguments:**

* `<REPO_ID>` — Repository identifier to resolve into the actual path within the repo tree

###### **Options:**

* `-t`, `--tree <TREE>` — Precise the tree-space from which you want the repository

  Possible values:
  - `dev`:
    Main tree, where active, user-modified repository are
  - `archive`:
    Where archived / read-only repositories are stored
  - `local`:
    Tree for repositories which exists only locally

* `-w`, `--workspace <WORKSPACE>` — Resolve to the workspace with this name instead of the main one
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt resolve-url`

Resolve the URL of a repository into its path

**Usage:** `rt resolve-url [OPTIONS] <REPO_ID>`

###### **Arguments:**

* `<REPO_ID>` — Repository identifier to resolve into the actual path within the repo tree

###### **Options:**

* `-t`, `--tree <TREE>` — Precise the tree-space from which you want the repository

  Possible values:
  - `dev`:
    Main tree, where active, user-modified repository are
  - `archive`:
    Where archived / read-only repositories are stored
  - `local`:
    Tree for repositories which exists only locally

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt clone`

Clone a repository within the repo tree. Without the URL of a repository, search the forge for the repository to clone

**Usage:** `rt clone [OPTIONS] [QUERY]`

###### **Arguments:**

* `<QUERY>` — URL of the repository to clone, or the query to start the search of the forge with

###### **Options:**

* `--host <HOST>` — Host of the forge to search first, among the hosts which forge rt can search. By default, the host most repositories of the repo tree are cloned from
* `-v`, `--vcs <VCS>` — Type of version control system to use to clone the repository

  Possible values:
  - `git`:
    Git
  - `jujutsu`:
    Jujutsu (jj)
  - `jujutsu-git`:
    Jujutsu collocated with Git

* `-f`, `--force-tree <FORCE_TREE>` — If a doubt subsist as if the repository to clone is an archive or not

  Possible values:
  - `dev`:
    Force the repository to be added in the dev tree-space, if the repository has a remote configured
  - `archive`:
    Force the repository to be added in the archive tree-space, if the repository has a remote configured




## `rt insert`

Move a repository existing outside the repo tree where it belongs within it

**Usage:** `rt insert [OPTIONS] <PATH>`

###### **Arguments:**

* `<PATH>` — Path to the repository to insert

###### **Options:**

* `-f`, `--force-tree <FORCE_TREE>` — If the repository to insert, has a remote and doubt subsist as if is an archived or not repository tree-space

  Possible values:
  - `dev`:
    Force the repository to be added in the dev tree-space, if the repository has a remote configured
  - `archive`:
    Force the repository to be added in the archive tree-space, if the repository has a remote configured

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt list`

List all repositories in the repo tree

**Usage:** `rt list [OPTIONS]`

###### **Options:**

* `-H`, `--host <HOSTS>` — Filter the repositories to list by their host. For example, "github" or "local". You can specify glob patterns. Can be specified multiple times as an union filter
* `-N`, `--name <NAMES>` — Filter the repositories to list by their name. You can specify glob patterns. For example to filter only GitHub repositories from a certain organization (e.g. 'owner'), you could use the 'owner/*' as value for this argument, and "github" as value of the --host argument. Can be specified multiple times as an union filter
* `-T`, `--tree <TREES>` — Filter the repositories to list by the tree-space they belong to. You can specify glob patterns. For example to filter only archived repositories you could use the "archive" value for this argument. Can be specified multiple times as an union filter
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt tree`

Display a tree of your repo tree

**Usage:** `rt tree [OPTIONS]`

###### **Options:**

* `-t`, `--tree <TREE>` — Filter the tree view based on a specific tree

  Possible values:
  - `dev`:
    Main tree, where active, user-modified repository are
  - `archive`:
    Where archived / read-only repositories are stored
  - `local`:
    Tree for repositories which exists only locally

* `-R`, `--refresh-cache` — Force recreating the cache
* `--no-pager` — Print the tree without the pager, which is used on a terminal



## `rt clean`

Clean the repo tree. Move the repositories where they belong and remove empty directories

**Usage:** `rt clean [OPTIONS]`

###### **Options:**

* `-d`, `--dry-run` — Do not perform any change on the repo tree. Simply print what would be done



## `rt archive`

Archive the repository on its forge and move it to the archive tree-space

**Usage:** `rt archive [OPTIONS] [REPO_ID]`

###### **Arguments:**

* `<REPO_ID>` — Repository identifier identifying the repository, the current one if not given

###### **Options:**

* `-n`, `--dry-run` — Print what would be done, without doing it
* `--local` — Only move the repository, without changing it on its forge
* `-y`, `--yes` — Change the repository on its forge without asking for confirmation
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt unarchive`

Unarchive the repository on its forge and move it back to the dev tree-space

**Usage:** `rt unarchive [OPTIONS] [REPO_ID]`

###### **Arguments:**

* `<REPO_ID>` — Repository identifier identifying the repository, the current one if not given

###### **Options:**

* `-n`, `--dry-run` — Print what would be done, without doing it
* `--local` — Only move the repository, without changing it on its forge
* `-y`, `--yes` — Change the repository on its forge without asking for confirmation
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt fetch`

Fetch all the repositories within the repo tree

**Usage:** `rt fetch [OPTIONS]`

###### **Options:**

* `-q`, `--quiet` — Suppress output to the minimum, only the final summary will be printed
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt todo`

Commands related to the repository state. Find out if there is something to do in any of the repositories of your repo tree, and help tackles then down

**Usage:** `rt todo [OPTIONS] <COMMAND>`

###### **Subcommands:**

* `list` — List the repositories where you have something to do to keep them up-to-date, and what
* `next` — Go to the next repository where you have to do something to keep it up-to-date
* `prev` — Go to the previous repository where you have to do something to keep it up-to-date

###### **Options:**

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt todo list`

List the repositories where you have something to do to keep them up-to-date, and what

**Usage:** `rt todo list [OPTIONS]`

###### **Options:**

* `-H`, `--host <HOSTS>` — Filter the repositories to list by their host. For example, "github" or "local". You can specify glob patterns. Can be specified multiple times as an union filter
* `-N`, `--name <NAMES>` — Filter the repositories to list by their name. You can specify glob patterns. For example to filter only GitHub repositories from a certain organization (e.g. 'owner'), you could use the 'owner/*' as value for this argument, and "github" as value of the --host argument. Can be specified multiple times as an union filter
* `-T`, `--tree <TREES>` — Filter the repositories to list by the tree-space they belong to. You can specify glob patterns. For example to filter only archived repositories you could use the "archive" value for this argument. Can be specified multiple times as an union filter
* `-v`, `--verbose` — Show a state for all repositories
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt todo next`

Go to the next repository where you have to do something to keep it up-to-date

**Usage:** `rt todo next [OPTIONS]`

###### **Options:**

* `-H`, `--host <HOSTS>` — Filter the repositories to list by their host. For example, "github" or "local". You can specify glob patterns. Can be specified multiple times as an union filter
* `-N`, `--name <NAMES>` — Filter the repositories to list by their name. You can specify glob patterns. For example to filter only GitHub repositories from a certain organization (e.g. 'owner'), you could use the 'owner/*' as value for this argument, and "github" as value of the --host argument. Can be specified multiple times as an union filter
* `-T`, `--tree <TREES>` — Filter the repositories to list by the tree-space they belong to. You can specify glob patterns. For example to filter only archived repositories you could use the "archive" value for this argument. Can be specified multiple times as an union filter
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt todo prev`

Go to the previous repository where you have to do something to keep it up-to-date

**Usage:** `rt todo prev [OPTIONS]`

###### **Options:**

* `-H`, `--host <HOSTS>` — Filter the repositories to list by their host. For example, "github" or "local". You can specify glob patterns. Can be specified multiple times as an union filter
* `-N`, `--name <NAMES>` — Filter the repositories to list by their name. You can specify glob patterns. For example to filter only GitHub repositories from a certain organization (e.g. 'owner'), you could use the 'owner/*' as value for this argument, and "github" as value of the --host argument. Can be specified multiple times as an union filter
* `-T`, `--tree <TREES>` — Filter the repositories to list by the tree-space they belong to. You can specify glob patterns. For example to filter only archived repositories you could use the "archive" value for this argument. Can be specified multiple times as an union filter
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt repo`

Actions for any type of repository

**Usage:** `rt repo [OPTIONS] <COMMAND>`

###### **Subcommands:**

* `root` — Get the root and type of the repository the working directory or its parent is into
* `remote` — Get the remote associated with the repository
* `state` — Find out if there is something to do by the user in order to keep this repository updated
* `prompt` — Generate the prompt for your shell

###### **Options:**

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt repo root`

Get the root and type of the repository the working directory or its parent is into

**Usage:** `rt repo root [OPTIONS]`

###### **Options:**

* `-p`, `--parent` — Get the root of the repository the parent directory of the current working directory is in
* `--print-type` — Also display repository types. The output will then have 3 lines: the root of the repository, then whether it is a Git repository and whether it is a Jujutsu repository (true or false)
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt repo remote`

Get the remote associated with the repository

**Usage:** `rt repo remote [OPTIONS]`

###### **Options:**

* `-r`, `--repository <REPOSITORY>` — Path to within the git repository to work with
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt repo state`

Find out if there is something to do by the user in order to keep this repository updated

**Usage:** `rt repo state [OPTIONS]`

###### **Options:**

* `-r`, `--repository <REPOSITORY>` — Path to within the git repository to work with
* `-v`, `--verbose` — Verbose mode, print all available information on the repository alongside its state
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt repo prompt`

Generate the prompt for your shell

**Usage:** `rt repo prompt [OPTIONS]`

###### **Options:**

* `-r`, `--repository <REPOSITORY>` — Path to within the repository to work with
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt workspace`

Manage the workspaces of a repository: the directories, next to its main workspace, where other versions of it are checked out

**Usage:** `rt workspace [OPTIONS] <COMMAND>`

###### **Subcommands:**

* `add` — Create a workspace of a repository of the dev tree-space, in the directory of the repository next to its main workspace (`default`). Print its path
* `rm` — Remove a workspace of a repository: the version control system forgets it and its directory is deleted. The main workspace cannot be removed

###### **Options:**

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt workspace add`

Create a workspace of a repository of the dev tree-space, in the directory of the repository next to its main workspace (`default`). Print its path

**Usage:** `rt workspace add [OPTIONS] <NAME> [REPO_ID]`

###### **Arguments:**

* `<NAME>` — Name of the workspace, which is also the name of its directory
* `<REPO_ID>` — Identifier of the repository to create a workspace for. Defaults to the repository of the current directory

###### **Options:**

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt workspace rm`

Remove a workspace of a repository: the version control system forgets it and its directory is deleted. The main workspace cannot be removed

**Usage:** `rt workspace rm [OPTIONS] [NAME] [REPO_ID]`

###### **Arguments:**

* `<NAME>` — Name of the workspace to remove. Defaults to the workspace of the current directory
* `<REPO_ID>` — Identifier of the repository of the workspace. Defaults to the repository of the current directory

###### **Options:**

* `-f`, `--force` — Remove the workspace without asking for confirmation
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt git`

Actions for git repositories

**Usage:** `rt git [OPTIONS] <COMMAND>`

###### **Subcommands:**

* `status` — Custom git status. Concise, with all the data and without help text

###### **Options:**

* `-R`, `--refresh-cache` — Force recreating the cache



## `rt git status`

Custom git status. Concise, with all the data and without help text

**Usage:** `rt git status [OPTIONS]`

###### **Options:**

* `-r`, `--repository <REPOSITORY>` — Path to within the git repository to work with
* `--no-relative-path` — Print path relative to the root of the repository and not the current working directory
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt gh`

Run `gh` with the API token of the identity of the repository it works on: the one given with `-R/--repo`, or the repository of the current directory, or the default identity for github.com. Without any identity configured, `gh` runs as it is.

The arguments are not parsed by rt, so global rt options cannot be given.

**Usage:** `rt gh [ARGS]...`

###### **Arguments:**

* `<ARGS>` — Arguments given to `gh` as they are



## `rt pr`

Manage the GitHub pull requests of a Jujutsu repository

**Usage:** `rt pr <COMMAND>`

###### **Subcommands:**

* `create` — Create the GitHub pull request of a bookmark of a Jujutsu repository



## `rt pr create`

Create the GitHub pull request of a bookmark of a Jujutsu repository.

When there are other bookmarks between `trunk()` and the bookmark, the pull requests are stacked: each one is based on the previous one and they are grouped in a GitHub stack. Only the pull request of the head is created, the lower ones must exist already.

The bookmarks must be pushed, rt never pushes them. `gh` creates the pull request, with the API token of the identity of the repository.

**Usage:** `rt pr create [OPTIONS] [HEAD_REVSET] [-- <PASSTHROUGH>...]`

###### **Arguments:**

* `<HEAD_REVSET>` — Revset of the head of the stack, by default the closest bookmark. The revset aliases of your configuration are not available

  Default value: `heads(::@ & bookmarks())`
* `<PASSTHROUGH>` — Other arguments for `gh pr create`

###### **Options:**

* `--repo <REPO>` — GitHub repository, as `[HOST/]OWNER/REPO`, by default the one of the remote of `trunk()`
* `--base <BASE>` — Base branch of the bottom pull request, by default the one of `trunk()`
* `--open` — Mark the pull requests of the stack as ready for review
* `--no-fetch` — Do not fetch before checking that the bookmarks are pushed
* `--yes` — Do not ask anything: rewrite the stack if needed, and do not look for the input of a previous failure
* `--dry-run` — Print the commands changing something on GitHub without running them
* `-t`, `--title <TITLE>` — Title of the pull request
* `-b`, `--body <BODY>` — Body of the pull request
* `-F`, `--body-file <BODY_FILE>` — File to read the body from
* `-m`, `--milestone <MILESTONE>` — Milestone to add the pull request to
* `-T`, `--template <TEMPLATE>` — Template to start the body from
* `--recover <RECOVER>` — File of the input of a previous failure to recover
* `-r`, `--reviewer <REVIEWER>` — Reviewer to request, can be repeated
* `-a`, `--assignee <ASSIGNEE>` — Person to assign, can be repeated
* `-l`, `--label <LABEL>` — Label to add, can be repeated
* `-p`, `--project <PROJECT>` — Project to add the pull request to, can be repeated
* `-d`, `--draft` — Create a draft
* `-f`, `--fill` — Use the commits for the title and the body
* `--fill-first` — Use the first commit for the title and the body
* `--fill-verbose` — Use the messages of the commits for the body
* `-e`, `--editor` — Write the title and the body in the editor
* `-w`, `--web` — Create the pull request in the browser
* `--no-maintainer-edit` — Do not let the maintainers push to the branch



## `rt identity`

Manage the identities used in the repositories

**Usage:** `rt identity <COMMAND>`

###### **Subcommands:**

* `show` — Display the identity to use in a repository, the identities it is made of and how the repository configuration differs from it
* `apply` — Set the identity to use in the configuration of a repository, or of all the repositories of the repo tree
* `setup-git` — Configure Git, in the global configuration, to ask rt for the credentials of the hosts the identities have Git tokens for, and of the GitHub gists along with GitHub
* `login` — Log in to GitHub or GitLab in the browser, to obtain a token the identities can use under the given name, as a token of the secrets file. The token expires and is renewed when used



## `rt identity show`

Display the identity to use in a repository, the identities it is made of and how the repository configuration differs from it

**Usage:** `rt identity show [OPTIONS]`

###### **Options:**

* `-r`, `--repository <REPOSITORY>` — Path to within the repository to work with



## `rt identity apply`

Set the identity to use in the configuration of a repository, or of all the repositories of the repo tree

**Usage:** `rt identity apply [OPTIONS]`

###### **Options:**

* `-r`, `--repository <REPOSITORY>` — Path to within the repository to work with
* `-a`, `--all` — Apply the identities to all the repositories of the repo tree
* `-d`, `--dry-run` — Only print the changes the repositories need, without writing them



## `rt identity setup-git`

Configure Git, in the global configuration, to ask rt for the credentials of the hosts the identities have Git tokens for, and of the GitHub gists along with GitHub

**Usage:** `rt identity setup-git [OPTIONS]`

###### **Options:**

* `-n`, `--dry-run` — Only print the configuration, without writing it



## `rt identity login`

Log in to GitHub or GitLab in the browser, to obtain a token the identities can use under the given name, as a token of the secrets file. The token expires and is renewed when used

**Usage:** `rt identity login [OPTIONS] <NAME>`

###### **Arguments:**

* `<NAME>` — Name to store the token under

###### **Options:**

* `--host <HOST>` — Host to log in to

  Default value: `github.com`



## `rt rm`

Remove a repository from the repo tree

**Usage:** `rt rm [OPTIONS] [REPO_ID]`

###### **Arguments:**

* `<REPO_ID>` — Repository identifier identifying the repository to remove

###### **Options:**

* `-f`, `--force` — Remove the repository without asking for confirmation
* `-R`, `--refresh-cache` — Force recreating the cache



## `rt refresh-cache`

Refresh the repositories cache

**Usage:** `rt refresh-cache`



