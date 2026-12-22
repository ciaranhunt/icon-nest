//! Recovery guard logic shared by the watchdog binary and contract tests.
//!
//! This crate never depends on GPUI. It can recover native desktop icons even
//! when the main application cannot initialize its UI.

pub mod cli;
pub mod restore;

pub use cli::{GuardCliError, GuardMode, parse_args, usage, version_line};
pub use restore::{
    GuardRestoreOutcome, RestoreError, RestorePolicy, restore_from_session_file, run_watchdog,
};
