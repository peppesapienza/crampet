//! `Popover` in a window of GPUI's test context: what opens and closes it.

use crampet_design_system::Popover;
use gpui::prelude::*;
use gpui::{Context, Modifiers, TestAppContext, VisualTestContext, Window, div, point, px};

#[derive(Default)]
struct Page {
    open: bool,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let anchor = div()
            .id("thumbnail")
            .debug_selector(|| "thumbnail".into())
            .size(px(64.))
            .on_click(cx.listener(|page, _, _, cx| {
                page.open = !page.open;
                cx.notify();
            }));
        let page = cx.weak_entity();
        let mut popover = Popover::new(anchor).on_dismiss(move |_, cx| {
            let _ = page.update(cx, |page, cx| {
                page.open = false;
                cx.notify();
            });
        });
        if self.open {
            popover = popover.open(div().size(px(100.)), point(px(72.), px(0.)));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .child(popover)
    }
}

fn click(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>) {
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn its_anchor_opens_it_and_closes_it_again(cx: &mut TestAppContext) {
    // Given a closed popover
    let (page, cx) = cx.add_window_view(|_, _| Page::default());
    cx.run_until_parked();
    let thumbnail = cx.debug_bounds("thumbnail").expect("drawn").center();

    // When its anchor is clicked, then clicked again
    click(cx, thumbnail);

    // Then it opens, then closes
    assert!(cx.read(|cx| page.read(cx).open));
    assert!(cx.debug_bounds("popover").is_some());

    click(cx, thumbnail);
    assert!(!cx.read(|cx| page.read(cx).open));
}

#[gpui::test]
fn a_click_inside_keeps_it_and_one_elsewhere_closes_it(cx: &mut TestAppContext) {
    // Given an open popover
    let (page, cx) = cx.add_window_view(|_, _| Page::default());
    cx.run_until_parked();
    let thumbnail = cx.debug_bounds("thumbnail").expect("drawn").center();
    click(cx, thumbnail);

    // When a click lands inside
    let inside = cx.debug_bounds("popover").expect("open").center();
    click(cx, inside);

    // Then it stays
    assert!(cx.read(|cx| page.read(cx).open));

    // When a click lands elsewhere
    click(cx, point(px(600.), px(600.)));

    // Then it closes
    assert!(!cx.read(|cx| page.read(cx).open));
}
