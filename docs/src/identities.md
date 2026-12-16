# Identities

`rt` can manage the identity you use in each repository: the name and email
authoring the commits and how the commits are signed. You define a `default`
identity, used in all the repositories, and other identities overriding part
of it in some repositories. When no identity is configured, `rt` leaves the
identity of your repositories alone.

```toml
[identities.default] # Mandatory as soon as one identity is defined.
name = 'Your Name'
email = 'you@personal.org'
signing = { backend = 'gpg', key = '26B104C8AD4182E5', on = 'push' }

[identities.work] # Only the fields to override.
email = 'you@company.com'
scopes = [
  { host = 'github.com', path = 'company/' }, # All the company repositories.
  { host = 'gitlab.company.com' },            # The whole host.
]

[identities.legacy]
signing = 'none'
scopes = [{ host = 'github.com', path = 'company/legacy' }] # One repository.
```

- `scopes`: the repositories an identity applies to. `host` is the host of the
  remote URL. `path` is optional: ending with `/` it matches all the
  repositories whose name starts with it, otherwise only the repository with
  exactly that name. The `default` identity has no scopes, and a scope can only
  be used by one identity.
- `name`, `email`: the author of the commits. The `default` identity must
  define both.
- `signing`: one of
  - the signing `backend` (`'gpg'`, `'ssh'` or `'gpgsm'`), the `key` to sign
    with and when to sign: `on = 'commit'` (default) or `on = 'push'`. Only
    Jujutsu can sign on push, Git signs at commit time.
  - `'none'` not to sign the commits, whatever your user configuration says.
    This is the default when no identity of the repository defines `signing`.
  - `'user'` to sign as your Jujutsu and Git user configuration says: the
    repository gets no signing configuration of its own.

The identity of a repository starts from the `default` identity. The identities
whose scopes match the repository are then applied from the least to the most
specific scope: host, then directory (longest last), then repository. Here a
repository in `github.com/company/legacy` is authored by
`Your Name <you@company.com>` and its commits are not signed.

`rt identity show` displays the identity of the current repository, the
identities it is made of and how the repository configuration differs from it.
`rt identity apply` writes the identity in the configuration of the repository
(`--all` for all the repositories of the repo tree, `--dry-run` to only print
the changes): `user.name`, `user.email` and the signing configuration of
Jujutsu, and of Git for Git and colocated repositories. Only the configuration of the repository itself is written, so
your user configuration stays the fallback for the repositories outside the repo
tree.

`rt clone` sets the identity of the repositories it clones, and refreshing the
repositories cache (`rt refresh-cache`, `rt insert`, ...) sets it in the
repositories whose configuration differs, with a hint listing the changes. When
you edit the configuration file, the next `rt` command using the repositories
cache (`rcd`, `rt list`, ...) sets the new identities.

## Tokens and secrets

Identities also tell which tokens to use, per host: `git` to fetch and push over
HTTPS, `api` to access the forge API. The configuration only holds identifiers;
the tokens are in `secrets.toml`, next to `config.toml`, which should only be
readable by you (`chmod 600`, `rt` warns otherwise). A token is only ever used
for its host.

```toml
# config.toml
[identities.default]
tokens.'github.com' = { git = 'github-personal', api = 'github-personal' }

[identities.work]
tokens.'github.com' = { git = 'github-work' } # Still the personal API token.
```

```toml
# secrets.toml
[github-personal]
token = 'github_pat_...'

[github-work]
username = 'you-at-company' # Optional for GitHub, GitLab and Bitbucket.
token = 'github_pat_...'
```

`rt credential` is a Git credential helper giving Git these tokens. To have Git
use it, run `rt identity setup-git` (`--dry-run` to only print what it does).
For each host with a Git token, it writes in your global Git configuration:

```gitconfig
[credential "https://github.com"]
	helper =
	helper = !rt credential
	useHttpPath = true
```

The empty `helper` drops the other credential helpers for that host, so that
only `rt` answers. `useHttpPath` makes Git give the path of the repository to
`rt`, which then knows the identity to use, clones included. This also applies
to Jujutsu, which runs Git to fetch and push. `rt` must be in the `PATH` of the
programs running Git.

When the host rejects a token, Git tells `rt credential`, which prints the
token at fault. For a token of `rt identity login`, it also tells how to log in
again, and where to ask an organization restricting the access of OAuth apps to
approve `rt`.

Gists are cloned from `gist.github.com`, with the `github.com` tokens of the
identity of GitHub itself, as gist paths do not tell their owner.
`rt identity setup-git` writes the same section for `https://gist.github.com`
when `github.com` has a Git token.

## Logging in to GitHub

Instead of creating a token by hand, `rt identity login <name>` logs in to
GitHub in the browser: open the page it prints and enter the code it gives.
The token is stored under `<name>` in `$XDG_STATE_HOME/repo-tree/tokens.toml`
(`~/.local/state/repo-tree/tokens.toml` by default), a file `rt` owns and only
you can read. Identities use it like a token of `secrets.toml`, which cannot
have a token of the same name:

```toml
# config.toml
[identities.default]
tokens.'github.com' = { git = 'github-login', api = 'github-login' }
```

The token expires after 8 hours. When it expired, `rt credential` and `rt gh`
renew it before using it, with a refresh token valid 6 months; once that one
expired too, they ask you to log in again. The token is only valid for the host
it was obtained from. `--host` logs in to
a GitHub Enterprise host, whose OAuth app is set in the configuration (create
one with the device flow enabled):

```toml
[host.'github.example.com']
name = 'work'
forge = 'GitHub'
oauth_client_id = 'Ov23li...'
```

`oauth_client_id` can also be the client ID of a GitHub App (`Iv...`), with
the device flow enabled. Its tokens get the permissions of the app instead of
scopes, and only reach the organizations and repositories where the app is
installed, rather than those which approved the OAuth app.

## Logging in to GitLab

`rt identity login <name> --host gitlab.com` logs in to GitLab the same way,
with the rt OAuth application of gitlab.com. A self-managed GitLab instance
needs an OAuth application of yours: create it in the GitLab preferences
(_Applications_), not confidential, with the scopes `api`, `read_repository`
and `write_repository`, and set its ID in the configuration of the host:

```toml
[host.'gitlab.example.com']
name = 'work'
forge = 'GitLab'
oauth_client_id = '<application ID>'
```

The token expires after 2 hours and is renewed when used, its refresh token does
not expire. Forgejo forges cannot be logged in to: use a token created by hand
in `secrets.toml`.

## GitHub CLI

`rt gh` runs [`gh`](https://cli.github.com/) with the `api` token of the
identity of the repository it works on, given through `GH_TOKEN` (or
`GH_ENTERPRISE_TOKEN` and `GH_HOST` for other hosts), so that you do not need
`gh auth login`. The repository is the one given with `-R/--repo`, or the
repository of the current directory, or the default identity for `github.com`.
All the arguments go to `gh` as they are. Without any identity configured, `gh`
runs as it is, and `command gh` always runs it with its own accounts.
