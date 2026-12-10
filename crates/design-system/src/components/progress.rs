//! `ProgressView()` without a value: the indeterminate spinner. macOS draws fading spokes; GPUI
//! has no arcs to fade, so a ring with a gap turns instead, once a second.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, ElementId, Pixels, Window, div, px};

use crate::{ActiveTheme, Icon};

/// A full turn, about as fast as the system's spokes go round.
pub const SPIN_PERIOD: Duration = Duration::from_secs(1);

#[derive(Debug, IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: Pixels,
    filling: bool,
}

impl Spinner {
    /// The regular control size, 32 pt.
    pub fn new() -> Self {
        Self {
            id: "spinner".into(),
            size: px(32.),
            filling: false,
        }
    }

    /// Centred in all the room it's given, as `ProgressView()` alone in a screen.
    pub fn filling() -> Self {
        Self {
            filling: true,
            ..Self::new()
        }
    }

    /// `.controlSize(.small)`: 16 pt.
    #[must_use]
    pub fn small(mut self) -> Self {
        self.size = px(16.);
        self
    }

    /// Only needed beside another spinner in the same element.
    #[must_use]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl Default for Spinner {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = Icon::LoaderCircle
            .image()
            .size(self.size)
            .color(cx.theme().ink_subtle())
            .spin(self.id, SPIN_PERIOD);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when(self.filling, Styled::size_full)
            .child(ring)
    }
}
