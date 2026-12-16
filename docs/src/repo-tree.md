# Organize your repositories

The repositories are organized in the Repository Tree root directory specified
by the `root` configuration or the `REPO_TREE_DIR` environment variable.

The path where the repositories are stored is computed based on the remote URL
of the repository. The repositories are then organized by host.

We have 3 "tree-spaces":

- `dev/` Contains active repositories.
- `archive/` Contains repositories marked as archived by the forge they a
  stored on.
- `local/` Repositories which has no remote associated and exists only locally.

In the `dev` tree-space, the directory of a repository holds its workspaces:
the main one in `default/`, and the other ones each in a directory named after
the workspace (see [Workspaces](workspaces.md)). The repositories of the
`archive` and `local` tree-spaces have no workspaces, their directory is the
repository itself.

Raw example of output of `rt tree`

```text
/home/user/work
├── dev
│   ├── github
│   │   ├── Paluche/repo-tree
│   │   │   ├── default
│   │   │   │       git@github.com:Paluche/repo-tree.git 󰊢 default@
│   │   │   └── review
│   │   │           git@github.com:Paluche/repo-tree.git 󰊢 review@
│   │   └── jj-vcs/jj/default
│   │           git@github.com:jj-vcs/jj.git
│   ├── gitlab/hpaluche/configort/default
│   │   │   git@gitlab.com:hpaluche/configort.git 󰊢
│   │   ├── home/dot_config/awesome/external_awesome-wm-widgets
│   │   │       c257e22ccbc1536de46e8ae83935d173926fd9ec
│   │   │       https://github.com/streetturtle/awesome-wm-widgets.git
│   │   └── home/dot_config/zsh/external_zsh-syntax-highlighting
│   │           1d85c692615a25fe2293bdd44b34c217d5d2bf04
│   │           https://github.com/zsh-users/zsh-syntax-highlighting.git
│   ├── my-company
│   │   ├── project-Z
│   │   │   ├── system-A
│   │   │   │   ├── sub-system-0/default
│   │   │   │   │       git@my-company.com:project-Z/system-A/sub-system-0.git 󰊢
│   │   │   │   └── sub-system-1/default
│   │   │   │           git@my-company.com:project-Z/system-A/sub-system-1.git 󰊢
│   │   │   └── system-B
│   │   │       ├── sub-system-0/default
│   │   │       │       git@my-company.com:project-Z/system-B/sub-system-0.git 󰊢
│   │   │       └── sub-system-1/default
│   │   │               git@my-company.com:project-Z/system-B/sub-system-1.git 󰊢
│   │   └── ...
│   └── ...
├── archive
│   ├── github
│   │   ├── Paluche/Lawsty
│   │   │         git@github.com:Paluche/Lawsty.git 󰊢
│   │   └── ...
│   └── ...
└── local
    └── ... # Repositories which has no remote configured.
```

On a terminal, `rt tree` shows the tree through your pager (`$PAGER`, `less`
by default), unless `--no-pager` is given.

## Bringing a repository in

`rt clone` clones a repository where it belongs, see
[Cloning repositories](cloning.md). `rt insert <PATH>` moves a repository
existing outside the repo tree where it belongs within it, and follows its
rename if its forge renamed it. Both ask the forge whether the repository is
archived, to put it in the `archive` tree-space. When `rt` cannot tell, on a
host whose forge it cannot ask for instance, `--force-tree dev` or
`--force-tree archive` chooses the tree-space.

## Cleaning the repo tree

`rt clean` moves the repositories of the repo tree which are not where they
belong, with their workspaces, then removes the directories left empty. A
repository is not where it belongs when its remote changed, when its forge
renamed it, archived it or unarchived it, or when the configuration of its host
or of its tree-space changed. Run `rt clean --dry-run` to only print the moves.

## Removing a repository

`rt rm [REPO_ID]` deletes a repository, with all its workspaces, after
confirmation (`--force` removes it without asking). `rt` warns first when the
repository has commits which are not pushed.

## The repositories cache

`rt` keeps the list of the repositories of the repo tree in a cache,
`$XDG_CACHE_HOME/repo-tree/repo-tree.toml` (`~/.cache/repo-tree/repo-tree.toml`
by default), not to search the repo tree on every command. It searches the
repo tree again when a repository of the cache changed, and after the commands
changing the repo tree. A repository created in the repo tree by other means,
with `git clone` for instance, is only found once the cache is refreshed:
`rt refresh-cache`, or `-R/--refresh-cache` on any command.
