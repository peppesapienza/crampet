//! The few value types every context agrees on: typed ids, `CrampetError`, geometry and the
//! `Role`/`Permission` vocabulary Device and Flows share (D18). Value types only; anything more
//! belongs to a context. See docs/03-domain-model.md.
//!
//! Ported from `packages/core/Sources/Primitives` (#274). The serde shapes match the Swift
//! `Codable` output byte for byte: other crates and the JSON contracts depend on them.

pub mod error;
mod geometry;
mod ids;
mod keyword;
mod listed;
pub mod permission;
mod platform;
mod role;
mod secret;
pub mod wire;

pub use error::CrampetError;
pub use geometry::{Point, Rect, Size};
pub use ids::{FlowId, FlowSnapshotId, IdSegment, ProjectId, RunId, SessionId};
pub use keyword::Keyword;
pub use listed::Listed;
pub use permission::Permission;
pub use platform::Platform;
pub use role::Role;
pub use secret::{RedactingSecrets, Secret, SecretRedaction};

/// The one version string: the CLI's `--version` and the driver build cache's key (D55). Bumped
/// at release with the app's version (#59); not the crates' version.
pub const VERSION: &str = "0.0.1";
