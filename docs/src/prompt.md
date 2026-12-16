# Prompt

You can customize the prompt produce by `rt repo prompt`, you already
encountered some of those customization through the host representations or
`repr`.

The prompt has the following fields:

- `vcs` representation: Which version control system, is available for the
  current repository.
- Repository remote representation. Representation for the remote host of the
  repository. Corresponding to the configuration `host.'<URL>'.repr` of the
  remote host `URL` associated to the repository.
- Full repository ID / name.
- If the repository is a Git repository:
  - Ongoing Git operations, if any. Display when you are in a middle of an
    operation such as `rebase`, `am`, `cherry-pick`, `bisect`, `merge` or
    `revert`. This happens when Git asks you to resolve a conflict. You should
    only resolve the conflict, then execute `git <operation> --continue`.
  - If the repository is not collocated with `jj`:
    - List of branches which your `HEAD` is currently at.
    - List of tags which your `HEAD` is currently at.
    - Upstream information. If you are at a branch which has an upstream, what
      is your state relative to that upstream. Do need to push / pull? Did you
      diverged? Has the upstream branch been deleted? Otherwise show a
      representation telling you that you are detached from any branch, or that
      there is no upstream set yet.
    - stage / unstaged status.
  - Status of the repository's submodules.
  - Status of the repository's stash. Show a flag if you have pending stashes.
- If the repository is a Jujutsu repository:
  - List of bookmarks, from the following categories. Each bookmark will be
    suffixed a `*` if there are some changes to that bookmark that must be
    pushed to the remote.
    - Bookmarks set the `parent` of the current commit you are editing (`@-` in
      revset language).
    - Bookmarks set on the `current` commit you are editing (`@` in revset
      language).
    - Bookmarks on which you have an impact on by editing the current commit,
      said otherwise, the bookmarks set on any of the `descendants` commits of
      the current one (`@::` in revset language).
  - List of `deleted` bookmarks. Those are bookmarks which you just deleted the
    local one and then they are pending on an action, either you push and then
    delete the branch on the remote to, or you forget about this deleted
    bookmark.
  - List of tags, from the same `parent`, `current` and `descendants`
    categories as the bookmarks. Local tags, tags tracking a remote one
    (suffixed with a `*` when they differ) and remote only tags are colored
    differently.
  - List of `deleted` tags, pending to be pushed or forgotten, as for the
    bookmarks.
  - Show if there is any commits with conflicts to resolve.

Each of this fields are display in the order as listed above, if there is
nothing to show for a field, nothing is shown. We limit the output length for
the branches and tags too avoid too noisy prompt, there is already a lot of
information potentially displayed.

The prompt output starts with a `prefix`, and each fields are separated from
the previous one by a `separator`.

Here are the following configurations available and their default value.

```toml
[prompt]
prefix = { text = '┣━┫', color = 'cyan' }
separator = { text = '|', color = 'cyan' }

# Configure representation for the different version control systems supported.
[prompt.vcs]
git = { text = "󰊢" , color = 166 }
jj = { text = "" , color = "blue" }

# Configure Git prompt output.
[prompt.git]
ongoing_operations = { prefix = "⛏", separator = "🞍", color = "red" }
branches = { prefix = "󰫍", separator = "🞍", color = "blue" }
tags = { prefix = "", separator = "🞍", color = "yellow" }
upstream = {
  gone = "",
  up_to_date = "",
  ahead = "",
  behind = "",
  diverged = "",
  local = "",
  detached = "",
  color = 208
}
stash = { text = "", color = "white" }

# Configure Jujutsu prompt output.
[prompt.jj.bookmark]
parent = { prefix = "󰫍", separator = "🞍", color = "yellow" }
current = { prefix = "󰫍", separator = "🞍", color = "bright blue" }
descendants = { prefix = "󰫎", separator = "🞍", color = "bright blue" }
deleted = { prefix = "󰠙", separator = "🞍", color = 166 }

[prompt.jj.tag]
local = "bright yellow"
tracked = "yellow"
untracked = { name = "yellow", remote = 94 }
parent = { prefix = "", separator = "🞍", color = "yellow" }
current = { prefix = "", separator = "🞍", color = "bright blue" }
descendants = { prefix = "", separator = "🞍", color = "bright blue" }
deleted = { prefix = "󱈠", separator = "🞍", color = 166 }

[prompt.jj]
conflict = { text = "󰝧", color = "bright red" }
```
