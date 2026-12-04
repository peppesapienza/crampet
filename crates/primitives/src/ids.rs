//! Typed ids. Each encodes as its raw value: a string, a number, or a UUID's string.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// A flow's stable identity, e.g. `auth.login`: dot-separated segments of letters, digits, `-`
/// and `_`. Used by `runFlow`, run history and heal proposals; a flow's file name isn't its
/// identity (docs/04-flow-format.md).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FlowId(pub String);

impl FlowId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the id has the form flows require: non-empty segments of letters, digits, `-` and
    /// `_`, separated by single dots.
    pub fn is_well_formed(&self) -> bool {
        self.0.split('.').all(IdSegment::is_id_segment)
    }
}

impl From<&str> for FlowId {
    fn from(raw: &str) -> Self {
        Self::new(raw)
    }
}

impl fmt::Display for FlowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub trait IdSegment {
    /// Whether it's one segment of a `FlowId` (or a step id): non-empty ASCII letters, digits,
    /// `-` and `_`.
    fn is_id_segment(&self) -> bool;
}

impl IdSegment for str {
    fn is_id_segment(&self) -> bool {
        !self.is_empty()
            && self
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }
}

/// A version of a flow: one distinct canonical text, which the run index stores once (D23).
/// Run results point to the snapshots of every flow that ran. Local to one index: compare
/// canonical texts, not snapshot ids, across machines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FlowSnapshotId(pub i64);

impl fmt::Display for FlowSnapshotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A project's identity: the UUID `crampet init` writes into `crampet.yaml` (`project.id`) and
/// the repo commits, so a project keeps it on every clone, machine and CI runner, and after it
/// moves (D36). Not derived from the project's path. Kept as written: reading checks the form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub String);

impl ProjectId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ProjectId {
    fn from(raw: &str) -> Self {
        Self::new(raw)
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Ids wrapping a UUID: always a UUID, so safe as a folder name. They print and encode as
/// Foundation's `uuidString` (upper case, hyphenated) and decode only that form, in either case.
macro_rules! uuid_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(pub Uuid);

        impl $name {
            /// A new, random id.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// The id spelled `raw`, if it's a hyphenated UUID (Foundation's `UUID(uuidString:)`).
            pub fn parse(raw: &str) -> Option<Self> {
                (raw.len() == 36).then(|| Uuid::try_parse(raw).ok()).flatten().map(Self)
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut buffer = Uuid::encode_buffer();
                f.write_str(self.0.hyphenated().encode_upper(&mut buffer))
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                Self::parse(&raw).ok_or_else(|| serde::de::Error::custom("not a UUID string"))
            }
        }
    };
}

uuid_id!(
    /// One run: an execution of a selection of flows against one build on one device.
    RunId
);

uuid_id!(
    /// A long-running, event-logged use case (authoring, run, heal); names its folder under
    /// `sessions/` (docs/02-architecture.md §5).
    SessionId
);
