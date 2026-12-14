use crate::id::CapabilityId;
use serde::{Deserialize, Serialize};

/// Whether a capability works on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Support {
    Supported,
    Unsupported { reason: String },
}

/// Something the agent can do on this OS and machine, reported to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub id: CapabilityId,
    #[serde(flatten)]
    pub support: Support,
}

impl Capability {
    #[must_use]
    pub fn supported(id: CapabilityId) -> Self {
        Self {
            id,
            support: Support::Supported,
        }
    }

    #[must_use]
    pub fn unsupported(id: CapabilityId, reason: impl Into<String>) -> Self {
        Self {
            id,
            support: Support::Unsupported {
                reason: reason.into(),
            },
        }
    }

    #[must_use]
    pub fn is_supported(&self) -> bool {
        matches!(self.support, Support::Supported)
    }

    /// The reason text when unsupported.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match &self.support {
            Support::Supported => None,
            Support::Unsupported { reason } => Some(reason),
        }
    }
}

/// Why a topic has no value. The code is what `gone.reason` carries on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Unavailable {
    NotSupported { detail: String },
    NeedsSetup { detail: String },
    Error { detail: String },
    Permission { detail: String },
}

impl Unavailable {
    /// Wire code used by `gone.reason`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Unavailable::NotSupported { .. } => "not_supported",
            Unavailable::NeedsSetup { .. } => "needs_setup",
            Unavailable::Error { .. } => "error",
            Unavailable::Permission { .. } => "permission",
        }
    }

    #[must_use]
    pub fn detail(&self) -> &str {
        match self {
            Unavailable::NotSupported { detail }
            | Unavailable::NeedsSetup { detail }
            | Unavailable::Error { detail }
            | Unavailable::Permission { detail } => detail,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> CapabilityId {
        CapabilityId::new(s).unwrap()
    }

    #[test]
    fn supported_round_trips() {
        let c = Capability::supported(id("media.control"));
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(s, r#"{"id":"media.control","status":"supported"}"#);
        assert_eq!(serde_json::from_str::<Capability>(&s).unwrap(), c);
        assert!(c.is_supported());
        assert_eq!(c.reason(), None);
    }

    #[test]
    fn unsupported_carries_reason() {
        let c = Capability::unsupported(id("audio.perApp"), "needs PipeWire");
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(
            s,
            r#"{"id":"audio.perApp","status":"unsupported","reason":"needs PipeWire"}"#
        );
        assert_eq!(serde_json::from_str::<Capability>(&s).unwrap(), c);
        assert_eq!(c.reason(), Some("needs PipeWire"));
        assert!(!c.is_supported());
    }

    #[test]
    fn capability_rejects_bad_id() {
        assert!(
            serde_json::from_str::<Capability>(r#"{"id":"Bad","status":"supported"}"#).is_err()
        );
    }

    #[test]
    fn unavailable_codes() {
        let u = Unavailable::NeedsSetup {
            detail: "install helper".into(),
        };
        assert_eq!(u.code(), "needs_setup");
        assert_eq!(u.detail(), "install helper");
        assert_eq!(
            Unavailable::Permission {
                detail: String::new()
            }
            .code(),
            "permission"
        );
        assert_eq!(
            Unavailable::NotSupported {
                detail: String::new()
            }
            .code(),
            "not_supported"
        );
        assert_eq!(
            Unavailable::Error {
                detail: String::new()
            }
            .code(),
            "error"
        );
    }
}
