//! `DisclosureGroup` in a window of GPUI's test context.

use crampet_design_system::DisclosureGroup;
use gpui::prelude::*;
use gpui::{Context, Modifiers, TestAppContext, Window, div, px};

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = div().debug_selector(|| "content".into()).h(px(20.));
        div()
            .size_full()
            .child(DisclosureGroup::new("elements", "Elements (3)").child(content))
    }
}

#[gpui::test]
fn it_starts_closed_and_its_label_opens_and_closes_it(cx: &mut TestAppContext) {
    // Given a drawn group
    let (_, cx) = cx.add_window_view(|_, _| Page);
    cx.run_until_parked();

    // Then it starts closed
    assert!(cx.debug_bounds("content").is_none());

    // When its label is clicked, twice
    let label = cx.debug_bounds("disclosure-label").expect("drawn").center();
    cx.simulate_click(label, Modifiers::default());
    cx.run_until_parked();

    // Then it opens, then closes
    assert!(cx.debug_bounds("content").is_some());

    cx.simulate_click(label, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("content").is_none());
}
