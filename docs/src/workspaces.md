# Workspaces

A repository of the `dev` tree-space can have several workspaces: Jujutsu
workspaces, or Git worktrees for the Git repositories. They are all in the
directory of the repository, the main one in `default/`:

```text
dev/github/owner/repo/default   # Main workspace.
dev/github/owner/repo/feature   # Workspace "feature".
```

- `rt workspace add <NAME> [REPO]` creates the workspace `NAME`, of the
  repository of the current directory or of `REPO`, and prints its path.
- `rt workspace rm [NAME [REPO]]` removes the workspace `NAME`, or the
  workspace of the current directory: the version control system forgets it,
  then its directory is deleted. The main workspace cannot be removed.
- `rt resolve` resolves to the main workspace of a repository, and
  `rt resolve --workspace <NAME>` to another one.

`rt clean` moves the workspaces where they belong, keeping them linked to their
repository for both Jujutsu and Git. Workspaces outside of the repo tree are
left where they are. A repository of the `archive` tree-space cannot have
workspaces: remove them for `rt clean` to archive the repository.
