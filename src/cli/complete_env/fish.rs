//! Utils of rt for fish.
use std::io::Error;
use std::io::Write;

use indoc::indoc;

use super::RCD_HELP;

/// Quote `value` for fish, as a single word.
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\\', r"\\").replace('\'', r"\'"))
}

/// Generate `rcd`, jumping to the root of a repository given by its
/// identifier, or to the previous repository with `-`, which the prompt
/// keeps track of.
fn generate_rcd(completer: &str, buf: &mut dyn Write) -> Result<(), Error> {
    let help = RCD_HELP
        .iter()
        .map(|line| format!("            {}", quote(line)))
        .collect::<Vec<_>>()
        .join(" \\\n");
    let script = indoc! {r#"
        function _update_repo_root --on-event fish_prompt
            set -e __GIT_REPO
            set -e __JJ_REPO

            if set -l res (rt repo root --print-type 2> /dev/null)
                set -l repo_root $res[1]

                if test -n "$repo_root" && test "$__REPO_ROOT" != "$repo_root"
                    set -gx __PREVIOUS_REPO_ROOT $__REPO_ROOT
                    set -gx __REPO_ROOT $repo_root
                end

                if test "$res[2]" = true
                    set -gx __GIT_REPO 1
                end

                if test "$res[3]" = true
                    set -gx __JJ_REPO 1
                end
            else
                set -e __REPO_ROOT
            end
        end

        function rcd --wraps '__COMPLETER__ resolve' --description 'Go to a repository'
            if contains -- -h $argv || contains -- --help $argv
                printf '%s\n' \
        __HELP__
                return 0
            end

            if test (count $argv) -eq 1 && test "$argv[1]" = -
                if test -z "$__PREVIOUS_REPO_ROOT"
                    echo "No previous repository"
                    return 1
                end
                cd $__PREVIOUS_REPO_ROOT
                return
            end

            set -l p (rt resolve $argv)
            set -l a $status
            if test $a -ne 0
                printf '%s\n' $p
                return $a
            end

            cd $p
        end
    "#}
    .replace("__HELP__", &help)
    .replace("__COMPLETER__", completer);
    writeln!(buf, "{script}\n")
}

/// Generate `repo-clone`, cloning a repository then going to its root.
fn generate_repo_clone(
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        function repo-clone --wraps '__COMPLETER__ clone' --description 'Clone a repository and go to it'
            # Upon success, rt prints the location where the repository has been
            # cloned to.
            set -l output (rt clone $argv)
            or return 1

            if not test -d "$output[-1]"
                echo "`rt clone` did not return new repository location as last line" > /dev/stderr
                return 1
            end
            if not cd $output[-1]
                echo "Unable to go to \"$output[-1]\"" > /dev/stderr
                return 1
            end
        end
    "#}
    .replace("__COMPLETER__", completer);
    writeln!(buf, "{script}\n")
}

/// Generate `gtr`, going to the root of the repository, or to the root of
/// the repository containing a submodule when already at its root.
fn generate_gtr(buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r#"
        function gtr --description 'Go to the root of the repository'
            set -l repo_root (rt repo root --parent)
            if test $status -eq 0 && test "$repo_root" != "$PWD"
                if not cd $repo_root
                    echo "Unable to go to \"$repo_root\"" > /dev/stderr
                    return 1
                end
            else
                echo "Nowhere to go" > /dev/stderr
                return 1
            end
        end
    "#};
    writeln!(buf, "{script}\n")
}

/// Generate `gs`, running `rt git status`.
fn generate_gs(completer: &str, buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r"
        function gs --wraps '__COMPLETER__ git status' --description 'rt git status'
            rt git status $argv
        end
    "}
    .replace("__COMPLETER__", completer);
    writeln!(buf, "{script}\n")
}

/// Generate `todo`, running `rt todo`, and going to the next or previous
/// repository with something to do with `todo next` or `todo previous`.
fn generate_todo(completer: &str, buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r#"
        function todo --wraps '__COMPLETER__ todo' --description 'rt todo, going to the repository'
            if string match -q -- '*-h*' $argv || string match -q -- '*--help*' $argv || contains -- list $argv
                rt todo $argv
                return
            end

            set -l repo_path (rt todo $argv)
            or return 1

            if test -z "$repo_path"
                echo "Nothing to do"
                return 0
            end
            if not cd $repo_path
                echo "Unable to go to \"$repo_path\"" > /dev/stderr
                return 1
            end
        end
    "#}
    .replace("__COMPLETER__", completer);
    writeln!(buf, "{script}\n")
}

/// Generate `gh`, running the GitHub CLI through `rt gh` so that it uses
/// the API token of the identity of the repository, completed as `gh`.
fn generate_gh(buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r"
        function gh --wraps gh --description 'gh with the token of the repository'
            rt gh $argv
        end
    "};
    writeln!(buf, "{script}\n")
}

/// Generate the utils for fish. They are completed as the `rt` commands
/// they run, through `--wraps`.
pub fn complete_utils(
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    generate_rcd(completer, buf)?;
    generate_repo_clone(completer, buf)?;
    generate_gtr(buf)?;
    generate_gs(completer, buf)?;
    generate_todo(completer, buf)?;
    generate_gh(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote(r"it's a \"), r"'it\'s a \\'");
    }
}
