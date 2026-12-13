//! Utils of rt for bash.
use std::io::Error;
use std::io::Write;

use indoc::indoc;

use super::RCD_HELP;

/// Quote `value` for bash, as a single word.
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Generate the completion of the function `name`, completing as `rt` with
/// `args` first.
fn generate_sub_completer(
    name: &str,
    var: &str,
    completer: &str,
    args: &[&str],
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        ___FUNCTION__()
        {
            local IFS=$'\013'
            local _CLAP_COMPLETE_INDEX=$((COMP_CWORD + __ARGS_NB__))
            local _CLAP_COMPLETE_COMP_TYPE=${COMP_TYPE}
            local _CLAP_COMPLETE_SPACE=true
            if compopt +o nospace 2> /dev/null
            then
                _CLAP_COMPLETE_SPACE=false
            fi
            local words=(__COMPLETER____ARGS__ "${COMP_WORDS[@]:1}")
            words[_CLAP_COMPLETE_INDEX]="$2"
            COMPREPLY=($(
                _CLAP_IFS="$IFS" \
                _CLAP_COMPLETE_INDEX="$_CLAP_COMPLETE_INDEX" \
                _CLAP_COMPLETE_COMP_TYPE="$_CLAP_COMPLETE_COMP_TYPE" \
                _CLAP_COMPLETE_SPACE="$_CLAP_COMPLETE_SPACE" \
                __VAR__="bash" \
                __COMPLETER__ -- "${words[@]}" 2> /dev/null
            ))
            if [[ $? != 0 ]]
            then
                unset COMPREPLY
            elif [[ $_CLAP_COMPLETE_SPACE == false ]] && [[ "${COMPREPLY-}" =~ [=/:]$ ]]
            then
                compopt -o nospace
            fi
        }
        complete -o nospace -o bashdefault -o nosort -F ___FUNCTION__ __NAME__"#
    }
    .replace("__FUNCTION__", &format!("rt_complete_{}", name.replace('-', "_")))
    .replace("__NAME__", name)
    .replace("__COMPLETER__", completer)
    .replace("__VAR__", var)
    .replace(
        "__ARGS__",
        &args
            .iter()
            .map(|arg| quote(arg))
            .fold(String::new(), |words, arg| words + " " + &arg),
    )
    .replace("__ARGS_NB__", &args.len().to_string());
    writeln!(buf, "{script}\n")
}

/// Generate `rcd`, jumping to the root of a repository given by its
/// identifier, or to the previous repository with `-`, which the prompt
/// keeps track of.
fn generate_rcd(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let help = RCD_HELP
        .iter()
        .map(|line| format!("            {}", quote(line)))
        .collect::<Vec<_>>()
        .join(" \\\n");
    let script = indoc! {r#"
        function _update_repo_root()
        {
            unset __GIT_REPO
            unset __JJ_REPO

            local res repo_root git_repo jj_repo
            if res=$(rt repo root --print-type 2> /dev/null)
            then
                {
                    read -r repo_root
                    read -r git_repo
                    read -r jj_repo
                } <<< "${res}"

                if [ -n "${repo_root}" ] && [ "${__REPO_ROOT}" != "${repo_root}" ]
                then
                    export __PREVIOUS_REPO_ROOT=${__REPO_ROOT}
                    export __REPO_ROOT=${repo_root}
                fi

                if [ "${git_repo}" = "true" ]
                then
                    export __GIT_REPO=1
                fi

                if [ "${jj_repo}" = "true" ]
                then
                    export __JJ_REPO=1
                fi
            else
                unset __REPO_ROOT
            fi
        }

        # Keep the commands of the prompt, whether a string or an array.
        case ";${PROMPT_COMMAND[*]};" in
            *";_update_repo_root;"*)
                ;;
            *)
                if [[ "$(declare -p PROMPT_COMMAND 2> /dev/null)" == "declare -a"* ]]
                then
                    PROMPT_COMMAND+=(_update_repo_root)
                else
                    PROMPT_COMMAND="_update_repo_root${PROMPT_COMMAND:+;${PROMPT_COMMAND}}"
                fi
                ;;
        esac

        function rcd()
        {
            local arg
            for arg in "$@"
            do
                if [ "${arg}" = "-h" ] || [ "${arg}" = "--help" ]
                then
                    printf '%s\n' \
        __HELP__
                    return 0
                fi
            done

            local p
            if [ "${#}" -eq 1 ] && [ "${1}" = "-" ]
            then
                if [ -z "${__PREVIOUS_REPO_ROOT}" ]
                then
                    echo "No previous repository"
                    return 1
                fi
                p=${__PREVIOUS_REPO_ROOT}
            else
                p=$(rt resolve "$@")
                local a=$?
                if [ "${a}" -ne 0 ]
                then
                    echo "${p}"
                    return "${a}"
                fi
            fi

            cd "${p}" || return 1
        }
    "#}
    .replace("__HELP__", &help);
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("rcd", var, completer, &["resolve"], buf)
}

