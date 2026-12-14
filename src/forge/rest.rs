//! Client of the REST APIs of the forges: the requests, their
//! authentication, and the explanation of their failures.
use std::error::Error;
use std::time::Duration;

use jiff::Timestamp;
use reqwest::Method;
use reqwest::StatusCode;
use reqwest::Url;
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

/// Most pages followed when listing, so that a misbehaving server cannot
/// keep rt busy for ever.
const MAX_PAGES: usize = 1000;

/// Time after which a request is given up, so that a stalled connection
/// does not block rt.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Time after which giving up connecting to the forge.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Parse the body of the answer of `url`.
fn parse_answer<T>(url: &str, body: &str) -> Result<T, Box<dyn Error>>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_str(body).map_err(|err| {
        format!("Unexpected answer of {url}: {err}: {body}").into()
    })
}

/// Get the URL of the next page from the `Link` header of an answer.
fn next_page(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(reqwest::header::LINK)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .find_map(|link| {
            let (url, params) = link.split_once(';')?;
            params
                .split(';')
                .any(|param| {
                    let param = param.trim().replace(' ', "");
                    param == "rel=\"next\"" || param == "rel=next"
                })
                .then(|| {
                    url.trim()
                        .trim_start_matches('<')
                        .trim_end_matches('>')
                        .to_string()
                })
        })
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
                .timeout(REQUEST_TIMEOUT)
                .connect_timeout(CONNECT_TIMEOUT)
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

        parse_answer(&url, &self.send_url(method, &url, query, body).await?.1)
    }

    /// Send a `method` request to `url`, and get the headers and the body of
    /// the successful answer.
    async fn send_url(
        &self,
        method: Method,
        url: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<(HeaderMap, String), Box<dyn Error>> {
        let mut request = self.client.request(method, url).query(query);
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

        Ok((headers, body))
    }

    /// Send a GET request to the API endpoint `path` with the `query`
    /// parameters, and parse the list of the answer, then the lists of the
    /// pages the `Link` header of the answers announces.
    pub async fn get_paginated<T>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, Box<dyn Error>>
    where
        T: for<'de> Deserialize<'de>,
    {
        let mut url = format!("{}/{path}", self.base_url);
        let mut query = query;
        let mut items = Vec::new();

        for _ in 0..MAX_PAGES {
            let (headers, body) =
                self.send_url(Method::GET, &url, query, None).await?;
            items.extend(parse_answer::<Vec<T>>(&url, &body)?);

            let Some(next) = next_page(&headers) else {
                return Ok(items);
            };
            if !self.is_own_url(&next) {
                return Err(format!(
                    "Refusing to follow the next page {next}, it is not \
                     served by {}",
                    self.base_url
                )
                .into());
            }
            // The next URL carries the query.
            url = next;
            query = &[];
        }

        Err(format!("More than {MAX_PAGES} pages of {path}").into())
    }

    /// Find out if `url` is served by the same host as the API, so that the
    /// token is not sent anywhere else.
    fn is_own_url(&self, url: &str) -> bool {
        match (Url::parse(url), Url::parse(&self.base_url)) {
            (Ok(url), Ok(base)) => {
                url.scheme() == base.scheme()
                    && url.host_str() == base.host_str()
                    && url.port_or_known_default()
                        == base.port_or_known_default()
            }
            _ => false,
        }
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
    fn next_page_is_found() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "link",
            HeaderValue::from_static(
                "<https://h/orgs/o/repos?page=1>; rel=\"prev\", \
                 <https://h/orgs/o/repos?page=3>; rel=\"next\", \
                 <https://h/orgs/o/repos?page=9>; rel=\"last\"",
            ),
        );
        assert_eq!(
            next_page(&headers).as_deref(),
            Some("https://h/orgs/o/repos?page=3")
        );

        headers.insert(
            "link",
            HeaderValue::from_static("<https://h/x?page=1>; rel=\"prev\""),
        );
        assert_eq!(next_page(&headers), None);
        assert_eq!(next_page(&HeaderMap::new()), None);
    }

    #[test]
    fn only_own_urls_are_followed() {
        let api = RestApi::new(&FLAVOR, "https://api.test/v3".into(), None)
            .expect("client");

        assert!(api.is_own_url("https://api.test/v3/orgs?page=2"));
        assert!(!api.is_own_url("https://evil.test/v3/orgs?page=2"));
        assert!(!api.is_own_url("http://api.test/v3/orgs?page=2"));
        assert!(!api.is_own_url("garbage"));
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
