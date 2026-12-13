//! Environment function completions.
mod bash;
mod fish;
use std::env::args_os;
use std::env::current_dir;
use std::env::var_os;
use std::io::Error;
use std::io::Write;
use std::process::exit;
use std::str::FromStr;

use clap::CommandFactory;
use clap_complete::CompleteEnv;
use clap_complete::Shell;
use indoc::indoc;

use crate::cli::Args;

/// Help of `rcd`, the same in every shell.
const RCD_HELP: &[&str] = &[
    "Resolve the name of a repository and cd in its location",
    "",
    "Usage: rcd [REPO_ID]",
    "",
    "Arguments:",
    "  [REPO_ID]  Repository identifier to resolve, if not provided, and",
    "             fzf is installed, you will be asked using fzf to select",
    "             the repository. If you provide the - as repository",
    "             identifier then we will cd to the previous repository you",
    "             were in if there is one.",
];

/// Generate a completer for aliases which forces some arguments to rt.
fn generate_sub_completer(
    name: &str,
    var: &str,
    completer: &str,
    args: &[&str],
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
    #compdef __NAME__
    function ___NAME__() {
        local _CLAP_COMPLETE_INDEX=$(expr $CURRENT - 1)
        local _CLAP_IFS=$'\n'

        local words=("${words[0]}" __ARGS__ "${words[@]:1}")

        local completions=("${(@f)$( \
            _CLAP_IFS="$_CLAP_IFS" \
            _CLAP_COMPLETE_INDEX="$((_CLAP_COMPLETE_INDEX + __ARGS_NB__))" \
            __VAR__="zsh" \
            __COMPLETER__ -- "${words[@]}" 2>/dev/null \
        )}")

        if [[ -n $completions ]]; then
            local -a dirs=()
            local -a other=()
            local completion
            for completion in $completions; do
                local value="${completion%%:*}"
                if [[ "$value" == */ ]]; then
                    local dir_no_slash="${value%/}"
                    if [[ "$completion" == *:* ]]; then
                        local desc="${completion#*:}"
                        dirs+=("$dir_no_slash:$desc")
                    else
                        dirs+=("$dir_no_slash")
                    fi
                else
                    other+=("$completion")
                fi
            done
            [[ -n $dirs ]] && _describe -V 'values' dirs -S '/' -r '/'
            [[ -n $other ]] && _describe -V 'values' other
        fi
    }

    compdef ___NAME__ __NAME__"#
    }
    .replace("__NAME__", name)
    .replace("__COMPLETER__", completer)
    .replace("__VAR__", var)
    .replace(
        "__ARGS__",
        &args
            .iter()
            .flat_map(|a| {
                let mut chars = vec![' ', '"'];
                chars.extend(a.chars());
                chars.push('"');
                chars
            })
            .collect::<String>(),
    )
    .replace("__ARGS_NB__", &args.len().to_string());
    writeln!(buf, "{script}\n")
}

