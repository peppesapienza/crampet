//! A snapshot drawn: its wireframe, and its tree's lines.

use gpui::prelude::*;
use gpui::{Div, Pixels, div};

use crampet_design_system::{
    Emphasis, Radius, Rect, SnapshotWireframe, Space, TextStyle, Theme, TypeStyled, WireframeBox,
    wash,
};
use crampet_primitives::{Keyword, Role};
use crampet_workspace::evidence::{Mark, PreviewElement, SnapshotPreview};

/// The boxes the wireframe draws: elements with a name, a mark or a surface of their own, so the
/// layout reads without every container's outline.
#[expect(
    clippy::cast_possible_truncation,
    reason = "points on a screen, far inside f32"
)]
pub(in crate::window) fn wireframe(snapshot: &SnapshotPreview, width: Pixels) -> SnapshotWireframe {
    let boxes = snapshot
        .elements
        .iter()
        .filter_map(|element| {
            let is_surface = matches!(element.role, Role::Alert | Role::Sheet);
            if element.name.is_none() && element.mark.is_none() && !is_surface {
                return None;
            }
            let frame = Rect::new(
                element.frame.x as f32,
                element.frame.y as f32,
                element.frame.width as f32,
                element.frame.height as f32,
            );
            let label = if is_surface {
                None
            } else if element.is_key {
                element.name.as_deref()
            } else {
                Some(element.title.as_str())
            };
            let mut shape =
                WireframeBox::new(element.id.clone(), frame, label).emphasis(match element.mark {
                    Some(Mark::Matched) => Emphasis::Matched,
                    Some(Mark::Nearest) => Emphasis::Nearest,
                    None => Emphasis::Plain,
                });
            if let (false, Some(name)) = (is_surface, &element.name) {
                shape = shape.short_label(&format!("\"{name}\""));
            }
            if is_surface {
                shape = shape.surface();
            }
            Some(shape)
        })
        .collect();
    SnapshotWireframe::new(screen_size(snapshot), boxes, width)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "points on a screen, far inside f32"
)]
pub(in crate::window) fn screen_size(snapshot: &SnapshotPreview) -> gpui::Size<f32> {
    gpui::size(snapshot.screen.width as f32, snapshot.screen.height as f32)
}

/// The tree's line for an element: indented, its role in the accent, its mark's colour behind.
#[expect(clippy::cast_precision_loss, reason = "a tree's depth")]
pub(super) fn tree_line(element: &PreviewElement, theme: Theme) -> Div {
    let background = match element.mark {
        Some(Mark::Matched) => Some(wash(theme.glacier())),
        Some(Mark::Nearest) => Some(wash(theme.attention())),
        None => None,
    };
    div()
        .flex()
        .gap(Space::XS)
        .pl(Space::MD * element.depth as f32 + Space::XS)
        .pr(Space::XS)
        .rounded(Radius::BADGE)
        .code_style(TextStyle::Caption)
        .whitespace_nowrap()
        .overflow_hidden()
        .when_some(background, gpui::Styled::bg)
        .child(
            div()
                .text_color(theme.glacier())
                .child(element.role.as_str()),
        )
        .children(
            element
                .name
                .as_ref()
                .map(|name| div().text_color(theme.ink()).child(format!("\"{name}\""))),
        )
        .children(
            element
                .identifier
                .as_ref()
                .filter(|id| element.name.as_ref() != Some(*id))
                .map(|id| div().text_color(theme.ink_subtle()).child(format!("#{id}"))),
        )
}
