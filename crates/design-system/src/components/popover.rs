//! `.popover`: content beside what opened it, until a click anywhere else.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Anchor, AnyElement, App, Bounds, MouseDownEvent, Pixels, Point, Window, anchored, canvas,
    deferred, div,
};

use crate::ActiveTheme;
use crate::tokens::{Radius, Space, Stroke};

type Dismiss = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// `anchor`, with `content` beside it while there is some. The caller keeps whether it's open:
/// its anchor's click toggles it, and `on_dismiss` closes it for a click elsewhere.
#[derive(IntoElement)]
pub struct Popover {
    anchor: AnyElement,
    content: Option<(AnyElement, Point<Pixels>)>,
    on_dismiss: Option<Dismiss>,
}

impl std::fmt::Debug for Popover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover")
            .field("open", &self.content.is_some())
            .finish_non_exhaustive()
    }
}

impl Popover {
    pub fn new(anchor: impl IntoElement) -> Self {
        Self {
            anchor: anchor.into_any_element(),
            content: None,
            on_dismiss: None,
        }
    }

    /// Open, with `content` at `offset` from just under the anchor's leading edge.
    #[must_use]
    pub fn open(mut self, content: impl IntoElement, offset: Point<Pixels>) -> Self {
        self.content = Some((content.into_any_element(), offset));
        self
    }

    #[must_use]
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Popover {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        // Where the anchor was drawn: a press there is the anchor's. Were it also a dismissal,
        // the click that followed would open the popover again.
        let drawn = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measured = Rc::clone(&drawn);
        let anchor = div().relative().child(self.anchor).child(
            canvas(move |bounds, _, _| measured.set(bounds), |_, (), _, _| {})
                .absolute()
                .inset_0(),
        );
        let dismiss = self.on_dismiss;
        div()
            .flex_none()
            .child(anchor)
            .when_some(self.content, |popover, (content, offset)| {
                popover.child(
                    deferred(
                        anchored().anchor(Anchor::TopLeft).offset(offset).child(
                            div()
                                .id("popover")
                                .debug_selector(|| "popover".into())
                                .occlude()
                                .p(Space::LG)
                                .rounded(Radius::GROUP)
                                .border(Stroke::HAIRLINE)
                                .border_color(theme.hairline_strong())
                                .bg(theme.raised())
                                .shadow_lg()
                                .on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
                                    if drawn.get().contains(&event.position) {
                                        return;
                                    }
                                    if let Some(dismiss) = &dismiss {
                                        dismiss(window, cx);
                                    }
                                })
                                .child(content),
                        ),
                    )
                    .with_priority(2),
                )
            })
    }
}
