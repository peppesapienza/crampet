//! `crampet-features`: the app's screens on GPUI, ported from `packages/ui/Sources/Features`
//! (docs/13-rust-rebuild.md §6). Each view holds the `crampet-workspace` models it shows, where
//! Swift's held `@Observable` ones, and runs their intents with [`runtime::drive`]; the tasks a
//! `SwiftUI` `.task` owned are fields that stop when dropped.
//!
//! `crampet-app` makes the windows, the menus and the storage that outlive them; this crate is
//! what's inside a window.

pub mod presentation;
pub mod runtime;
pub mod settings;

pub mod agents;
pub mod author;
pub mod claude_code;
pub mod controls;
pub mod flows;
pub mod runs;
pub mod sessions;
pub mod welcome;
pub mod window;

// What the screens ask of the app, which owns the windows.
gpui::actions!(
    crampet,
    [
        OpenSettings,
        /// The sidebar's search field, and ⌘K.
        OpenCommandPalette,
    ]
);

/// The screens over the fixtures, for the gallery: debug builds only, as the fixtures they read.
#[cfg(debug_assertions)]
pub mod gallery;
