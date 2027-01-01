//! `.help` and `.contextMenu` in a window of GPUI's test context.

use std::time::Duration;

use crampet_design_system::{Button, ContextMenu, Icon, MenuItem, MenuPill, help};
use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, Modifiers, MouseButton, TestAppContext, VisualTestContext, Window, div,
    point, px,
};

/// Longer than GPUI waits before it shows a tooltip.
const REST: Duration = Duration::from_secs(1);

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let box_ = |name: &'static str| div().debug_selector(move || name.into()).flex();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(60.))
            .child(box_("button").child(Button::new("run", "Run").help("Runs every flow")))
            .child(
                box_("disabled").child(
                    Button::new("save", "Save")
                        .disabled(true)
                        .help("Answer the questions first"),
                ),
            )
            .child(box_("pill").child(MenuPill::new("env", "Env", "local").help("The environment")))
            .child(box_("badge").child(help("grade", "The weakest selector", div().child("B"))))
            .child(box_("plain").child("No help"))
            .child(ContextMenu::new(
                "checkout",
                box_("checkout").child("Crampet"),
                vec![MenuItem::action("Copy Path", Icon::Copy, |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string("/code/crampet".to_owned()));
                })],
            ))
    }
}

fn hover(cx: &mut VisualTestContext, name: &'static str) {
    // Away first, so the last tooltip goes.
    cx.simulate_mouse_move(point(px(900.), px(900.)), None, Modifiers::default());
    cx.run_until_parked();
    let at = cx.debug_bounds(name).expect("drawn").center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.executor().advance_clock(REST);
    cx.run_until_parked();
}

#[gpui::test]
fn resting_on_a_control_shows_its_help(cx: &mut TestAppContext) {
    // Given controls with and without help
    let (_, cx) = cx.add_window_view(|_, _| Page);
    cx.run_until_parked();

    // When the pointer rests on each
    for name in ["button", "disabled", "pill", "badge"] {
        hover(cx, name);
        assert!(cx.debug_bounds("tooltip").is_some(), "{name}");
    }

    // Then only those with help show a tooltip
    hover(cx, "plain");
    assert!(cx.debug_bounds("tooltip").is_none());
}

#[gpui::test]
fn a_secondary_click_opens_the_menu_and_a_choice_runs(cx: &mut TestAppContext) {
    // Given a row with a context menu
    let (_, cx) = cx.add_window_view(|_, _| Page);
    cx.run_until_parked();
    let at = cx.debug_bounds("checkout").expect("drawn").center();

    // When it's right-clicked and the item chosen
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    // The menu opens where it was clicked; its one row is just inside its corner.
    cx.simulate_click(at + point(px(30.), px(14.)), Modifiers::default());

    // Then the action ran
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("/code/crampet")
    );
}
