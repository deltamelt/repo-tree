//! The different host configuration.
use std::collections::BTreeMap;

use serde::Deserialize;
use serde::Serialize;

use super::tree_category::TreeCategory;
use crate::colors::Color;
use crate::colors::ColoredText;
use crate::forge::Forge;

/// Information on a host.
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub struct HostInfo {
    /// Associated forge.
    pub forge: Option<Forge>,
    /// Client ID of the OAuth app `rt identity login` logs in with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_client_id: Option<String>,
}

/// Configuration of a remote host.
#[derive(Serialize, Deserialize, Debug)]
pub struct RemoteHost {
    /// Tree category information.
    #[serde(flatten)]
    pub category: TreeCategory,
    /// Host information.
    #[serde(flatten)]
    pub info: HostInfo,
}

/// A group of host as map indexed by the URL base of the host.
pub type RemoteHosts = BTreeMap<String, RemoteHost>;

/// Obtain the default host to add to the configuration if they are not already
/// configured by the user.
pub fn default_remote_hosts() -> RemoteHosts {
    [
        (
            "github.com",
            "github",
            "",
            Color::white(),
            Some(Forge::GitHub),
        ),
        (
            "gitlab.com",
            "gitlab",
            "󰮠",
            Color::ansi_color(166),
            Some(Forge::GitLab),
        ),
        ("git.kernel.org", "kernel", "", Color::white(), None),
        (
            "bitbucket.org",
            "bitbucket",
            "",
            Color::blue(),
            Some(Forge::Bitbucket),
        ),
        (
            "codeberg.org",
            "codeberg",
            "",
            Color::blue(),
            Some(Forge::Forgejo),
        ),
    ]
    .into_iter()
    .map(|(url, name, repr_text, repr_color, forge)| {
        (
            url.to_string(),
            RemoteHost {
                category: TreeCategory::new(
                    name.to_string(),
                    None,
                    ColoredText::new(repr_text, repr_color),
                ),
                info: HostInfo {
                    forge,
                    oauth_client_id: None,
                },
            },
        )
    })
    .collect()
}

/// Configuration when having to handle an unknown host (unknown from the
/// configuration).
#[derive(Deserialize, Serialize, Hash, PartialEq, Debug)]
#[serde(default)]
pub struct UnknownHost {
    /// Short representation to use if the host is unknown.
    #[serde(default = "UnknownHost::default_repr")]
    pub repr: ColoredText,
}

impl UnknownHost {
    /// Default value for UnknownHost.repr.
    fn default_repr() -> ColoredText {
        ColoredText::new("", Color::red())
    }
}

impl Default for UnknownHost {
    fn default() -> Self {
        Self {
            repr: Self::default_repr(),
        }
    }
}
