//! Execute Jujutsu command.

use std::error::Error;
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::process::Output;

use which::which;

use crate::error::CommandError;

/// Manage the execution of a Jujutsu command.
pub struct JujutsuCommand {
    /// Actual command.
    command: Command,
}

impl JujutsuCommand {
    /// Create a new global Jujutsu command.
    pub fn global() -> Result<Self, which::Error> {
        Self::new_command().map(|mut command| {
            command.current_dir(std::env::home_dir().unwrap());
            Self { command }
        })
    }

    /// Create a new Jujutsu command to run in a specific repository. The
    /// repository will not be snapshot.
    ///
    /// Like all the repository commands, it runs from the repository directory
    /// as jj fails when started from a directory which does not exist anymore,
    /// such as a workspace we just removed.
    pub fn repo<P: AsRef<Path>>(repository: P) -> Result<Self, which::Error> {
        Self::new_command().map(|mut command| {
            command
                .current_dir(&repository)
                .arg("--repository")
                .arg(repository.as_ref())
                .arg("--ignore-working-copy");
            Self { command }
        })
    }

    /// Create a new Jujutsu command to run in a specific repository. Where jj
    /// is allowed to snapshot the repository.
    pub fn repo_with_snapshot<P: AsRef<Path>>(
        repository: P,
    ) -> Result<Self, which::Error> {
        Self::new_command().map(|mut command| {
            command
                .current_dir(&repository)
                .arg("--repository")
                .arg(repository.as_ref());
            Self { command }
        })
    }

    /// Create a new Jujutsu command to run in a specific repository as
    /// [`Self::repo`], without the user configuration: a revset then means
    /// the same whatever aliases the user has. The configuration of the
    /// repository, such as its `trunk()`, still applies.
    pub fn repo_without_user_config<P: AsRef<Path>>(
        repository: P,
    ) -> Result<Self, which::Error> {
        let mut ret = Self::repo(repository)?;
        ret.command.env("JJ_CONFIG", "/dev/null");
        Ok(ret)
    }

    /// Instantiate a new jj command.
    fn new_command() -> Result<Command, which::Error> {
        which("jj").map(Command::new)
    }

    /// See [`Command::arg()`]
    pub fn arg<S: AsRef<OsStr>>(&mut self, arg: S) -> &mut Self {
        self.command.arg(arg);
        self
    }

    /// Execute the command.
    fn exec(&mut self) -> Result<Output, Box<dyn Error>> {
        let output = self.command.output()?;
        let status = output.status;
        if status.success() {
            Ok(output)
        } else {
            Err(Box::new(CommandError::new(
                &self.command,
                status,
                Some(output),
            )))
        }
    }

    /// Get the output lines of the command.
    pub fn output_lines(&mut self) -> Result<Vec<String>, Box<dyn Error>> {
        let output = self.exec()?;
        Ok(String::from_utf8(output.stdout)?
            .split('\n')
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect())
    }

    /// Get the output of the command.
    pub fn output(&mut self) -> Result<String, Box<dyn Error>> {
        let output = self.exec()?;

        // Only the final new line is not part of the output: the empty lines
        // are, such as in a multi-line value of the configuration.
        Ok(String::from_utf8(output.stdout)?
            .trim_suffix('\n')
            .to_string())
    }

    /// Execute the command and check that it succeeds.
    pub fn status(&mut self) -> Result<(), Box<dyn Error>> {
        self.exec().map(|_| ())
    }
}
