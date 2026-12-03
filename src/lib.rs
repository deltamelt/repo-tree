//! Repo tree - rt: local repository manager.
#![warn(missing_docs)]
#![warn(clippy::pedantic)]
#![warn(clippy::missing_docs_in_private_items)]

mod cli;
mod colors;
mod config;
mod error;
mod forge;
mod oauth;
mod prompt;
mod repo_id;
mod repo_state;
mod repo_tree;
mod repository;
mod resolve;
mod secrets;
#[cfg(test)]
mod test_utils;
mod tree_space;
mod ui;
mod utils;
mod version_control_system;

pub use cli::run;