/// Generate rcd function for ZSH syntax. The rcd (repository change directory)
/// is a wrapper around `rt resolve` command to jump to the root of the
/// specified repository.
fn generate_rcd_zsh(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! {r#"
        function _update_repo_root()
        {
            unset __GIT_REPO
            unset __JJ_REPO

            if res=("${(@f)$(rt repo root --print-type 2> /dev/null)}")
            then
                repo_root="${res[1]}"
                git_repo="${res[2]}"
                jj_repo="${res[3]}"

                if [ -n "${repo_root}" ] && [[ "${__REPO_ROOT}" != "${repo_root}" ]]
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

        precmd_functions+='_update_repo_root'

        function rcd()
        {
            if ((${@[(Ie)-h]})) || ((${@[(Ie)--help]}))
            then
                echo "Resolve the name of a repository and cd in its location"
                echo ""
                echo "Usage: rcd [REPO_ID]"
                echo ""
                echo "Arguments:"
                echo "  [REPO_ID]  Repository identifier to resolve, if not provided, and"
                echo "             fzf is installed, you will be asked using fzf to select"
                echo "             the repository. If you provide the - as repository"
                echo "             identifier then we will cd to the previous repository you"
                echo "             were in if there is one."
                echo ""
                echo "Note: For support of - as REPO_ID value, you need to have "
                echo "'typeset -ga precmd_functions' in your .zshrc."
                return 0
            fi

            if [ "${#}" -eq 1 ] && [ "${1}" = "-" ]
            then
                if [ -n "${__PREVIOUS_REPO_ROOT}" ]
                then
                    p=${__PREVIOUS_REPO_ROOT}
                    a=0
                else
                    echo "No previous repository"
                    return 1
                fi
            else
                p=$(rt resolve "$@")
                a=$?
            fi

            if [[ $a -ne 0 ]]
            then
                echo $p
                return $a
            fi

            cd $p
        }
    "#};
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("rcd", var, completer, &["resolve"], buf)
}

/// Generate rcd function for ZSH syntax.
fn generate_repo_clone_zsh(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        function repo-clone()
        {
            # Upon success, rt prints the location where the repository has been
            # cloned to. The status is the one of rt, not of tee.
            local output
            if ! output=$(rt clone "$@" | tee /dev/tty; exit ${pipestatus[1]})
            then
                return 1
            fi

            local last_line=$(echo "$output" | tail -n 1)
            if [ ! -d "${last_line}" ]
            then
                echo "\`rt clone\` did not return new repository location as last line" > /dev/stderr
                return 1
            fi
            if ! cd "$last_line"
            then
                echo "Unable to go to \"${last_line}\"" > /dev/stderr
                return 1
            fi
        }
    "#};
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("repo-clone", var, completer, &["clone"], buf)
}

/// Generate gtr (go to root) function for ZSH syntax, allowing you to jump to
/// the root of your repository, or if you are already at the root of a
/// submodule, go to the parent repository root.
fn generate_gtr_zsh(buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r#"
        function gtr()
        {
            if repo_root=$(rt repo root --parent) && [ "${repo_root}" != "${PWD}" ]
            then
                if ! cd "${repo_root}"
                then
                    echo "Unable to go to \"${repo_root}\"" > /dev/stderr
                    return 1
                fi
            else
                echo -e "Nowhere to go" > /dev/stderr
                return 1
            fi
        }
    "#};
    writeln!(buf, "{script}\n")
}

/// Alias for `rt git status`.
fn generate_gs_zsh(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    writeln!(buf, "alias gs='rt git status'\n")?;
    generate_sub_completer("gs", var, completer, &["git", "status"], buf)
}

/// Generate `todo` function which is an alias to `rt todo` and if you call
/// `todo next` or `todo previous`, change the current directory to go to the
/// root of the next / previous repository where there is something to do.
fn generate_todo(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    let script = indoc! { r#"
        function todo()
        {
            if [[ "$@" == *-h* ]] || [[ "$@" == *--help* ]] || [[ "$@" == *list* ]]
            then
                rt todo "${@}"
            elif repo_path=$(rt todo "${@}")
            then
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
            else
                return 1
            fi
        }
    "#};
    writeln!(buf, "{script}\n")?;
    generate_sub_completer("todo", var, completer, &["todo"], buf)
}

/// Generate the `gh` function, running the GitHub CLI through `rt gh` so
/// that it uses the API token of the identity of the repository. Being a
/// function named `gh`, the completion of `gh` still applies.
fn generate_gh_zsh(buf: &mut dyn Write) -> Result<(), Error> {
    let script = indoc! { r#"
        function gh()
        {
            rt gh "$@"
        }
    "#};
    writeln!(buf, "{script}\n")
}

/// Generate utils for ZSH syntax.
fn complete_utils_zsh(
    var: &str,
    completer: &str,
    buf: &mut dyn Write,
) -> Result<(), Error> {
    generate_rcd_zsh(var, completer, buf)?;
    generate_repo_clone_zsh(var, completer, buf)?;
    generate_gtr_zsh(buf)?;
    generate_gs_zsh(var, completer, buf)?;
    generate_todo(var, completer, buf)?;
    generate_gh_zsh(buf)?;

    Ok(())
}

/// Generate rt associated utils.
pub fn complete_utils(
    shell: Shell,
    var: &str,
    completer: &str,
) -> Result<(), Error> {
    let mut buf = Vec::new();

    // At this stage, we now the environment exists and is a valid string
    // representation of a Shell enum value.
    match shell {
        Shell::Zsh => complete_utils_zsh(var, completer, &mut buf)?,
        Shell::Bash => bash::complete_utils(var, completer, &mut buf)?,
        Shell::Fish => fish::complete_utils(completer, &mut buf)?,
        shell => {
            eprintln!("Utils generation not implemented yet for shell {shell}");
        }
    }
    std::io::stdout().write_all(&buf)
}

/// Generate the complete function for `rt`, associated utils and there complete
/// functions if applicable.
pub fn complete() {
    let bin = "rt";
    let var = "COMPLETE";
    let current_dir = current_dir().ok();
    let completer = CompleteEnv::with_factory(Args::command).bin(bin).var(var);
    let shell = var_os(var)
        .and_then(|v| v.to_str().and_then(|v| Shell::from_str(v).ok()));

    if completer
        .try_complete(args_os(), current_dir.as_deref())
        .unwrap_or_else(|e| e.exit())
    {
        // As clap, completing when words to complete follow `--`, registering
        // otherwise: only the registration generates the utils. Not every
        // shell sets `_CLAP_COMPLETE_INDEX`, fish does not.
        let completing =
            args_os().skip_while(|arg| arg != "--").nth(1).is_some();
        let succeeded = completing
            || shell
                .ok_or_else(|| {
                    Error::other(format!("unsupported shell in {var}"))
                })
                .and_then(|shell| complete_utils(shell, var, bin))
                .inspect_err(|e| {
                    eprintln!("Failed to generate {bin} utils: {e}");
                })
                .is_ok();
        exit(i32::from(!succeeded));
    }
}
