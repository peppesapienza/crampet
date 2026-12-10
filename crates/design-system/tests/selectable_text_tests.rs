//! `SelectableText` in a window of GPUI's test context: the mouse selects, the platform's keys
//! copy.

use crampet_design_system::{SelectableText, TextStyle, TypeStyled, text_input};
use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    TestAppContext, VisualTestContext, Window, div, point, px,
};

/// ⌘ on macOS, Ctrl elsewhere, as `bind_keys` binds them.
#[cfg(target_os = "macos")]
const SECONDARY: &str = "cmd";
#[cfg(not(target_os = "macos"))]
const SECONDARY: &str = "ctrl";

const TEXT: &str = "Tap Next, then wait\nCheck Home";

struct Page {
    text: String,
    shown: bool,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_style(TextStyle::Body)
            .when(self.shown, |page| {
                page.child(
                    div()
                        .w(px(600.))
                        .debug_selector(|| "text".into())
                        .child(SelectableText::new("message", self.text.clone())),
                )
            })
            .child(div().debug_selector(|| "elsewhere".into()).h(px(100.)))
    }
}

fn page(cx: &mut TestAppContext) -> (gpui::Entity<Page>, &mut VisualTestContext) {
    cx.update(text_input::bind_keys);
    let (page, cx) = cx.add_window_view(|_, _| Page {
        text: TEXT.to_owned(),
        shown: true,
    });
    cx.run_until_parked();
    (page, cx)
}

/// The middle of a line of the text, `x` from its left edge.
fn at(cx: &mut VisualTestContext, line: u8, x: Pixels) -> Point<Pixels> {
    let bounds = cx.debug_bounds("text").expect("the text is drawn");
    let height = bounds.size.height / 2.;
    point(
        bounds.left() + x,
        bounds.top() + height * (f32::from(line) + 0.5),
    )
}

fn click(cx: &mut VisualTestContext, position: Point<Pixels>, click_count: usize) {
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count,
    });
}

fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.write_to_clipboard(ClipboardItem::new_string("untouched".to_owned()));
    cx.simulate_keystrokes(&format!("{SECONDARY}-c"));
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .filter(|text| text != "untouched")
}

#[gpui::test]
fn a_drag_selects_and_the_copy_shortcut_copies(cx: &mut TestAppContext) {
    let (_, cx) = page(cx);
    let start = at(cx, 0, px(0.));
    let end = at(cx, 1, px(590.));

    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());

    assert_eq!(copied(cx).as_deref(), Some(TEXT));
}

#[gpui::test]
fn a_drag_past_the_edges_takes_to_the_start_or_the_end(cx: &mut TestAppContext) {
    let (_, cx) = page(cx);
    let start = at(cx, 0, px(0.));
    let below = point(start.x, start.y + px(300.));

    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());

    assert_eq!(copied(cx).as_deref(), Some(TEXT));
}

#[gpui::test]
fn two_clicks_take_the_word_and_three_the_line(cx: &mut TestAppContext) {
    let (_, cx) = page(cx);
    let on_tap = at(cx, 0, px(4.));
    let on_home = at(cx, 1, px(590.));

    click(cx, on_tap, 2);
    assert_eq!(copied(cx).as_deref(), Some("Tap"));

    click(cx, on_home, 2);
    assert_eq!(copied(cx).as_deref(), Some("Home"));

    click(cx, on_tap, 3);
    assert_eq!(copied(cx).as_deref(), Some("Tap Next, then wait"));
}

#[gpui::test]
fn select_all_takes_everything_and_a_click_elsewhere_drops_it(cx: &mut TestAppContext) {
    let (_, cx) = page(cx);
    let on_text = at(cx, 0, px(4.));

    click(cx, on_text, 1);
    assert_eq!(copied(cx), None, "a click alone selects nothing");
    cx.simulate_keystrokes(&format!("{SECONDARY}-a"));
    assert_eq!(copied(cx).as_deref(), Some(TEXT));

    let elsewhere = cx.debug_bounds("elsewhere").expect("drawn").center();
    click(cx, elsewhere, 1);
    assert_eq!(copied(cx), None);
}

#[gpui::test]
fn a_selection_survives_text_added_after_it_but_not_other_text(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    let on_tap = at(cx, 0, px(4.));
    click(cx, on_tap, 2);

    page.update(cx, |page, cx| {
        page.text.push_str(" now");
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(copied(cx).as_deref(), Some("Tap"));

    page.update(cx, |page, cx| {
        page.text = "Something else\nentirely".to_owned();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(copied(cx), None);
}
