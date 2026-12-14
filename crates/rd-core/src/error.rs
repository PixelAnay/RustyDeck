use thiserror::Error;

/// Which kind of id failed validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdKind {
    Topic,
    Action,
    Capability,
}

impl std::fmt::Display for IdKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            IdKind::Topic => "topic id",
            IdKind::Action => "action id",
            IdKind::Capability => "capability id",
        })
    }
}

/// Why an id string was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IdError {
    #[error("{kind} is empty")]
    Empty { kind: IdKind },
    #[error("{kind} is longer than {max} bytes")]
    TooLong { kind: IdKind, max: usize },
    #[error("{kind} has more than {max} segments")]
    TooManySegments { kind: IdKind, max: usize },
    #[error("{kind} has an empty segment")]
    EmptySegment { kind: IdKind },
    #[error("{kind} segment {segment:?} must start with a lowercase letter")]
    BadStart { kind: IdKind, segment: String },
    #[error("{kind} contains the character {ch:?}, which is not allowed here")]
    BadChar { kind: IdKind, ch: char },
}
