# Finding your repositories

A repository is identified by its name, the path of its remote URL on its
host: `Paluche/repo-tree` for `git@github.com:Paluche/repo-tree.git`. A
repository without remote is identified by its directory in the `local`
tree-space.

## Resolving a repository

`rt resolve [REPO_ID]` prints the path of a repository: the path of its main
workspace for the repositories of the `dev` tree-space. A repository can be
given by its name prefixed by the name of its host (`github/Paluche/repo-tree`),
by its name (`Paluche/repo-tree`), or by the shortest end of its name no other
repository shares (`repo-tree`). Any other identifier is matched fuzzily: `rt`
uses the only repository matching it, with a hint, and lists the candidates
when there are several. Without identifier, `rt` asks for the repository with
[`fzf`](https://github.com/junegunn/fzf).

- `--tree <TREE>` only looks for the repository in the given tree-space.
- `--workspace <NAME>` resolves to another workspace of the repository (see
  [Workspaces](workspaces.md)).

[Aliases](configuration.md#configuring-rt-resolve-command) give shorter names
to the repositories you use the most. The `rcd` shell util goes to the
repository `rt resolve` gives (see [Shell completion and utils](shell.md)).

`rt resolve-url <URL>` prints the path of the repository whose remote is the
given URL.

## Listing the repositories

`rt list` lists the repositories of the repo tree, with their path. Filter
them by host (`-H/--host`), by name (`-N/--name`) or by tree-space
(`-T/--tree`). The filters are glob patterns, and can be given several times
to match any of the values:

```sh
rt list --host github --name 'Paluche/*'  # The repositories of an owner.
rt list --tree archive                    # The archived repositories.
```

`rt tree` shows the repo tree as a tree, see
[Organize your repositories](repo-tree.md). `--tree <TREE>` only shows one
tree-space.

## The current repository

Within a repository:

- `rt repo root` prints the root of the repository, `--parent` the root of the
  repository containing it, for a submodule. The `gtr` shell util goes there.
- `rt repo remote` prints a remote of the repository, asking which one when
  there are several.
- `rt repo prompt` prints the prompt of the repository, see [Prompt](prompt.md).
