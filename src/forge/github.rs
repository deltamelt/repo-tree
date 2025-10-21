//! Interaction with the GitHub forge through its REST API.
//!
//! See <https://docs.github.com/en/rest>.
use std::error::Error;

use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use serde::Deserialize;

use super::ForgeApi;
use super::ForgeRepository;
use crate::cli::credential::GITHUB_HOST;

/// Environment variable replacing the base URL of the API, for the tests.
const URL_VARIABLE: &str = "RT_GITHUB_API_URL";

/// Version of the REST API rt is written for.
const API_VERSION: &str = "2022-11-28";

/// Interaction with the API of a GitHub host.
pub struct GitHubApi {
    /// HTTP client.
    client: reqwest::Client,
    /// Base URL of the API.
    base_url: String,
    /// Token to authenticate with. Without it, only public repositories are
    /// visible, with a lower rate limit.
    token: Option<String>,
}

/// Base URL of the API of the host: GitHub has its own API host, GitHub
/// Enterprise Server serves it under `/api/v3`.
fn base_url(host: &str) -> String {
    std::env::var(URL_VARIABLE).unwrap_or_else(|_| {
        if host == GITHUB_HOST {
            "https://api.github.com".to_string()
        } else {
            format!("https://{host}/api/v3")
        }
    })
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

/// Error message GitHub gives with a failed request.
#[derive(Deserialize)]
struct ApiError {
    /// The message.
    message: String,
}

/// Explain why a request failed, from its status, headers and body.
fn describe_failure(
    status: StatusCode,
    headers: &HeaderMap,
    body: &str,
    authenticated: bool,
) -> String {
    let message = serde_json::from_str::<ApiError>(body)
        .map_or_else(|_| body.trim().to_string(), |err| err.message);
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string)
    };

    if (status == StatusCode::FORBIDDEN
        || status == StatusCode::TOO_MANY_REQUESTS)
        && header("x-ratelimit-remaining").as_deref() == Some("0")
    {
        let reset = header("x-ratelimit-reset")
            .and_then(|reset| reset.parse().ok())
            .and_then(|reset| Timestamp::from_second(reset).ok())
            .map_or(String::new(), |reset| format!(" until {reset}"));
        let hint = if authenticated {
            ""
        } else {
            ", configure an API token in the identities for a higher limit"
        };
        return format!("API rate limit exceeded{reset}{hint}");
    }

    match status {
        StatusCode::UNAUTHORIZED => format!(
            "the API token was rejected ({message}): check it is still valid, \
             or log in again with `rt identity login`"
        ),
        StatusCode::NOT_FOUND if authenticated => format!(
            "not found ({message}): it does not exist or the API token cannot \
             access it"
        ),
        StatusCode::NOT_FOUND => format!(
            "not found ({message}): it does not exist or is private, \
             configure an API token in the identities to access it"
        ),
        _ => format!("{status}: {message}"),
    }
}

impl GitHubApi {
    /// Build the client of the API of `host`, authenticated with `token`.
    pub fn new(
        host: &str,
        token: Option<String>,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            client: reqwest::Client::builder()
                .user_agent(concat!("repo-tree/", env!("CARGO_PKG_VERSION")))
                .build()?,
            base_url: base_url(host),
            token,
        })
    }

    /// Send a GET request to the API endpoint `path` with the `query`
    /// parameters, and parse the answer.
    async fn get<T>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Box<dyn Error>>
    where
        T: for<'de> Deserialize<'de>,
    {
        let url = format!("{}/{path}", self.base_url);
        let mut request = self
            .client
            .get(&url)
            .query(query)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }

        let answer = request
            .send()
            .await
            .map_err(|err| format!("Unable to reach {url}: {err}"))?;
        let status = answer.status();
        let headers = answer.headers().clone();
        let body = answer.text().await.map_err(|err| {
            format!("Unable to read the answer of {url}: {err}")
        })?;

        if !status.is_success() {
            return Err(describe_failure(
                status,
                &headers,
                &body,
                self.token.is_some(),
            )
            .into());
        }

        serde_json::from_str(&body).map_err(|err| {
            format!("Unexpected answer of {url}: {err}: {body}").into()
        })
    }
}

#[async_trait(?Send)]
impl ForgeApi for GitHubApi {
    async fn repository(
        &self,
        name: &str,
    ) -> Result<ForgeRepository, Box<dyn Error>> {
        let (owner, repo) = split_name(name)?;

        self.get(&format!("repos/{owner}/{repo}"), &[]).await
    }

    async fn search(
        &self,
        query: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        if query.trim().is_empty() {
            return self
                .get("user/repos", &[("sort", "updated"), ("per_page", "100")])
                .await;
        }

        Ok(self
            .get::<SearchAnswer>(
                "search/repositories",
                &[("q", query), ("per_page", "50")],
            )
            .await?
            .items)
    }
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    #[test]
    fn repository_names() {
        assert_eq!(split_name("owner/repo").expect("valid"), ("owner", "repo"));
        for name in ["repo", "owner/", "/repo", "group/sub/repo", ""] {
            assert!(split_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn rate_limit_is_explained() {
        let mut headers = HeaderMap::new();
        headers.insert("x-ratelimit-remaining", HeaderValue::from_static("0"));
        headers.insert(
            "x-ratelimit-reset",
            HeaderValue::from_static("1767225600"),
        );

        let message = describe_failure(
            StatusCode::FORBIDDEN,
            &headers,
            r#"{"message": "API rate limit exceeded"}"#,
            false,
        );

        assert!(message.contains("until 2026-01-01T00:00:00Z"), "{message}");
        assert!(message.contains("API token"), "{message}");
    }

    #[test]
    fn missing_repository_is_explained() {
        let message = describe_failure(
            StatusCode::NOT_FOUND,
            &HeaderMap::new(),
            r#"{"message": "Not Found"}"#,
            true,
        );

        assert!(message.contains("Not Found"), "{message}");
        assert!(message.contains("cannot access it"), "{message}");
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
