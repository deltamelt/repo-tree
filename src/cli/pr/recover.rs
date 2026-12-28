//! Recovery of the input of a `gh pr create` which failed: `gh` saves it in
//! a temporary file, to give back with `--recover`.
use std::env;
use std::fs;
use std::io::IsTerminal;
use std::io::stderr;
use std::io::stdin;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;

use crate::ui::Ui;
use crate::ui_info;
use crate::ui_warning;

/// Input saved by a `gh pr create` which failed.
struct SavedInput {
    /// File it is saved in.
    path: PathBuf,
    /// When it was saved.
    modified: SystemTime,
    /// Title of the pull request, if one was typed.
    title: Option<String>,
}

/// What to do of a saved input.
#[derive(Debug, PartialEq, Eq)]
enum Choice {
    /// Create the pull request from it.
    Resume,
    /// Delete it.
    Discard,
    /// Leave it as it is.
    Ignore,
}

/// Load a file of the temporary directory, if it is the saved input of a pull
/// request.
fn load(path: PathBuf) -> Option<SavedInput> {
    let name = path.file_name()?.to_str()?;
    if !name.starts_with("gh") || path.extension()? != "json" {
        return None;
    }

    let data: Value =
        serde_json::from_str(&fs::read_to_string(&path).ok()?).ok()?;
    if data.get("title").is_none() && data.get("body").is_none() {
        return None;
    }

    Some(SavedInput {
        modified: fs::metadata(&path).ok()?.modified().ok()?,
        title: data
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .map(ToString::to_string),
        path,
    })
}

/// Find the saved inputs in `directory`, the newest first.
fn find(directory: &Path) -> Vec<SavedInput> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut ret: Vec<SavedInput> = entries
        .flatten()
        .filter_map(|entry| load(entry.path()))
        .collect();

    ret.sort_by_key(|input| std::cmp::Reverse(input.modified));
    ret
}

/// Parse the answer to the question about a saved input. `None` if it is
/// none of the choices.
fn parse_choice(answer: &str) -> Option<Choice> {
    match answer.trim() {
        "resume" => Some(Choice::Resume),
        "discard" => Some(Choice::Discard),
        "" | "ignore" => Some(Choice::Ignore),
        _ => None,
    }
}

/// Ask what to do of the saved input. Failing to read the answer ignores it.
fn ask(ui: &Ui<'_>) -> Choice {
    loop {
        ui.info("Resume it? [resume/discard/ignore] (ignore)");
        let mut answer = String::new();
        if stdin().read_line(&mut answer).is_err() {
            return Choice::Ignore;
        }
        if let Some(choice) = parse_choice(&answer) {
            return choice;
        }
        ui.error("Please answer one of the choices");
    }
}

/// Look for the input saved by a `gh pr create` which failed, and ask whether
/// to resume from it. Get the file to give to `gh pr create --recover`, if
/// any. Without a terminal to ask on, there is none.
pub fn choose(ui: &Ui<'_>) -> Option<String> {
    if !stdin().is_terminal() || !stderr().is_terminal() {
        return None;
    }

    let inputs = find(&env::temp_dir());
    let newest = inputs.first()?;
    let saved = Timestamp::try_from(newest.modified).map_or_else(
        |_| "unknown".to_string(),
        |time| {
            time.to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string()
        },
    );

    ui_warning!(
        ui,
        "A previous `gh pr create` failed, maybe for another branch:\n  \
         file:  {}\n  title: {}\n  saved: {saved}",
        newest.path.display(),
        newest.title.as_deref().unwrap_or("(no title)"),
    );
    if inputs.len() > 1 {
        ui_info!(
            ui,
            "There are {} older ones, which discard removes too",
            inputs.len() - 1
        );
    }

    match ask(ui) {
        Choice::Resume => Some(newest.path.display().to_string()),
        Choice::Discard => {
            for input in &inputs {
                let path = input.path.display();
                match fs::remove_file(&input.path) {
                    Ok(()) => ui_info!(ui, "Removed {path}"),
                    Err(err) => {
                        ui_warning!(ui, "Unable to remove {path}: {err}");
                    }
                }
            }
            None
        }
        Choice::Ignore => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_saved_inputs_are_found_the_newest_first() {
        let tmp = tempfile::tempdir().expect("temporary directory");
        for (name, content, age) in [
            ("gh1.json", r#"{"title": "Old", "body": ""}"#, 20),
            ("gh2.json", r#"{"title": "", "body": "New"}"#, 10),
            ("gh3.json", r#"{"other": 1}"#, 0),
            ("gh4.json", "not JSON", 0),
            ("gh5.txt", r#"{"title": "Text"}"#, 0),
            ("other.json", r#"{"title": "Other"}"#, 0),
        ] {
            let path = tmp.path().join(name);
            fs::write(&path, content).expect("written");
            fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| {
                    file.set_modified(
                        SystemTime::now() - std::time::Duration::from_secs(age),
                    )
                })
                .expect("modification time set");
        }

        let titles: Vec<Option<String>> = find(tmp.path())
            .into_iter()
            .map(|input| input.title)
            .collect();

        assert_eq!(titles, vec![None, Some("Old".to_string())]);
    }

    #[test]
    fn answers() {
        assert_eq!(parse_choice("resume\n"), Some(Choice::Resume));
        assert_eq!(parse_choice("discard"), Some(Choice::Discard));
        assert_eq!(parse_choice("\n"), Some(Choice::Ignore));
        assert_eq!(parse_choice("y"), None);
    }
}
