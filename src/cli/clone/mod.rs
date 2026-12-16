//! Clone a repository into the repo tree.
mod search_view;

use std::collections::HashSet;
use std::error::Error;
use std::ffi::OsStr;

use clap::Args;
use clap_complete::ArgValueCompleter;
use clap_complete::CompletionCandidate;

use crate::config::Config;
use crate::forge::Forges;
use crate::repo_id::RepoId;
use crate::repo_tree::RepoTree;
use crate::repository::Workspace;
use crate::tree_space::ForceTreeSpace;
use crate::ui::Ui;
use crate::ui_hint;
use crate::ui_warning;
use crate::version_control_system::VcsRepository;
use crate::version_control_system::VersionControlSystem;
use crate::version_control_system::jujutsu;

/// Clone a repository within the repo tree. Without the URL of a
/// repository, search the forge for the repository to clone.
#[derive(Args)]
pub struct CloneArgs {
    /// URL of the repository to clone, or the query to start the search of
    /// the forge with.
    query: Option<String>,
    /// Host of the forge to search first, among the hosts which forge rt can
    /// search. By default, the host most repositories of the repo tree are
    /// cloned from.
    #[arg(long, add = ArgValueCompleter::new(complete_host))]
    host: Option<String>,
    /// Type of version control system to use to clone the repository.
    #[arg(long, short)]
    vcs: Option<VersionControlSystem>,
    /// If a doubt subsist as if the repository to clone is an archive or not.
    #[arg(long, short)]
    force_tree: Option<ForceTreeSpace>,
}

/// When the forge tells the repository is a fork, add the repository it is
/// a fork of as a remote named after its owner, with a URL of the same form
/// as the one of the fork.
async fn add_parent_remote(
    ui: &Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    repo_id: &RepoId,
    repository: &dyn VcsRepository,
) -> Result<(), Box<dyn Error>> {
    // Without forge to ask, nothing tells it is a fork.
    if !forges.has_api(config, repo_id).unwrap_or(false) {
        return Ok(());
    }
    let Some(parent) = forges
        .repository(ui, config, repo_id)
        .await?
        .parent
        .as_ref()
        .map(|parent| parent.full_name.clone())
    else {
        return Ok(());
    };
    // The direct namespace: the last group of a GitLab path, as remote names
    // with slashes are awkward.
    let owner = parent
        .rsplit_once('/')
        .and_then(|(namespace, _)| namespace.rsplit('/').next())
        .ok_or_else(|| format!("{parent} is not of the form owner/name"))?;
    let url = repo_id
        .renamed(&parent)?
        .remote
        .expect("renaming keeps the remote")
        .url;

    ui_hint!(
        ui,
        "{} is a fork of {parent}, added as the remote {owner}",
        repo_id.name
    );
    repository.add_remote(owner, &url)
}

/// Do the cloning of the repository.
async fn do_clone(
    ui: &mut Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    force_tree: Option<ForceTreeSpace>,
    repo_id: &RepoId,
    vcs: &VersionControlSystem,
) -> Result<(), Box<dyn Error>> {
    let location = repo_id
        .expected_tree(ui, config, forges, None, force_tree.into())
        .await?
        .workspace_location(config, repo_id, None)?;

    if location.exists() {
        if let Some((current_vcs, _)) = VersionControlSystem::try_new(&location)
        {
            if &current_vcs == vcs {
                ui_hint!(
                    ui,
                    "{} repository already cloned",
                    repo_id.display(config)
                );
            } else if matches!(current_vcs, VersionControlSystem::Git)
                && matches!(vcs, VersionControlSystem::JujutsuGit)
            {
                ui.hint("Repository already cloned, initializing JJ into");
                jujutsu::init_colocate(&location)?;
            } else {
                ui_hint!(
                    ui,
                    "{} repository already cloned but is a {current_vcs} \
                     repository instead of a {vcs} repository",
                    repo_id.display(config)
                );
            }
        } else {
            return Err(format!(
                "Clone location {} already exists and is not a repository",
                location.display()
            )
            .into());
        }
    } else {
        let remote_url = &repo_id
            .remote
            .as_ref()
            .expect("Remote URL provided by the CLI")
            .url;

        let workspace = Workspace::new(None, location.clone(), None);
        let repository = vcs.get_repo(&workspace);
        repository
            .clone(remote_url, config.identities.resolve(repo_id).as_ref())?;

        if let Err(err) =
            add_parent_remote(ui, config, forges, repo_id, repository.as_ref())
                .await
        {
            ui_warning!(
                ui,
                "Unable to add the repository {} is a fork of as a remote: \
                 {err}",
                repo_id.name
            );
        }
    }

    // Refresh the cache.
    RepoTree::load(ui, config, true);

    println!("{}", location.display());
    Ok(())
}

/// Hosts which forge rt can search, with the hint on the queries of the
/// forge.
fn searchable_hosts(config: &Config) -> Vec<(&str, &'static str)> {
    config
        .remote_hosts
        .iter()
        .filter_map(|(url, host)| {
            host.info
                .forge
                .as_ref()
                .filter(|forge| forge.has_api())
                .map(|forge| (url.as_str(), forge.search_hint()))
        })
        .collect()
}

/// Complete the hosts which forge rt can search.
fn complete_host(current: &OsStr) -> Vec<CompletionCandidate> {
    let Ok(config) = Config::load() else {
        return Vec::new();
    };
    let current = current.to_string_lossy();

    searchable_hosts(&config)
        .into_iter()
        .filter(|(host, _)| host.starts_with(current.as_ref()))
        .map(|(host, _)| CompletionCandidate::new(host))
        .collect()
}

