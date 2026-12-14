//! Shared core types for `RustyDeck`: validated ids, capabilities, errors and the clock trait.

mod capability;
mod clock;
mod error;
mod id;

pub use capability::{Capability, Support, Unavailable};
pub use clock::{Clock, ManualClock, SystemClock};
pub use error::{IdError, IdKind};
pub use id::{ActionId, CapabilityId, TopicId};
