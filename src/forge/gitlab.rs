//! Interaction with the GitLab forge through its REST API.
//!
//! See <https://docs.gitlab.com/api/rest/>.
use std::error::Error;

use async_trait::async_trait;
use reqwest::Method;
use serde::Deserialize;

use super::ForgeApi;
use super::ForgeRepository;
use super::rest::Flavor;
use super::rest::RestApi;

/// What is specific to the GitLab REST API.
static FLAVOR: Flavor = Flavor {
    url_variable: "RT_GITLAB_API_URL",
    // Personal access tokens and OAuth tokens alike.
    auth_scheme: "Bearer",
    headers: &[],
    rate_limit_remaining: "ratelimit-remaining",
    rate_limit_reset: "ratelimit-reset",
};

/// Interaction with the API of a GitLab host.
pub struct GitLabApi(RestApi);

/// Project a project is a fork of.
#[derive(Deserialize)]
struct ForkedFrom {
    /// Full path of the project, with its groups.
    path_with_namespace: String,
}

/// A project, as GitLab describes it.
#[derive(Deserialize)]
struct Project {
    /// Full path of the project, with its groups.
    path_with_namespace: String,
    /// Whether the project is archived.
    #[serde(default)]
    archived: bool,
    /// URL to clone the project over HTTPS.
    #[serde(default)]
    http_url_to_repo: Option<String>,
    /// URL to clone the project over SSH.
    #[serde(default)]
    ssh_url_to_repo: Option<String>,
    /// Description of the project, empty when there is none.
    #[serde(default)]
    description: Option<String>,
    /// Project it is a fork of. GitLab only tells it to the users who can
    /// see that project.
    #[serde(default, rename = "forked_from_project")]
    forked_from: Option<ForkedFrom>,
}

impl From<Project> for ForgeRepository {
    fn from(project: Project) -> Self {
        let parent = project.forked_from.map(|parent| {
            Box::new(Self {
                full_name: parent.path_with_namespace,
                archived: false,
                clone_url: None,
                ssh_url: None,
                description: None,
                fork: false,
                parent: None,
            })
        });

        Self {
            full_name: project.path_with_namespace,
            archived: project.archived,
            clone_url: project.http_url_to_repo,
            ssh_url: project.ssh_url_to_repo,
            description: project
                .description
                .filter(|description| !description.trim().is_empty()),
            fork: parent.is_some(),
            parent,
        }
    }
}

/// Path of the API endpoint of the project `name`: its full path, with the
/// slashes encoded, identifies it.
fn project_path(name: &str) -> Result<String, Box<dyn Error>> {
    if name.is_empty() || name.split('/').any(str::is_empty) {
        return Err(format!(
            "\"{name}\" is not a GitLab project path, which are of the form \
             group/name"
        )
        .into());
    }

    Ok(format!("projects/{}", name.replace('/', "%2F")))
}

impl GitLabApi {
    /// Build the client of the API of `host`, authenticated with `token`.
    pub fn new(
        host: &str,
        token: Option<String>,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self(RestApi::new(
            &FLAVOR,
            format!("https://{host}/api/v4"),
            token,
        )?))
    }
}

#[async_trait(?Send)]
impl ForgeApi for GitLabApi {
    async fn repository(
        &self,
        name: &str,
    ) -> Result<ForgeRepository, Box<dyn Error>> {
        Ok(self
            .0
            .get::<Project>(&project_path(name)?, &[])
            .await?
            .into())
    }

    async fn search(
        &self,
        query: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        let order = ("order_by", "last_activity_at");
        let projects: Vec<Project> = match query.trim().rsplit_once('/') {
            _ if query.trim().is_empty() => {
                self.0
                    .get(
                        "projects",
                        &[("membership", "true"), order, ("per_page", "100")],
                    )
                    .await?
            }
            // GitLab cannot search a path: search within its group, which
            // `search_namespaces` would do far too slowly on gitlab.com.
            Some((group, term)) => {
                self.0
                    .get(
                        &format!(
                            "groups/{}/projects",
                            group.replace('/', "%2F")
                        ),
                        &[
                            ("search", term),
                            ("include_subgroups", "true"),
                            order,
                            ("per_page", "50"),
                        ],
                    )
                    .await?
            }
            None => {
                self.0
                    .get(
                        "projects",
                        &[("search", query.trim()), order, ("per_page", "50")],
                    )
                    .await?
            }
        };

        Ok(projects.into_iter().map(Into::into).collect())
    }

    async fn list_owner(
        &self,
        owner: &str,
    ) -> Result<Vec<ForgeRepository>, Box<dyn Error>> {
        let query = [("per_page", "100"), ("include_subgroups", "true")];

        let projects: Vec<Project> = match self
            .0
            .get_paginated(
                &format!("groups/{}/projects", owner.replace('/', "%2F")),
                &query,
            )
            .await
        {
            Ok(projects) => projects,
            Err(_) => {
                self.0
                    .get_paginated(
                        &format!("users/{owner}/projects"),
                        &[("per_page", "100")],
                    )
                    .await?
            }
        };

        Ok(projects.into_iter().map(Into::into).collect())
    }

    async fn set_archived(
        &self,
        name: &str,
        archived: bool,
    ) -> Result<ForgeRepository, Box<dyn Error>> {
        let action = if archived { "archive" } else { "unarchive" };

        Ok(self
            .0
            .send::<Project>(
                Method::POST,
                &format!("{}/{action}", project_path(name)?),
                &[],
                None,
            )
            .await?
            .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_paths() {
        assert_eq!(
            project_path("group/sub/repo").expect("valid"),
            "projects/group%2Fsub%2Frepo"
        );
        for name in ["", "group/", "/repo", "group//repo"] {
            assert!(project_path(name).is_err(), "{name}");
        }
    }

    #[test]
    fn project_answer() {
        let repository: ForgeRepository = serde_json::from_str::<Project>(
            r#"{"id": 3, "path_with_namespace": "group/sub/repo",
                "archived": true, "description": "",
                "http_url_to_repo": "https://gitlab.com/group/sub/repo.git",
                "ssh_url_to_repo": "git@gitlab.com:group/sub/repo.git",
                "forked_from_project": {"path_with_namespace": "up/repo"}}"#,
        )
        .expect("valid answer")
        .into();

        assert_eq!(repository.full_name, "group/sub/repo");
        assert!(repository.archived);
        assert_eq!(repository.description, None);
        assert!(repository.fork);
        assert_eq!(
            repository.parent.map(|parent| parent.full_name).as_deref(),
            Some("up/repo")
        );
    }
}
