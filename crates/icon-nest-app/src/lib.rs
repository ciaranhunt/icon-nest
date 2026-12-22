//! Testable command-line behavior for the main `icon-nest` binary.

pub mod cli;
pub mod restore;

pub use cli::{AppMode, CliError, VERSION, parse_args, usage, version_line};
pub use restore::{restore_without_ui, session_status_for_restore};
