# Repo-tree: Repositories Manager

This repository provides a series of tool to organize the repositories you
clone within a single executable `rt`.

The repositories are stored at a path computed from their remote URL, in the
directory of their host, within three tree-spaces: `dev/` for the active
repositories, `archive/` for the ones archived on their forge, and `local/` for
the ones without a remote.

Main features:

- Keep the Repo Tree organized:
  - [x] Clone a repository directly at the correct location
        (`rt clone`).
  - [x] Repository resolution, from a name to an actual location
        (`rt resolve`).
  - [x] Check and re-organize the Repo Tree (`rt clean`).
  - [x] Archive a repository on its forge and in the Repo Tree (`rt archive`,
        `rt unarchive`).
- [x] Able to list all repositories within your configured directory (`rt
list`).
- Offer a way to interact globally with different types of repositories.
  - [x] [`git`](https://git-scm.com/) (`󰊢`)
  - [x] [`jujutsu`](https://docs.jj-vcs.dev) (``) (with `git` backend)
  - [ ] [`mercurial`](https://www.mercurial-scm.org/) (``)
  - [ ] [`subversion`](https://subversion.apache.org/) (``)
- Local interaction with the current repository, no matter its type:
  - [x] Get the root of the current repository (`rt repo root`).
  - [x] Generate a prompt (`rt repo prompt`). _Still some work todo_.
- [ ] Manage all submodule as `jj` workspaces. Reduce risk of desynchronization
      from one repository and the copies as submodules.
- [x] Several workspaces of a repository, Jujutsu workspaces or Git worktrees
      (`rt workspace`).
- [x] Create the GitHub pull requests, stacked or not, of a Jujutsu repository
      (`rt pr create`).
- [x] Fetch all your repositories (`rt fetch`)
- [x] Get a status of your repositories. The main idea is to find out if there
      is user required action to be done on some repositories to keep them
      updated (`rt todo`)

## Installation

```sh
cargo install --locked --git https://github.com/deltamelt/repo-tree
```

Then set up the repo tree and your shell, as the documentation tells.

## Documentation

The documentation is at <https://deltamelt.github.io/repo-tree/>, published from
[`docs/`](docs/src/SUMMARY.md). It is an
[mdBook](https://rust-lang.github.io/mdBook/): run `mise run docs` to read your
local version in your browser, rebuilt as you edit it.

## Development

Tools are managed with [mise](https://mise.jdx.dev). To have `jj fix` apply
the same formatters as CI, configure the repository once with:

```bash
mise run setup-jj-fix
```

TOML files are also linted in CI, run the same check with `taplo check`.

The tests of the shell utils run bash and fish: fish is installed by mise, run
the tests where mise is activated, or with `mise exec -- cargo test`.
