//! The tokens resolved for the window's appearance, as a GPUI global the components read.

use gpui::{App, Global, Hsla};

use crate::tokens::{Appearance, ColorToken};

/// The appearance the components draw in. The app sets it from the window's appearance and keeps
/// it in step; the gallery switches it to show both (D57).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Theme {
    pub appearance: Appearance,
}

impl Global for Theme {}

impl Theme {
    pub fn new(appearance: Appearance) -> Self {
        Self { appearance }
    }

    pub fn color(&self, token: ColorToken) -> Hsla {
        token.rgba(self.appearance).into()
    }

    /// Sets the theme for every window.
    pub fn set(appearance: Appearance, cx: &mut App) {
        cx.set_global(Self::new(appearance));
    }
}

/// `cx.theme()` wherever there's an `App`.
pub trait ActiveTheme {
    /// The global theme, light when none was set.
    fn theme(&self) -> Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> Theme {
        self.try_global::<Theme>().copied().unwrap_or_default()
    }
}
