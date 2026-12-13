//! Read and write the configuration of a Jujutsu repository.
use std::error::Error;
use std::path::Path;

use super::super::identity::ConfigChange;
use super::super::identity::ConfigValue;
use super::super::identity::changes;
use super::super::identity::jujutsu_settings;
use super::command::JujutsuCommand;
use crate::config::ResolvedIdentity;

/// Read the configuration set at the repository level.
fn repo_config(repo_path: &Path) -> Result<toml::Table, Box<dyn Error>> {
    // The listing is made of `dotted.key = value` lines, which is TOML.
    let output = JujutsuCommand::repo(repo_path)?
        .arg("config")
        .arg("list")
        .arg("--repo")
        .output()?;

    Ok(output.parse::<toml::Table>().map_err(|err| {
        format!("Unable to parse the Jujutsu repository configuration: {err}")
    })?)
}

/// Get a value from a configuration table, from its dotted key.
fn get(table: &toml::Table, key: &str) -> Option<ConfigValue> {
    let mut parts = key.split('.');
    let mut value = table.get(parts.next()?)?;

    for part in parts {
        value = value.as_table()?.get(part)?;
    }

    Some(match value {
        toml::Value::String(value) => ConfigValue::String(value.clone()),
        toml::Value::Boolean(value) => ConfigValue::Bool(*value),
        other => ConfigValue::String(other.to_string()),
    })
}

/// Format a value the way Jujutsu parses it, as TOML: a name like `true`
/// must stay a string.
fn toml_value(value: &ConfigValue) -> String {
    match value {
        ConfigValue::String(value) => {
            toml::Value::String(value.clone()).to_string()
        }
        ConfigValue::Bool(value) => value.to_string(),
    }
}

/// Get the `--config` arguments setting the identity for a single command.
/// The keys to unset have no argument: the command has no repository
/// configuration yet.
pub fn config_args(identity: &ResolvedIdentity) -> Vec<String> {
    jujutsu_settings(identity)
        .iter()
        .filter_map(|(key, value)| {
            value
                .as_ref()
                .map(|value| format!("{key}={}", toml_value(value)))
        })
        .collect()
}

/// Get the configuration changes the repository needs to use the identity.
pub fn identity_changes(
    repo_path: &Path,
    identity: &ResolvedIdentity,
) -> Result<Vec<ConfigChange>, Box<dyn Error>> {
    let config = repo_config(repo_path)?;

    Ok(changes("jj", jujutsu_settings(identity), |key, _| {
        get(&config, key)
    }))
}

/// Apply configuration changes at the repository level.
pub fn apply(
    repo_path: &Path,
    changes: &[ConfigChange],
) -> Result<(), Box<dyn Error>> {
    for change in changes {
        let mut command = JujutsuCommand::repo(repo_path)?;
        command.arg("config");

        match &change.expected {
            Some(value) => {
                command
                    .arg("set")
                    .arg("--repo")
                    .arg(change.key)
                    .arg(toml_value(value));
            }
            None => {
                command.arg("unset").arg("--repo").arg(change.key);
            }
        }

        command.status()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_dotted_keys() {
        let table: toml::Table = concat!(
            "user.name = \"Name\"\n",
            "revsets.git-sign-on-push = \"none()\"\n",
            "ui.paginate = false\n",
        )
        .parse()
        .expect("valid TOML");

        assert_eq!(
            get(&table, "user.name"),
            Some(ConfigValue::String("Name".to_string()))
        );
        assert_eq!(
            get(&table, "revsets.git-sign-on-push"),
            Some(ConfigValue::String("none()".to_string()))
        );
        assert_eq!(get(&table, "ui.paginate"), Some(ConfigValue::Bool(false)));
        assert_eq!(get(&table, "user.email"), None);
        assert_eq!(get(&table, "user.name.first"), None);
    }

    #[test]
    fn multi_line_values_keep_their_empty_lines() {
        let dir = tempfile::tempdir().expect("cannot create directory");
        JujutsuCommand::global()
            .expect("jj is installed")
            .arg("git")
            .arg("init")
            .arg("--quiet")
            .arg(dir.path())
            .status()
            .expect("cannot create the repository");
        JujutsuCommand::repo(dir.path())
            .expect("jj is installed")
            .arg("config")
            .arg("set")
            .arg("--repo")
            .arg("test.text")
            .arg("a\n\nb")
            .status()
            .expect("cannot set the configuration");

        let table = repo_config(dir.path()).expect("valid configuration");

        assert_eq!(
            get(&table, "test.text"),
            Some(ConfigValue::String("a\n\nb".to_string()))
        );
    }

    #[test]
    fn values_are_toml() {
        assert_eq!(
            toml_value(&ConfigValue::String("true".to_string())),
            "\"true\""
        );
        assert_eq!(toml_value(&ConfigValue::Bool(true)), "true");
    }
}