/// Generate `repo-clone`, cloning a repository then going to its root.
fn generate_repo_clone(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        function repo-clone()
        {
            # Upon success, rt prints the location where the repository has been
            # cloned to.
            local output
            if ! output=$(rt clone "$@" | tee /dev/tty; exit "${PIPESTATUS[0]}")
            then
                return 1
            fi

            local last_line
            last_line=$(echo "${output}" | tail -n 1)
            if [ ! -d "${last_line}" ]
            then
                echo "\`rt clone\` did not return new repository location as last line" > /dev/stderr
                return 1
            fi
            if ! cd "${last_line}"
            then
                echo "Unable to go to \"${last_line}\"" > /dev/stderr
                return 1
            fi
        }
    "#};
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("repo-clone", var, completer, &["clone"], buf)
}

/// Generate `gtr`, going to the root of the repository, or to the root of
/// the repository containing a submodule when already at its root.
fn generate_gtr(buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r#"
        function gtr()
        {
            local repo_root
            if repo_root=$(rt repo root --parent) && [ "${repo_root}" != "${PWD}" ]
            then
                if ! cd "${repo_root}"
                then
                    echo "Unable to go to \"${repo_root}\"" > /dev/stderr
                    return 1
                fi
            else
                echo "Nowhere to go" > /dev/stderr
                return 1
            fi
        }
    "#};
    writeln!(buf, "{script}\n")
}

/// Generate `gs`, running `rt git status`. A function rather than an alias,
/// so that it is completed.
fn generate_gs(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        function gs()
        {
            rt git status "$@"
        }
    "#};
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("gs", var, completer, &["git", "status"], buf)
}

/// Generate `todo`, running `rt todo`, and going to the next or previous
/// repository with something to do with `todo next` or `todo previous`.
fn generate_todo(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        function todo()
        {
            if [[ "$*" == *-h* ]] || [[ "$*" == *--help* ]] || [[ "$*" == *list* ]]
            then
                rt todo "$@"
                return
            fi

            local repo_path
            if ! repo_path=$(rt todo "$@")
            then
                return 1
            fi
            if [ -z "${repo_path}" ]
            then
                echo "Nothing to do"
                return 0
            fi
            if ! cd "${repo_path}"
            then
                echo "Unable to go to \"${repo_path}\"" > /dev/stderr
                return 1
            fi
        }
    "#};
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("todo", var, completer, &["todo"], buf)
}

/// Generate `gh`, running the GitHub CLI through `rt gh` so that it uses
/// the API token of the identity of the repository. The completion of `gh`
/// still applies to the function.
fn generate_gh(buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r#"
        function gh()
        {
            rt gh "$@"
        }
    "#};
    writeln!(buf, "{script}\n")
}

/// Generate the utils for bash.
pub fn complete_utils(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    generate_rcd(var, completer, buf)?;
    generate_repo_clone(var, completer, buf)?;
    generate_gtr(buf)?;
    generate_gs(var, completer, buf)?;
    generate_todo(var, completer, buf)?;
    generate_gh(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
