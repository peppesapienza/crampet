//! The Projects context (supporting): the project's config (`crampet.yaml`), descriptor,
//! environments and inspector, and the `BuildStrategy`, `SecretProvider`, `ProjectRepository` and
//! `XcodeProjectReader` ports. See docs/03-domain-model.md.
//!
//! Ported from `packages/core/Sources/Projects` (#276). `crampet.yaml` is a contract (13 §2): the
//! reader and the canonical writer match the Swift ones byte for byte.

pub mod config;
mod descriptor;
mod inspector;
mod ports;
mod project;

pub use config::{ProjectConfig, VariableName};
pub use descriptor::{AppTarget, ProjectDescriptor, ProjectKind};
pub use inspector::ProjectInspector;
pub use ports::{
    Build, BuildStrategy, KnownProject, ProjectRepository, SecretProvider, XcodeApp,
    XcodeProjectReader,
};
pub use project::Project;

/// Implements `Keyword` for an enum: its cases and their words.
macro_rules! keywords {
    ($type:ty { $($case:ident => $word:literal),+ $(,)? }) => {
        impl crampet_primitives::Keyword for $type {
            const ALL: &'static [Self] = &[$(Self::$case),+];

            fn as_str(self) -> &'static str {
                match self {
                    $(Self::$case => $word),+
                }
            }
        }
    };
}

pub(crate) use keywords;
