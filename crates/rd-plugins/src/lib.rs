//! `RustyDeck` plugins: store, providers (declarative, command, process), approvals.

#![allow(clippy::many_single_char_names)]

pub mod ai;
pub mod approvals;
pub mod bus;
pub mod declarative;
pub mod error;
pub mod jsonpath;
#[cfg(windows)]
pub mod keyring_store;
pub mod manager;
pub mod manifest;
pub mod process;
pub mod runner;
pub mod store;

pub use error::PluginError;
