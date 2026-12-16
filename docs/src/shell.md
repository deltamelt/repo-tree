# Shell completion and utils

We are using [`clap_complete`](https://docs.rs/clap_complete/latest/clap_complete/index.html)
with the unstable feature for dynamic completion.

The completion will also generate some shell utils with their autocompletion:

- `rcd`: Jumping from one repository to another by referencing the repository
  name. Build on top of `rt resolve` command, use it as `rcd [REPO_ID]`.
  `REPO_ID` could either be:
  - Not specified, and if `fzf` is installed ask for the user to select the
    repository through `fzf` interface.
  - A valid repository identifier.
  - The value `-` which will let you go to the previous repository you were
    into if there is one. For that feature to work in zsh you need to enable
    the `precmd_functions`; in bash, the utils add themselves to
    `PROMPT_COMMAND`, in fish to the `fish_prompt` event.
- `gtr`: Go To repository Root. This function allow you to jump to the root of
  the current repository. If you are in a submodule, and already at the root
  it will jump to the root of the repository containing the submodule.
- `repo-clone`: Clone a repository then `cd` to its root
- `gh`: Run the [GitHub CLI](https://cli.github.com/) through `rt gh`, with the
  API token of the identity of the repository. `command gh` runs it directly.

To obtain the completion and utils, configure your shell based on the following
command lines:

Zsh

```bash
echo "source <(COMPLETE=zsh rt)" >> ~/.zshrc
```

Bash

```bash
echo "source <(COMPLETE=bash rt)" >> ~/.bashrc
```

Fish

```bash
echo "COMPLETE=fish rt | source" >> ~/.config/fish/config.fish
```

> [!NOTE]
> For the following shells, the utils are not generated yet.

Elvish

```bash
echo "eval (E:COMPLETE=elvish rt | slurp)" >> ~/.elvish/rc.elv
```

Powershell

```bash
$env:COMPLETE = "powershell"
echo "rt | Out-String | Invoke-Expression" >> $PROFILE
Remove-Item Env:\COMPLETE
```

To disable completions, you can set `COMPLETE=` or `COMPLETE=0`

## Having a cron to periodically fetch all your repositories

The script [rt_fetch_notify.sh](https://github.com/deltamelt/repo-tree/blob/main/scripts/rt_fetch_notify.sh), will call
`rt fetch` to have all your repositories fetched. Then `rt todo list` to indicate
your repositories state.

Information are showed to the user using desktop notification (`notify-send`).

Install the script where you want (for instance
`~/.local/tools/rt_fetch_notify.sh`) make it executable, then use `crontab -e`
to have the script executed once in a while.
