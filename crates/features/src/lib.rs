//! `crampet-features`: the app's screens on GPUI (docs/13-rust-rebuild.md §6). Each view holds the
//! `crampet-workspace` models it shows and runs their intents with [`runtime::drive`]; a view's
//! tasks are fields that stop when dropped.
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
pub mod environments;
pub mod flows;
pub mod heals;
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
