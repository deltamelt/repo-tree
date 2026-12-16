# Archiving a repository

`rt archive [REPO]` archives the repository, the current one by default, on its
forge, then moves it to the `archive` tree-space; `rt unarchive` unarchives it
and moves it back to `dev`. The forge is changed first, after confirmation
(`--yes` skips it): `rt clean` follows the forge, so a repository it refused to
archive is not moved. `--local` only moves the repository, `--dry-run` prints
what would be done. On a host whose forge `rt` cannot ask, the repository is
only moved. An archived repository keeps only its main workspace: remove the
other ones first, `rt archive` refuses before changing the forge.
