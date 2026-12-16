# Keeping repositories up to date

## Fetching

`rt fetch` fetches all the repositories of the repo tree, and their
submodules, then prints how many were fetched. `--quiet` only prints that
summary.

## Finding what to do

`rt todo list` lists the repositories where you have something to do:

- `unpushed commits`: commits with changes which are on no remote bookmark or
  tag.
- `needs restack`: commits which are not on top of an immutable commit, to
  rebase.
- `has conflicts`: commits with conflicts to resolve.

It ends with a summary of the repositories to do, OK, whose state is not
available, and skipped. `--verbose` also lists the repositories with nothing
to do. Only the Jujutsu repositories have a state: the Git repositories are not
available. The repositories without remote are skipped, as are the ones of
[`command.todo.ignore`](configuration.md#configuring-rt-todo-command).

`rt todo next` and `rt todo prev` print the path of the next and the previous
repository with something to do, from the current one. The `todo` shell util
goes there (see [Shell completion and utils](shell.md)). The three commands
take the same `--host`, `--name` and `--tree` filters as `rt list` (see
[Finding your repositories](finding.md#listing-the-repositories)).

`rt repo state` prints the state of the current repository.

## Git status

`rt git status` is a concise `git status` of the current Git repository: its
commit, branch and upstream, the number of pending stashes, then one line per
changed file with its staged and unstaged status, and the same for each
submodule. The paths are relative to the current directory,
`--no-relative-path` makes them relative to the root of the repository. The
`gs` shell util runs it.

```text
┊ a17111c34d5a2705e9dd5ab8eee03c143104fde6 -> main 1  0  origin/main
┊ 1 stash pending
┊ RM      README -> RENAMED
┊ A       dir/staged file
┊  M S M  sub
┊         ┊ a8bb40a5f4f4405bd654e2985f40ab7a9609484d -> main 0  0  origin/main
┊         ┊  M      sub/README
┊ ?? ???? untracked
```

Its symbols and colors are set in `[command.git_status]`, see the
[default configuration](default-configuration.md).

## Fetching periodically

The script
[rt_fetch_notify.sh](https://github.com/deltamelt/repo-tree/blob/main/scripts/rt_fetch_notify.sh),
will call `rt fetch` to have all your repositories fetched. Then
`rt todo list` to indicate your repositories state.

Information are showed to the user using desktop notification (`notify-send`).

Install the script where you want (for instance
`~/.local/tools/rt_fetch_notify.sh`) make it executable, then use `crontab -e`
to have the script executed once in a while.
