//! The few value types every context agrees on: typed ids, `CrampetError`, geometry and the
//! `Role`/`Permission` vocabulary Device and Flows share (D18). Value types only; anything more
//! belongs to a context. See docs/03-domain-model.md.
//!
//! The serde shapes are the ones the Swift build wrote, byte for byte: other crates and the JSON contracts depend on them.

pub mod error;
mod geometry;
mod ids;
pub mod json;
mod keyword;
mod listed;
pub mod permission;
mod platform;
mod role;
mod secret;
mod system_service;
pub mod text;
pub mod wire;

pub use error::CrampetError;
pub use geometry::{Point, Rect, Size};
pub use ids::{FlowId, FlowSnapshotId, IdSegment, ProjectId, RunId, SessionId};
pub use keyword::Keyword;
pub use listed::Listed;
pub use permission::Permission;
pub use platform::Platform;
pub use role::Role;
pub use secret::{MODEL_KEY_VARIABLES, RedactingSecrets, SECRET_PREFIX, Secret, SecretRedaction};
pub use system_service::SystemService;

/// The one version string: the CLI's `--version` and the driver build cache's key (D55). Bumped
/// at release with the app's version (#59); not the crates' version.
pub const VERSION: &str = "0.0.1";
