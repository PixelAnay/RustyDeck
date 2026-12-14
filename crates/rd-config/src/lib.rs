//! Settings and layout files for `RustyDeck`.
//!
//! TOML files are edited with `toml_edit` so comments survive a save. Every file carries
//! `schema = <n>`, is migrated on load, written atomically, and has a content revision used
//! for compare-and-set saves. A file that fails to parse never replaces the last good copy.

mod error;
mod migrate;
mod paths;
mod store;
mod watch;

pub use error::ConfigError;
pub use migrate::{Migrations, Step};
pub use paths::ConfigPaths;
pub use store::{atomic_write, revision_of, ConfigStore, Loaded};
pub use watch::{ChangeEvent, ConfigWatcher, NotifyWatcher, WatchHandle};
