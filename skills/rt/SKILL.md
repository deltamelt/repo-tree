---
name: rt
description: How to work inside a repo tree managed by `rt` (repo-tree), and where to put a jj workspace or Git worktree. Use this skill before creating any jj workspace or Git worktree, before cloning a repository, and whenever you need to find, list or check the state of repositories on a machine that has `rt`, which you can tell by a path like `~/work/dev/github/owner/repo/default`, a `REPO_TREE_DIR` variable, or the user mentioning rt, repo-tree, rcd or the repo tree. Also use it when the user asks you to work on a separate copy, an isolated checkout or in parallel with them.
---

# Working in an `rt` repo tree

`rt` keeps every repository of the machine in one directory tree, at a path
computed from the remote URL of the repository. Tools and people find
repositories by that path, so a repository or a workspace created anywhere
else is lost to them: `rt` does not see it, `rcd` cannot jump to it, and
`rt clean` may later move it. Let `rt` choose the paths.

## The layout

The root of the tree is the `root` setting of the configuration, or
`$REPO_TREE_DIR`. It holds three tree-spaces:

```text
<root>/
├── dev/<host>/<owner>/<repo>/      active repositories, with their workspaces
│   ├── default/                    the main workspace
│   └── <name>/                     the workspace <name>
├── archive/<host>/<owner>/<repo>/  archived repositories, no workspaces
└── local/<repo>/                   repositories without a remote, no workspaces
```

A repository of `dev` is a directory of workspaces. Its main workspace, the
user's own checkout, is always `default/`. Every other workspace sits next to
it, in a directory named after the workspace. For a Jujutsu repository the
workspaces are jj workspaces, which jj also makes Git worktrees when the
repository is colocated. For a Git repository they are Git worktrees.

## Creating your own workspace

When you need your own checkout of a repository, for a task the user runs in
parallel or to avoid touching their working copy, create it with `rt`:

```sh
cd "$(rt resolve owner/repo)"   # or any directory of the repository
rt workspace add <name>         # prints the path of the new workspace
cd <printed path>
```

Or, from anywhere: `rt workspace add <name> owner/repo`.

This creates `<root>/dev/<host>/<owner>/<repo>/<name>`, registered with jj or
Git, and refreshes the cache so that `rt resolve -w <name>` finds it.

- Do not run `jj workspace add` or `git worktree add` yourself, and do not put
  a checkout in `/tmp`, in a sibling directory such as `<repo>-<name>`, or in
  any directory of your own choosing. `rt clean` treats such workspaces as
  misplaced and moves them, under your feet if you are working in one.
- Pick a short name for the task (`fix-login`, `agent`, `review-42`). It
  becomes the directory name and the jj workspace name, so it cannot be
  `default`, contain `/`, or be `.`/`..`. `rt` refuses a name already in use:
  pick another one, or reuse the existing workspace if it is yours
  (`rt resolve -w <name> owner/repo`).
- Only `dev` repositories have workspaces. For a repository of `archive` or
  `local`, `rt workspace add` fails. Tell the user instead of working around
  it.

In a jj workspace, your working copy is `<name>@` and the user's is
`default@`. The user may rebase or edit commits from their workspace while
you work: if jj reports that your working copy is stale, run
`jj workspace update-stale`. Snapshot your changes often (`jj status` does),
so that nothing exists only on disk when their changes land.

## Removing a workspace

```sh
rt workspace rm <name> [owner/repo]   # asks for confirmation
rt workspace rm --force               # the workspace of the current directory
```

jj or Git forgets the workspace, then its directory is deleted, with any
change not committed in it. Commits made in a jj workspace stay in the
repository; for Git, commits stay on their branch. Only remove a workspace
you created, once its work is committed, or when the user asks. The main
workspace (`default/`) cannot be removed.

## Finding repositories

Always give `rt resolve` a repository: without one it opens an interactive
`fzf` picker, which blocks.

| Command                                | Prints                                                                                                                                         |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `rt resolve <id>`                      | Path of the main workspace. `<id>` is a name, `owner/repo`, `host/owner/repo`, or a fragment of it. Exit code 2 when nothing or several match. |
| `rt resolve -w <name> <id>`            | Path of the workspace `<name>`.                                                                                                                |
| `rt resolve -t archive <id>`           | Restrict to a tree-space (`dev`, `archive`, `local`).                                                                                          |
| `rt resolve-url <url>`                 | Path of the repository with this remote URL.                                                                                                   |
| `rt repo root`                         | Root of the workspace of the current directory.                                                                                                |
| `rt repo remote`                       | Its remote.                                                                                                                                    |
| `rt list [-T dev] [-H host] [-N name]` | Every workspace path, one per line.                                                                                                            |
| `rt tree [-t dev]`                     | The tree, with remotes, VCS and workspace names.                                                                                               |

Add `--color never` when you parse the output.

## Checking state

These only read:

- `rt repo state`: whether the repository of the current directory has
  something to do (unpushed commits, changes, behind its remote...).
- `rt todo list`: the same, for every repository of the tree.
- `rt git status`: a concise `git status`.
- `rt identity show`: the identity (name, email, tokens) the repository should
  use, and how its configuration differs.

`rt todo next` and `rt todo prev` are meant for an interactive shell; do not
use them.

## Getting a repository

- `rt clone <url> [-v jujutsu-git|jujutsu|git]`: clones into its place in the
  tree. Use it instead of `git clone` or `jj git clone`, then `rt resolve` to
  find the path. `-f archive` or `-f dev`
  settles a doubt about the tree-space.
- `rt insert <path>`: moves an existing repository from outside the tree to
  its place.

## Commands to leave to the user

These change many repositories or delete data. Run them only when the user
asks for them, and say what they will do first:

- `rt clean`: moves every misplaced repository and workspace and deletes empty
  directories. It can move the directory you are working in. `rt clean
--dry-run` only reports, and is safe.
- `rt rm <id>`: deletes a repository with all its workspaces.
- `rt fetch`: fetches every repository of the tree (network, slow).
- `rt identity apply`, `rt identity setup-git`, `rt identity login`: change
  the configuration of repositories or of Git, or open a browser.
- `rt pr create`: creates a pull request, seen by others. In a Jujutsu
  repository, use it instead of `gh pr create`, which does not find the current
  branch. Give `--title` and `--body`, as `gh` asks for them otherwise, and start
  with `--dry-run`. It fails when the bookmarks are not pushed: let the user
  push them. Do not give `--yes` without telling the user, as it dissolves and
  creates again a GitHub stack whose branches changed order.
- `rt refresh-cache` (or `-R` on any command) is harmless: use it if `rt`
  does not see a repository that exists.

`rt gh ...` runs `gh` with the token of the identity of the repository.
Prefer it to `gh` in the tree when the user has several GitHub accounts.
