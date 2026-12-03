//! Store of the tokens obtained by logging in, in `tokens.toml` in the state
//! directory of rt. rt owns this file: it rewrites it whole when a token is
//! added or renewed, unlike `secrets.toml` which the user writes.
use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::path::PathBuf;

use super::LoginToken;

/// The stored tokens, by name.
#[derive(Debug, Default)]
pub struct TokenStore {
    /// Path of the file.
    path: PathBuf,
    /// The tokens, by name.
    tokens: BTreeMap<String, LoginToken>,
}

/// The store, locked against the other rt processes until dropped, so that
/// a token is renewed by one process only.
pub struct LockedTokenStore {
    /// The locked file, unlocked when closed.
    _lock: File,
    /// The store, read once locked.
    pub store: TokenStore,
}

/// Path of the state directory of rt from the values of the
/// `XDG_STATE_HOME` and `HOME` environment variables.
///
/// As required by the XDG Base Directory specification, an empty or relative
/// `XDG_STATE_HOME` is ignored.
fn state_dir_from(
    xdg_state_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, Box<dyn Error>> {
    let base = match xdg_state_home.map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => dir,
        _ => PathBuf::from(home.filter(|home| !home.is_empty()).ok_or(
            "cannot locate the state directory, neither XDG_STATE_HOME nor \
             HOME environment variables are set",
        )?)
        .join(".local/state"),
    };

    Ok(base.join("repo-tree"))
}

impl TokenStore {
    /// Path of the store.
    pub fn path() -> Result<PathBuf, Box<dyn Error>> {
        Ok(state_dir_from(
            std::env::var_os("XDG_STATE_HOME"),
            std::env::var_os("HOME"),
        )?
        .join("tokens.toml"))
    }

    /// Read the store at `path`. A missing file is an empty store.
    fn read(path: &Path) -> Result<Self, Box<dyn Error>> {
        let tokens = if path.is_file() {
            toml::from_str(&fs::read_to_string(path)?).map_err(|err| {
                format!("Unable to parse {}: {err}", path.display())
            })?
        } else {
            BTreeMap::new()
        };

        Ok(Self {
            path: path.to_path_buf(),
            tokens,
        })
    }

    /// Load the store, without locking it.
    pub fn load() -> Result<Self, Box<dyn Error>> {
        Self::read(&Self::path()?)
    }

    /// Lock the store against the other rt processes, then load it.
    pub fn lock() -> Result<LockedTokenStore, Box<dyn Error>> {
        let path = Self::path()?;
        let dir = path.parent().expect("the store is in the state directory");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|err| {
                format!("Unable to create {}: {err}", dir.display())
            })?;
        let lock_path = dir.join("tokens.lock");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(&lock_path)
            .map_err(|err| {
                format!("Unable to open {}: {err}", lock_path.display())
            })?;
        lock.lock().map_err(|err| {
            format!("Unable to lock {}: {err}", lock_path.display())
        })?;

        Ok(LockedTokenStore {
            _lock: lock,
            store: Self::read(&path)?,
        })
    }

    /// Get a token from its name.
    pub fn get(&self, name: &str) -> Option<&LoginToken> {
        self.tokens.get(name)
    }

    /// Add or replace a token.
    pub fn insert(&mut self, name: &str, token: LoginToken) {
        self.tokens.insert(name.to_string(), token);
    }
}

impl LockedTokenStore {
    /// Unlock the store.
    pub fn into_store(self) -> TokenStore {
        self.store
    }

    /// Write the store, only readable by the user, replacing the file
    /// atomically.
    pub fn save(&self) -> Result<(), Box<dyn Error>> {
        let path = &self.store.path;
        let tmp = path.with_extension("toml.rt-tmp");
        let content = toml::to_string(&self.store.tokens)?;
        let error = |err: std::io::Error| {
            format!("Unable to write {}: {err}", path.display())
        };

        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(error)?;
        file.write_all(content.as_bytes()).map_err(error)?;
        file.sync_all().map_err(error)?;
        fs::rename(&tmp, path).map_err(error)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_dir_prefers_xdg_state_home() {
        assert_eq!(
            state_dir_from(Some("/xdg".into()), Some("/home/user".into()))
                .expect("valid"),
            PathBuf::from("/xdg/repo-tree")
        );
    }

    #[test]
    fn state_dir_falls_back_to_home() {
        let expected = PathBuf::from("/home/user/.local/state/repo-tree");

        assert_eq!(
            state_dir_from(None, Some("/home/user".into())).expect("valid"),
            expected
        );
        assert_eq!(
            state_dir_from(Some("state".into()), Some("/home/user".into()))
                .expect("valid"),
            expected
        );
        assert!(state_dir_from(None, None).is_err());
    }
}
