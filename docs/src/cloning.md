# Cloning repositories

## Searching the forge

Without the URL of a repository, `rt clone` searches the forge for the
repository to clone. Type the query and press Enter to search: the search runs
until its results are listed, Esc stops it. An empty query lists your
repositories. The argument, if any, is searched at once:

```sh
rt clone                           # Type the query to search
rt clone 'repo-tree user:Paluche'  # GitHub search syntax
rt clone --host github.com tree
```

Select the repository to clone among the results with the arrows, and press
Enter to clone it. Typing edits the query again, Esc leaves without cloning.

The search starts on the forge given with `--host`, otherwise on the host most
of your repositories come from. Tab switches to the next
host whose forge `rt` can search: GitHub, GitLab and Forgejo forges (such as
Codeberg), with the API token
of the identity of the host (see
[Identities](identities.md)). On GitLab, a query
`group/term` searches `term` within the group and its subgroups. The repository is cloned
over HTTPS when the identity has a Git token for the host, over SSH otherwise.

## Cloning a fork

When the forge tells the repository cloned is a fork, `rt clone` adds the
repository it is a fork of as a remote named after its owner, and fetches it:
`origin` is the fork, `upstream` the original repository when it belongs to
`upstream`. On GitLab, the remote is named after the direct group of the
original project. Its URL has the form of the one of the fork, SSH or HTTPS.
GitHub, GitLab and Forgejo forges tell the forks.
