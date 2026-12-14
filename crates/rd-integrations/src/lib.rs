//! Wave 1 integrations (BLUEPRINT M10): Home Assistant, MQTT, OBS, GitHub (`gh`), calendar (ICS) and feeds.
//!
//! The crate has no dependency on the agent. Each module offers a client that returns plain
//! serializable values (the topic payloads documented in `docs/topics-m10.md`) and, where it
//! applies, a typed action entry point. The agent wires them into its `Source` and action
//! registry, demand-driven: nothing here starts a task or opens a connection by itself.

#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::semicolon_if_nothing_returned,
    clippy::if_not_else,
    clippy::match_same_arms,
    clippy::case_sensitive_file_extension_comparisons
)]

pub mod calendar;
pub mod error;
pub mod feeds;
pub mod github;
pub mod ha;
pub mod mqtt;
pub mod net;
pub mod obs;
pub mod rrule;
pub mod secrets;

pub use error::IntegrationError;
