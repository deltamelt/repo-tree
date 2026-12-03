//! Configuration of allowed repository locations outside the repository tree.
use std::hash::Hash;
use std::path::Path;
use std::path::PathBuf;

use globset::Glob;
use serde::Deserialize;
use serde::Serialize;

/// Configuration regarding allowed repository locations.
#[derive(Serialize, Deserialize, Hash, PartialEq)]
#[serde(default)]
pub struct RepositoryLocation {
    /// List of glob patterns, any repositories path matching one of the
    /// defined pattern will be allowed to live outside the repo tree. No
    /// warning message will be printed when the prompt run.
    #[serde(default = "RepositoryLocation::default_ignore")]
    pub ignore: Vec<Glob>,
    /// List of glob pattern to extend the ignore configuration value.
    pub extend_ignore: Vec<Glob>,
}

impl RepositoryLocation {
    /// Default value for the ignore value of the `RepositoryLocation` struct.
    fn default_ignore() -> Vec<Glob> {
        ["/tmp/**", "**/.*/**"]
            .into_iter()
            .map(|v| {
                Glob::new(v)
                    .expect("Hardcoded values should be valid glob patterns.")
            })
            .collect()
    }

    /// Get the patterns which can only match paths within `root`, where
    /// ignoring does not apply: their fixed leading directories are within
    /// it.
    pub fn patterns_within(&self, root: &Path) -> Vec<&Glob> {
        self.ignore
            .iter()
            .chain(self.extend_ignore.iter())
            .filter(|glob| literal_prefix(glob.glob()).starts_with(root))
            .collect()
    }

    /// Find out if a repository located at the specified path should be
    /// ignored as being a badly located repository due to not being within the
    /// repo tree.
    pub fn should_be_ignored(&self, path: &Path) -> bool {
        path.to_str().is_some_and(|path| {
            self.ignore
                .iter()
                .chain(self.extend_ignore.iter())
                .any(|glob| glob.compile_matcher().is_match(path))
        })
    }
}

impl Default for RepositoryLocation {
    fn default() -> Self {
        Self {
            ignore: Self::default_ignore(),
            extend_ignore: Vec::new(),
        }
    }
}

/// Get the leading directories of a glob pattern without any wildcard.
fn literal_prefix(pattern: &str) -> PathBuf {
    Path::new(pattern)
        .components()
        .take_while(|component| {
            !component
                .as_os_str()
                .to_string_lossy()
                .contains(['*', '?', '[', '{', '\\'])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_prefix_stops_at_the_first_wildcard() {
        assert_eq!(literal_prefix("/tmp/**"), Path::new("/tmp"));
        assert_eq!(literal_prefix("/a/b*/c"), Path::new("/a"));
        assert_eq!(literal_prefix("/a/{b,c}"), Path::new("/a"));
        assert_eq!(literal_prefix("**/.*/**"), Path::new(""));
        assert_eq!(literal_prefix("/a/b"), Path::new("/a/b"));
    }

    #[test]
    fn patterns_within_the_root() {
        let location = RepositoryLocation {
            ignore: vec![Glob::new("/tmp/**").expect("valid glob")],
            extend_ignore: vec![
                Glob::new("/home/user/work/agent/**").expect("valid glob"),
                Glob::new("/home/user/**").expect("valid glob"),
                Glob::new("**/.*/**").expect("valid glob"),
            ],
        };

        assert_eq!(
            location
                .patterns_within(Path::new("/home/user/work"))
                .iter()
                .map(|glob| glob.glob())
                .collect::<Vec<_>>(),
            ["/home/user/work/agent/**"]
        );
    }
}
