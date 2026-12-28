# Pull requests

`gh pr create` does not find the current branch in a Jujutsu repository, where
there is none. `rt pr create [REVSET]` creates the GitHub pull request of a
bookmark, by default the closest one to the working copy:

```sh
jj git push --bookmark feature
rt pr create --title "Add the feature" --draft
```

[`gh`](https://cli.github.com/) creates it, asking for what is missing, with the
API token of the [identity](identities.md#github-cli) of the repository. The
usual options of `gh pr create` are available, and the arguments after `--` are
given to it as they are.

The pull request is created in the repository of the remote of `trunk()`
(`--repo` selects another one), and based on the branch of `trunk()` (`--base`
selects another one). Creating the pull request of a fork in its parent
repository is not supported, use `gh` for it:
`rt gh pr create --repo PARENT/REPO --head OWNER:BOOKMARK`.

`rt` never pushes. It fetches, then fails with the command to run when a bookmark
is not on the remote as it is locally.

## Stacked pull requests

When there are other bookmarks between `trunk()` and the bookmark, their pull
requests are stacked: each one is based on the previous one, and they are grouped
in a GitHub stack. Each run creates one pull request at most, the one of the
bookmark given, so create them from the bottom of the stack:

```sh
rt pr create first    # Based on main.
rt pr create second   # Based on first, creates the stack.
rt pr create third    # Based on second, added to the stack.
```

GitHub only adds pull requests on top of a stack. When you inserted or reordered
bookmarks, `rt pr create` asks to dissolve the stack, changes the base of the
pull requests, and creates the stack again. `--yes` skips the confirmation.

`--dry-run` prints what would be changed on GitHub without doing it, and `--open`
marks the pull requests of the stack as ready for review.

## In a Git repository

`rt pr create` is only for Jujutsu repositories. In a Git one, use
`rt gh pr create`.
