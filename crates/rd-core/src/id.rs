use crate::error::{IdError, IdKind};
use serde::{Deserialize, Serialize};
use std::fmt;

const MAX_LEN: usize = 96;
const MAX_SEGMENTS: usize = 6;

/// Case rule for the characters after the first letter of a segment.
#[derive(Clone, Copy)]
enum Case {
    /// Topics and capabilities: `[a-z0-9_-]` only.
    Lower,
    /// Actions: letters of either case (camelCase such as `media.playPause`), digits, `_`, `-`.
    Camel,
}

fn validate(s: &str, kind: IdKind, case: Case) -> Result<(), IdError> {
    if s.is_empty() {
        return Err(IdError::Empty { kind });
    }
    if s.len() > MAX_LEN {
        return Err(IdError::TooLong { kind, max: MAX_LEN });
    }
    let mut count = 0;
    for seg in s.split('.') {
        count += 1;
        if count > MAX_SEGMENTS {
            return Err(IdError::TooManySegments {
                kind,
                max: MAX_SEGMENTS,
            });
        }
        let Some(first) = seg.chars().next() else {
            return Err(IdError::EmptySegment { kind });
        };
        if !first.is_ascii_lowercase() {
            return Err(IdError::BadStart {
                kind,
                segment: seg.to_string(),
            });
        }
        for ch in seg.chars() {
            let ok = match case {
                Case::Lower => {
                    ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-'
                }
                Case::Camel => ch.is_ascii_alphanumeric() || ch == '_' || ch == '-',
            };
            if !ok {
                return Err(IdError::BadChar { kind, ch });
            }
        }
    }
    Ok(())
}

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident, $kind:expr, $case:expr) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn new(s: impl Into<String>) -> Result<Self, IdError> {
                let s = s.into();
                validate(&s, $kind, $case)?;
                Ok(Self(s))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Dot-separated segments.
            pub fn segments(&self) -> impl Iterator<Item = &str> {
                self.0.split('.')
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(s: String) -> Result<Self, IdError> {
                Self::new(s)
            }
        }

        impl std::str::FromStr for $name {
            type Err = IdError;
            fn from_str(s: &str) -> Result<Self, IdError> {
                Self::new(s)
            }
        }

        impl From<$name> for String {
            fn from(v: $name) -> String {
                v.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type!(
    /// A data topic such as `sys.cpu` or `plugin.weather.now`. Lowercase only.
    TopicId,
    IdKind::Topic,
    Case::Lower
);
id_type!(
    /// An action such as `media.playPause`. Segments start lowercase, camelCase allowed.
    ActionId,
    IdKind::Action,
    Case::Camel
);
id_type!(
    /// A capability such as `audio.perApp` or `sys.gpu.nvidia`. Same rules as actions.
    CapabilityId,
    IdKind::Capability,
    Case::Camel
);

impl TopicId {
    /// True for topics owned by a plugin (`plugin.<id>.<topic>`).
    #[must_use]
    pub fn is_plugin(&self) -> bool {
        self.0.starts_with("plugin.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_blueprint_ids() {
        for s in ["sys.cpu", "media.now", "layout", "plugin.my-weather.now_1"] {
            assert_eq!(TopicId::new(s).unwrap().as_str(), s);
        }
        for s in ["media.playPause", "shortcut.run", "wake"] {
            assert!(ActionId::new(s).is_ok(), "{s}");
        }
        assert!(CapabilityId::new("audio.perApp").is_ok());
        assert!(CapabilityId::new("sys.gpu.nvidia").is_ok());
        assert!(TopicId::new("plugin.a.b").unwrap().is_plugin());
        assert!(!TopicId::new("sys.cpu").unwrap().is_plugin());
    }

    #[test]
    fn topics_reject_uppercase_but_actions_allow_camel_case() {
        assert!(matches!(
            TopicId::new("media.playPause"),
            Err(IdError::BadChar { ch: 'P', .. })
        ));
        assert!(ActionId::new("media.playPause").is_ok());
        assert!(matches!(
            ActionId::new("Media.play"),
            Err(IdError::BadStart { .. })
        ));
    }

    #[test]
    fn rejects_bad_shapes() {
        assert!(matches!(TopicId::new(""), Err(IdError::Empty { .. })));
        assert!(matches!(
            TopicId::new("sys..cpu"),
            Err(IdError::EmptySegment { .. })
        ));
        assert!(matches!(
            TopicId::new(".sys"),
            Err(IdError::EmptySegment { .. })
        ));
        assert!(matches!(
            TopicId::new("sys."),
            Err(IdError::EmptySegment { .. })
        ));
        assert!(matches!(
            TopicId::new("1sys"),
            Err(IdError::BadStart { .. })
        ));
        assert!(matches!(
            TopicId::new("sys/cpu"),
            Err(IdError::BadChar { ch: '/', .. })
        ));
        assert!(matches!(
            TopicId::new("sys cpu"),
            Err(IdError::BadChar { .. })
        ));
        assert!(matches!(
            TopicId::new("sys.cpu\n"),
            Err(IdError::BadChar { .. })
        ));
        assert!(matches!(
            TopicId::new("sys.\u{43f}"),
            Err(IdError::BadStart { .. })
        ));
        assert!(matches!(
            TopicId::new("a.b.c.d.e.f.g"),
            Err(IdError::TooManySegments { .. })
        ));
        assert!(matches!(
            TopicId::new("a".repeat(97)),
            Err(IdError::TooLong { .. })
        ));
    }

    #[test]
    fn serde_validates_on_deserialize() {
        let t: TopicId = serde_json::from_str("\"sys.cpu\"").unwrap();
        assert_eq!(serde_json::to_string(&t).unwrap(), "\"sys.cpu\"");
        assert!(serde_json::from_str::<TopicId>("\"Sys.cpu\"").is_err());
        assert!(serde_json::from_str::<ActionId>("\"\"").is_err());
        assert!(serde_json::from_str::<ActionId>("5").is_err());
    }

    #[test]
    fn display_and_from_str() {
        let a: ActionId = "media.next".parse().unwrap();
        assert_eq!(a.to_string(), "media.next");
        assert_eq!(a.segments().collect::<Vec<_>>(), ["media", "next"]);
        assert!("bad id".parse::<ActionId>().is_err());
    }
}
