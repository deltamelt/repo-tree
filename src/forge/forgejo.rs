//! Interaction with the Forgejo forges, such as Codeberg, through their REST
//! API.
//!
//! See <https://forgejo.org/docs/latest/user/api-usage/>.
use std::error::Error;

use async_trait::async_trait;
use reqwest::Method;
use serde::Deserialize;

use super::ForgeApi;
use super::ForgeRepository;
use super::rest::Flavor;
use super::rest::RestApi;

/// What is specific to the Forgejo REST API.
static FLAVOR: Flavor = Flavor {
    url_variable: "RT_FORGEJO_API_URL",
    auth_scheme: "token",
    headers: &[],
    rate_limit_remaining: "x-ratelimit-remaining",
    rate_limit_reset: "x-ratelimit-reset",
};

/// Interaction with the API of a Forgejo host.
pub struct ForgejoApi(RestApi);

/// Answer of the repository search.
#[derive(Deserialize)]
struct SearchAnswer {
    /// Repositories found.
    data: Vec<ForgeRepository>,
}

/// Split a repository name into its owner and its name on Forgejo.
fn split_name(name: &str) -> Result<(&str, &str), Box<dyn Error>> {
    match name.split_once('/') {
        Some((owner, repo))
            if !owner.is_empty() && !repo.is_empty() && !repo.contains('/') =>
        {
            Ok((owner, repo))
        }
        _ => Err(format!(
            "\"{name}\" is not a Forgejo repository name, which are of the \
             form owner/name"
        )
        .into()),
    }
}

impl ForgejoApi {
    /// Build the client of the API of `host`, authenticated with `token`.
    pub fn new(
        host: &str,
        token: Option<String>,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self(RestApi::new(
            &FLAVOR,
            format!("https://{host}/api/v1"),
            token,
        )?))
    }
}

#[async_trait(?Send)]
impl ForgeApi for ForgejoApi {
    async fn repository(
        &self,
        name: &str,
    ) -> Result<ForgeRepository, Box<dyn Error>> {
        let (owner, repo) = split_name(name)?;

        // The repository answers as GitHub ones.
        self.0.get(&format!("repos/{owner}/{repo}"), &[]).await
    }

    async fn search(
        &self,
        query: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        if query.trim().is_empty() {
            return self.0.get("user/repos", &[("limit", "50")]).await;
        }

        Ok(self
            .0
            .get::<SearchAnswer>(
                "repos/search",
                &[("q", query.trim()), ("limit", "50")],
            )
            .await?
            .data)
    }

    async fn list_owner(
        &self,
        owner: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        let query = [("limit", "100")];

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
    fn search_answer() {
        let answer: SearchAnswer = serde_json::from_str(
            r#"{"ok": true, "data": [{"full_name": "forgejo/forgejo",
                "archived": false, "fork": true,
                "clone_url": "https://codeberg.org/forgejo/forgejo.git",
                "ssh_url": "ssh://git@codeberg.org/forgejo/forgejo.git",
                "parent": {"full_name": "gitea/gitea"}}]}"#,
        )
        .expect("valid answer");

        assert_eq!(answer.data[0].full_name, "forgejo/forgejo");
        assert_eq!(
            answer.data[0]
                .parent
                .as_ref()
                .map(|parent| parent.full_name.as_str()),
            Some("gitea/gitea")
        );
    }
}
