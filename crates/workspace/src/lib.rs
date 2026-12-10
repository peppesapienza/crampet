//! `crampet-workspace`: the app's state and its pure transitions, ported from
//! `packages/ui/Sources/Workspace` (docs/13-rust-rebuild.md §6). No GPUI: `crampet-features`
//! binds views to these models, and `crampet-app` wires each port trait to `Engine`.
//!
//! Swift's `@MainActor @Observable` classes are structs here whose intents take `&mut self`;
//! where Swift's guards rely on a view changing a model while an intent awaits (a newer list
//! read, edited text, a cancel), the intent is also split into a start and a finish the view
//! can run apart (`SessionListModel::read`, `FlowEditor::begin_check`), or takes a handle that
//! stops it (`SignInCancel`, `MirrorStop`).

pub mod authoring;
pub mod device;
pub mod evidence;
pub mod flows;
pub mod runs;
pub mod sessions;
pub mod settings;
pub mod step;
pub mod welcome;
pub mod window;
