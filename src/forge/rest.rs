//! Client of the REST APIs of the forges: the requests, their
//! authentication, and the explanation of their failures.
use std::error::Error;

use jiff::Timestamp;
use reqwest::Method;
use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use serde::Deserialize;

/// What differs between the REST APIs of the forges.
pub struct Flavor {
    /// Environment variable replacing the base URL of the API, for the
    /// tests.
    pub url_variable: &'static str,
    /// Scheme of the `Authorization` header carrying the token.
    pub auth_scheme: &'static str,
    /// Headers sent with every request.
    pub headers: &'static [(&'static str, &'static str)],
    /// Header telling how many requests remain before the rate limit.
    pub rate_limit_remaining: &'static str,
    /// Header telling when the rate limit resets, in seconds since the
    /// epoch.
    pub rate_limit_reset: &'static str,
}

/// Client of the REST API of a forge host.
pub struct RestApi {
    /// What is specific to the forge.
    flavor: &'static Flavor,
    /// HTTP client.
    client: reqwest::Client,
    /// Base URL of the API.
    base_url: String,
    /// Token to authenticate with. Without it, only public repositories are
    /// visible, with a lower rate limit.
    token: Option<String>,
}

/// Error message a forge gives with a failed request.
#[derive(Deserialize)]
struct ApiError {
    /// The message.
    message: String,
}

/// Explain why a request failed, from its status, headers and body.
fn describe_failure(
    flavor: &Flavor,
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
        && header(flavor.rate_limit_remaining).as_deref() == Some("0")
    {
        let reset = header(flavor.rate_limit_reset)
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

impl RestApi {
    /// Build the client of the API at `base_url`, unless the environment
    /// variable of the flavor replaces it, authenticated with `token`.
    pub fn new(
        flavor: &'static Flavor,
        base_url: String,
        token: Option<String>,
    ) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            flavor,
            client: reqwest::Client::builder()
                .user_agent(concat!("repo-tree/", env!("CARGO_PKG_VERSION")))
                .build()?,
            base_url: std::env::var(flavor.url_variable).unwrap_or(base_url),
            token,
        })
    }

    /// Send a `method` request to the API endpoint `path` with the `query`
    /// parameters and the JSON `body` if any, and parse the answer.
    pub async fn send<T>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<T, Box<dyn Error>>
    where
        T: for<'de> Deserialize<'de>,
    {
        let url = format!("{}/{path}", self.base_url);
        let mut request = self.client.request(method, &url).query(query);
        for (name, value) in self.flavor.headers {
            request = request.header(*name, *value);
        }
        if let Some(token) = &self.token {
            request = request.header(
                reqwest::header::AUTHORIZATION,
                format!("{} {token}", self.flavor.auth_scheme),
            );
        }
        if let Some(body) = body {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_string());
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
                self.flavor,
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

    /// Send a GET request to the API endpoint `path` with the `query`
    /// parameters, and parse the answer.
    pub async fn get<T>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Box<dyn Error>>
    where
        T: for<'de> Deserialize<'de>,
    {
        self.send(Method::GET, path, query, None).await
    }
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    /// Flavor of the tests.
    const FLAVOR: Flavor = Flavor {
        url_variable: "RT_TEST_API_URL",
        auth_scheme: "Bearer",
        headers: &[],
        rate_limit_remaining: "x-ratelimit-remaining",
        rate_limit_reset: "x-ratelimit-reset",
    };

    #[test]
    fn rate_limit_is_explained() {
        let mut headers = HeaderMap::new();
        headers.insert("x-ratelimit-remaining", HeaderValue::from_static("0"));
        headers.insert(
            "x-ratelimit-reset",
            HeaderValue::from_static("1767225600"),
        );

        let message = describe_failure(
            &FLAVOR,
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
            &FLAVOR,
            StatusCode::NOT_FOUND,
            &HeaderMap::new(),
            r#"{"message": "Not Found"}"#,
            true,
        );

        assert!(message.contains("Not Found"), "{message}");
        assert!(message.contains("cannot access it"), "{message}");
    }
}
