# Configuration

You can configure `rt` by editing the TOML configuration file. The file
will be searched at `${XDG_CONFIG_HOME}/repo-tree/config.toml` if the
environment variable `XDG_CONFIG_HOME` is set,
`${HOME}/.config/repo-tree/config.toml` otherwise.

Every setting is optional but the root of the repo tree, which can also be
given by the `REPO_TREE_DIR` environment variable:

```toml
root = '/home/user/work' # Absolute path of the repo tree.
```

This page describes the settings. The
[default configuration](default-configuration.md) lists all of them with their
default value.

## Color configuration

On the following configuration, some fields are colored text (`local.repr` for
instance). You specify the `text` and the `color` to color the text with.
You have several option to specify the color to use.

- `string`: The valid values being: `"black"` `"red"`, `"green"`, `"yellow"`,
  `"blue"`, `"magenta"`, `"purple"` (equivalent to `"magenta"`), `"cyan"`,
  `"white"`, `"bright black"`, `"bright red"`, `"bright green"`,
  `"bright yellow"`, `"bright blue"`, `"bright magenta"`, `"bright cyan"`,
  `"bright white"`.
- `int`: Value between 0 and 255 included, corresponding to the
  [ANSI color](https://en.wikipedia.org/wiki/ANSI_escape_code#8-bit) associated
  with that number.
- `[int, int, int]`: Corresponding to the three color components, respectively
  red, green and blue, of the color you want. Each component value being
  between 0 and 255 included.

## Tree categories

The configuration allows you to configure the tree categories. Those categories
corresponds to directories into which the repositories are stored and they
categorize them. We currently have two type of categories:

- The tree-spaces directories
- The host directories

The configuration for tree categories will always include the following keys:

```toml
name = '<NAME>'  # Pretty name for the category.
dir_name = '<DIR_NAME>'  # Name of the directory storing the categorized
                         # repositories. Optional, defaults to the value set
                         # to 'name'.
repr = {
  text = '<REPR>', # Host representation used in the prompt. Optional, defaults
                   # to the value set to 'name'.
  color = <COLOR>  # Color to use to colorize the 'repr.text' value. Optional,
                   # defaults to no color. See Color Configuration chapter
                   # above.
}
```

In the following configuration examples, when we use `<CATEGORY_KEYS>` you can
consider that you have the key describe above, this is done to avoid copy paste.

> [!NOTE]
> A tree-space configuration only overrides the keys it sets, the other ones
> keep their default value: `[tree.archive]` with only `dir_name` keeps the
> default `name` and `repr`. A host configuration replaces the whole default
> configuration of the host (see [Configuring known hosts](#configuring-known-hosts)).

## Configuring tree-spaces

### Dev

For default tree-space for the repositories which have a remote configured.

```toml
[tree.dev]  # Optional, see default configuration below.
<CATEGORY_KEYS>
```

The default configuration for the dev tree-space is the following:

```toml
[tree.dev]
name = 'dev'
repr = { text = '', color = 'blue' }
```

### Local

The tree-space where the repositories, which has no remote configured (therefore
exists only locally), are stored.

```toml
[tree.local]  # Optional, see default configuration below.
<CATEGORY_KEYS>
```

The default configuration for the local tree-space is the following:

```toml
[tree.local]
name = 'local'
repr = { text = '󰋊', color = 'white' }
```

### Archive

The tree-space where the repositories archived on their forge are stored.

```toml
[tree.archive]  # Optional, see default configuration below.
<CATEGORY_KEYS>
```

The default configuration for the archive tree-space is the following:

```toml
[tree.archive]
name = 'archive'
repr = { text = '󰀼', color = 'yellow' }
```

## Configuring known hosts

In order to know how to organize the repositories, `rt` needs to know how. The
repositories are organized based on their remotes, for each remote host (e.g.
`github.com`) we need to know which directory name to use (e.g. `github`),
where all the associated repositories will be stored in.

```toml
[host."<URL>"]
<CATEGORY_KEYS>
forge = '<FORGE>'  # Forge of the host: 'GitHub', 'GitLab', 'Forgejo' or
                   # 'Bitbucket'. Optional, rt cannot ask the forge of the
                   # host without it.
oauth_client_id = '<ID>'  # OAuth application to log in with. Optional, see
                          # Identities.
```

`rt` asks the API of GitHub, GitLab and Forgejo forges to search the
repositories to clone, to know whether a repository is archived or renamed, and
to archive it. For Bitbucket, the forge only tells which username to give Git
along with a token. `oauth_client_id` is described in
[Identities](identities.md#logging-in-to-github).

The default configuration for the hosts is the following:

```toml
[host."github.com"]
name = 'github'
forge = 'GitHub'
repr = { text = '', color = 'white' }

[host."gitlab.com"]
name = 'gitlab'
forge = 'GitLab'
repr = { text = '󰮠', color = 166 } # Orange

[host."git.kernel.org"]
name = 'kernel'
repr = { text = '', color = 'white' }

[host."bitbucket.org"]
name = 'bitbucket'
forge = 'Bitbucket'
repr = { text = '', color = 'blue' }

[host."codeberg.org"]
name = 'codeberg'
forge = 'Forgejo'
repr = { text = '',  color = 'blue' }
```

The special `repr` characters comes from the
[NerdFonts](https://www.nerdfonts.com/) extra characters.

> [!NOTE]
> You can override these configuration. If you are doing so, you need to
> redefine the whole host, you cannot override specific elements.

## Configuring management of unknown remote

A remote is considered unknown if you did not provide the associated
configuration for the host remote URL.

```toml
[unknown_host.repr]
text = '<REPR>' # Representation used in the prompt for unknown hosts.
color = <COLOR>  # Color to use to colorize the 'repr.text' value. Optional,
                 # defaults to no color. See Color Configuration chapter above.
```

The default configuration for the unknown hosts is the following:

```toml
[unknown_host.repr]
text = ''
color = 'red'
```

## Configuring repositories to ignore

You can allow some repositories to live outside the repo tree in specific
locations. Repositories within the repo tree cannot be ignored: `rt` warns
about the patterns which can only match within it. To have several copies of
a repository in the repo tree, add workspaces to it instead (see
[Workspaces](workspaces.md)).

To configure how to ignore repositories, specify a list of glob matching
patterns which would match repository location to ignore.

By default the list is the following:

```toml
[repository]
ignore = [
  '/tmp/**',   # Ignore any repository cloned in /tmp.
  '**/.*/**',  # Ignore any repository cloned within a hidden directory.
]
```

You can either override this list, or extend it by using the
`repository.extend_ignore` configuration.

At the moment "ignoring" means that no error message will be displayed when
executing a command for an ignored repository outside the repo tree.

## Configuring `rt resolve` command

Configure repository ID aliases for repository resolution.

```toml
[command.resolve.aliases]
'<alias_name>' = 'full/repository/id'
```

For instance the following configuration will allow you to do `rt resolve rt`
instead of `rt resolve repo-tree`.

```toml
[command.resolve.aliases]
rt = 'Paluche/repo-tree'
```

These aliases would obviously applies for utils using `rt resolve` such as
`rcd`.

## Configuring `rt clone` command

Configuring the default version control system to use to clone the repositories
using `rt clone`.

```toml
[command.clone]
default_vcs = 'jujutsu-git' # 'jujutsu', 'git' or 'jujutsu-git' (default)
```

## Configuring `rt todo` command

Configuring repositories to be ignored by the `rt todo` command.

```toml
[command.todo]
ignore = [  # List of repositories to ignore.
  'full/repository/id',
]
```

## Configuring `rt git status` command

The symbols and colors of `rt git status` are set in `[command.git_status]`,
see the [default configuration](default-configuration.md).

## Configuring the messages

The prefixes of the hints, warnings and errors `rt` prints.

```toml
[ui]
hint = { text = 'Hint', color = 'cyan' }
warning = { text = 'Warning', color = 166 }
error = { text = 'Error', color = 'red' }
```
