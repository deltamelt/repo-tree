//! Interaction with the GitHub forge through its REST API.
//!
//! See <https://docs.github.com/en/rest>.
use std::error::Error;

use async_trait::async_trait;
use reqwest::Method;
use serde::Deserialize;

use super::ForgeApi;
use super::ForgeRepository;
use super::rest::Flavor;
use super::rest::RestApi;
use crate::cli::credential::GITHUB_HOST;

/// What is specific to the GitHub REST API.
static FLAVOR: Flavor = Flavor {
    url_variable: "RT_GITHUB_API_URL",
    auth_scheme: "Bearer",
    headers: &[
        ("Accept", "application/vnd.github+json"),
        // Version of the REST API rt is written for.
        ("X-GitHub-Api-Version", "2022-11-28"),
    ],
    rate_limit_remaining: "x-ratelimit-remaining",
    rate_limit_reset: "x-ratelimit-reset",
};

/// Interaction with the API of a GitHub host.
pub struct GitHubApi(RestApi);

/// Base URL of the API of the host: GitHub has its own API host, GitHub
/// Enterprise Server serves it under `/api/v3`.
fn base_url(host: &str) -> String {
    if host == GITHUB_HOST {
        "https://api.github.com".to_string()
    } else {
        format!("https://{host}/api/v3")
    }
}

/// Split a repository name into its owner and its name on GitHub.
fn split_name(name: &str) -> Result<(&str, &str), Box<dyn Error>> {
    match name.split_once('/') {
        Some((owner, repo))
            if !owner.is_empty() && !repo.is_empty() && !repo.contains('/') =>
        {
            Ok((owner, repo))
        }
        _ => Err(format!(
            "\"{name}\" is not a GitHub repository name, which are of the \
             form owner/name"
        )
        .into()),
    }
}

/// Answer of the repository search.
#[derive(Deserialize)]
struct SearchAnswer {
    /// Repositories found.
    items: Vec<ForgeRepository>,
}

impl GitHubApi {
    /// Build the client of the API of `host`, authenticated with `token`.
    pub fn new(
        host: &str,
        token: Option<String>,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self(RestApi::new(&FLAVOR, base_url(host), token)?))
    }
}

#[async_trait(?Send)]
impl ForgeApi for GitHubApi {
    async fn repository(
        &self,
        name: &str,
    ) -> Result<ForgeRepository, Box<dyn Error>> {
        let (owner, repo) = split_name(name)?;

        self.0.get(&format!("repos/{owner}/{repo}"), &[]).await
    }

    async fn search(
        &self,
        query: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        if query.trim().is_empty() {
            return self
                .0
                .get("user/repos", &[("sort", "updated"), ("per_page", "100")])
                .await;
        }

        Ok(self
            .0
            .get::<SearchAnswer>(
                "search/repositories",
                &[("q", query), ("per_page", "50")],
            )
            .await?
            .items)
    }

    async fn list_owner(
        &self,
        owner: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        let query = [("per_page", "100")];

        // The repositories of an organization include the private ones the
        // token can see, unlike the ones of a user.
        match self
            .0
            .get_paginated(&format!("orgs/{owner}/repos"), &query)
            .await
        {
            Ok(repositories) => Ok(repositories),
            Err(_) => {
                self.0
                    .get_paginated(&format!("users/{owner}/repos"), &query)
                    .await
            }
        }
    }

    async fn set_archived(
        &self,
        name: &str,
        archived: bool,
    ) -> Result<ForgeRepository, Box<dyn Error>> {
        let (owner, repo) = split_name(name)?;

        self.0
            .send(
                Method::PATCH,
                &format!("repos/{owner}/{repo}"),
                &[],
                Some(&serde_json::json!({ "archived": archived })),
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_names() {
        assert_eq!(split_name("owner/repo").expect("valid"), ("owner", "repo"));
        for name in ["repo", "owner/", "/repo", "group/sub/repo", ""] {
            assert!(split_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn repository_answer() {
        let repository: ForgeRepository = serde_json::from_str(
            r#"{"full_name": "Owner/Repo", "archived": true,
                "clone_url": "https://github.com/Owner/Repo.git",
                "ssh_url": "git@github.com:Owner/Repo.git",
                "description": null, "stargazers_count": 3}"#,
        )
        .expect("valid answer");

        assert_eq!(repository.full_name, "Owner/Repo");
        assert!(repository.archived);
        assert_eq!(repository.description, None);
    }
}
