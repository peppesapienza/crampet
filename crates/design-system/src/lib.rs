//! Crampet's design system on GPUI (packages/ui's `DesignSystem`, #302): tokens, styles and
//! components that know nothing of the domain (ADR-0014, 13 §6). Workspace and Features map the
//! domain's states to these components' plain values, such as a [`StatusTone`].
//!
//! Every component is a [`gpui::RenderOnce`] value built from plain data, so the gallery can show
//! each of its states (R-O6) and a later screenshot test can compare them with the Swift previews.

pub mod code;
pub mod components;
pub mod dates;
pub mod icon;
pub mod platform_text;
pub mod styles;
pub mod text_input;
pub mod theme;
pub mod tokens;

pub use components::*;
pub use icon::{Icon, IconImage, QUARTER_TURN};
pub use platform_text::PlatformText;
pub use styles::*;
pub use text_input::{TextInput, TextInputChrome, TextInputEvent};
pub use theme::{ActiveTheme, Theme};
pub use tokens::*;