/// Get the hosts to search, with the hint on the queries of their forge,
/// and the index of the given one, if rt can search it.
fn hosts_to_search(
    config: &Config,
    host: Option<String>,
) -> Result<(Vec<search_view::SearchHost>, Option<usize>), Box<dyn Error>> {
    let hosts = searchable_hosts(config);
    let names: Vec<&str> = hosts.iter().map(|(host, _)| *host).collect();

    let index = match host {
        Some(host) => Some(
            hosts
                .iter()
                .position(|(searchable, _)| *searchable == host)
                .ok_or_else(|| {
                    format!(
                        "rt cannot search the forge of {host}, only the ones \
                         of: {}",
                        names.join(", ")
                    )
                })?,
        ),
        None if hosts.is_empty() => {
            return Err("No configured host has a forge rt can search".into());
        }
        None => None,
    };

    Ok((
        hosts
            .into_iter()
            .map(|(host, hint)| (host.to_string(), hint))
            .collect(),
        index,
    ))
}

/// Index of the host most repositories of the repo tree are cloned from,
/// the forge most likely searched: the first one on a tie.
fn most_cloned(
    hosts: &[search_view::SearchHost],
    cloned: &HashSet<(String, String)>,
) -> usize {
    let count =
        |host: &str| cloned.iter().filter(|(cloned, _)| cloned == host).count();

    hosts
        .iter()
        .enumerate()
        // The maximum is the last one: reversed, the first one wins a tie.
        .rev()
        .max_by_key(|(_, (host, _))| count(host))
        .map_or(0, |(index, _)| index)
}

/// Host and lowercase name of the repositories of the repo tree, to tell
/// which search results are cloned already: the forges compare the names
/// without the case.
fn cloned_repositories(
    ui: &Ui<'_>,
    config: &Config,
) -> HashSet<(String, String)> {
    RepoTree::load(ui, config, false)
        .repo_iter()
        .filter_map(|repository| {
            repository.id.remote.as_ref().map(|remote| {
                (remote.host_url.clone(), repository.id.name.to_lowercase())
            })
        })
        .collect()
}

/// Search the forge for the repository to clone, starting with `query`, and
/// get its identifier. `None` when nothing is selected.
async fn search_repository(
    ui: &Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    host: Option<String>,
    query: &str,
) -> Result<Option<RepoId>, Box<dyn Error>> {
    let (hosts, host) = hosts_to_search(config, host)?;
    search_view::ensure_terminal()?;
    let cloned = cloned_repositories(ui, config);
    let host = host.unwrap_or_else(|| most_cloned(&hosts, &cloned));
    let Some((host, repository)) =
        search_view::run(ui, config, forges, hosts, host, query, &cloned)
            .await?
    else {
        return Ok(None);
    };
    let name = &repository.full_name;
    let mut repo_id = RepoId::host_only(&host);
    repo_id.name.clone_from(name);

    // Over HTTPS, Git needs the token rt credential gives.
    let https = config
        .identities
        .resolve(&repo_id)
        .and_then(|identity| identity.tokens.get(&host).cloned())
        .is_some_and(|tokens| tokens.git.is_some());
    let url = if https {
        &repository.clone_url
    } else {
        &repository.ssh_url
    }
    .as_ref()
    .ok_or_else(|| format!("{host} gives no URL to clone {name}"))?;

    Ok(Some(RepoId::from_remote_url(url)?))
}

/// Execute the `rt clone` command.
pub async fn run(ui: &mut Ui<'_>, config: &Config, args: CloneArgs) -> i32 {
    let vcs = args.vcs.unwrap_or(config.command.clone.default_vcs);
    let mut forges = Forges::default();

    let repo_id = match args
        .query
        .as_deref()
        .map(RepoId::from_remote_url)
        .and_then(Result::ok)
    {
        Some(repo_id) => repo_id,
        None => match search_repository(
            ui,
            config,
            &mut forges,
            args.host,
            args.query.as_deref().unwrap_or_default(),
        )
        .await
        {
            Ok(Some(repo_id)) => repo_id,
            Ok(None) => {
                ui.error("Nothing selected");
                return 1;
            }
            Err(err) => {
                ui.error(err);
                return 1;
            }
        },
    };

    match do_clone(ui, config, &mut forges, args.force_tree, &repo_id, &vcs)
        .await
    {
        Ok(()) => 0,
        Err(err) => {
            ui.error(err);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hosts to search named `names`.
    fn hosts(names: &[&str]) -> Vec<search_view::SearchHost> {
        names
            .iter()
            .map(|name| ((*name).to_string(), "Hint"))
            .collect()
    }

    /// Repositories cloned from the `hosts`, one per entry.
    fn cloned(hosts: &[&str]) -> HashSet<(String, String)> {
        hosts
            .iter()
            .enumerate()
            .map(|(index, host)| ((*host).to_string(), format!("o/r{index}")))
            .collect()
    }

    #[test]
    fn search_starts_on_the_host_most_cloned_from() {
        let hosts = hosts(&["codeberg.org", "github.com", "gitlab.com"]);

        assert_eq!(
            most_cloned(
                &hosts,
                &cloned(&["gitlab.com", "github.com", "github.com"])
            ),
            1
        );
        assert_eq!(most_cloned(&hosts, &cloned(&["gitlab.com"])), 2);
        // On a tie, the first one.
        assert_eq!(most_cloned(&hosts, &cloned(&[])), 0);
    }
}
