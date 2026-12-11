//! [`DisclosureGroup`]: a label with a chevron before it, closed until it's clicked.

use gpui::prelude::*;
use gpui::{AnyElement, App, ElementId, SharedString, Window, div, px};

use crate::tokens::Space;
use crate::{ActiveTheme, Icon};

/// `DisclosureGroup::new("elements", "Elements (12)").child(tree)`. The id keeps it open across
/// frames, so it has to be unique among its siblings.
#[derive(IntoElement)]
pub struct DisclosureGroup {
    id: ElementId,
    label: SharedString,
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for DisclosureGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisclosureGroup")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl DisclosureGroup {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
        }
    }
}

impl ParentElement for DisclosureGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for DisclosureGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let open = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let is_open = *open.read(cx);
        let chevron = if is_open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        div()
            .flex()
            .flex_col()
            .gap(Space::XXS)
            .child(
                div()
                    .id(self.id)
                    .debug_selector(|| "disclosure-label".into())
                    .flex()
                    .items_center()
                    .gap(Space::XS)
                    .cursor_pointer()
                    .text_color(theme.ink())
                    .on_click(move |_, _, cx| {
                        open.update(cx, |open, cx| {
                            *open = !*open;
                            cx.notify();
                        });
                    })
                    .child(chevron.image().size(px(10.)).color(theme.ink_subtle()))
                    .child(self.label),
            )
            .when(is_open, |group| group.children(self.children))
    }
}
