# Installation

`rt` is written in Rust. Install it with
[cargo](https://doc.rust-lang.org/cargo/getting-started/installation.html)
from its repository:

```sh
cargo install --locked --git https://github.com/deltamelt/repo-tree
```

or, from a clone of the repository, with
`cargo install --locked --path .`.

`rt` runs the version control systems for most of its operations: install
[`git`](https://git-scm.com/), and [`jj`](https://docs.jj-vcs.dev) to work
with Jujutsu repositories, the default when cloning. The other programs are
optional:

- [`gh`](https://cli.github.com/) for `rt gh`, `rt pr create` and the `gh` shell
  util.
- [`fzf`](https://github.com/junegunn/fzf) to select a repository with `rcd`
  without arguments.
- A [Nerd Font](https://www.nerdfonts.com/) in your terminal, for the symbols
  of the prompt, of `rt tree` and of the default configuration.

## Setting up the repo tree

Tell `rt` where the repo tree is: either set the `root` of the
[configuration](configuration.md), or the `REPO_TREE_DIR` environment variable,
which is used when `root` is not set. Both must be absolute paths.

```toml
# ~/.config/repo-tree/config.toml
root = '/home/user/work'
```

Then:

1. Set up the completion and shell utils of your shell, see
   [Shell completion and utils](shell.md).
2. Clone the repositories with `rt clone` (see
   [Cloning repositories](cloning.md)), and bring the repositories you already
   have into the repo tree with `rt insert <PATH>` (see
   [Organize your repositories](repo-tree.md#bringing-a-repository-in)).
3. If you work with several identities or tokens, configure them, see
   [Identities](identities.md).
