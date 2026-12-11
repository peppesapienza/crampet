//! What isn't visual in the agent feed (#309): the feed's rows and scroll state, and the
//! composer's input, in a window of GPUI's test context. The shimmer's timing is tested beside it.

use std::cell::RefCell;
use std::rc::Rc;

use crampet_agent_feed::{
    Feed, FeedComposer, FeedComposerEvent, TraceDisclosure, TraceLine, UserMessage,
};
use crampet_design_system::{Icon, text_input};
use gpui::prelude::*;
use gpui::{
    Context, Entity, Focusable, Modifiers, MouseButton, MouseDownEvent, TestAppContext,
    VisualTestContext, Window, div, point, px,
};

fn feed(cx: &mut TestAppContext) -> (Entity<Feed>, &mut VisualTestContext) {
    let (feed, cx) = cx.add_window_view(|_, _| Feed::new());
    cx.run_until_parked();
    (feed, cx)
}

fn push(feed: &Entity<Feed>, text: &'static str, cx: &mut VisualTestContext) {
    feed.update(cx, |feed, cx| {
        feed.push(move |_, _| UserMessage::new(text).into_any_element(), cx);
    });
}

#[gpui::test]
fn a_new_feed_is_empty_and_follows_its_end(cx: &mut TestAppContext) {
    let (feed, cx) = feed(cx);
    cx.read(|cx| {
        let feed = feed.read(cx);
        assert!(feed.is_empty());
        assert_eq!(feed.list_state().item_count(), 0);
        assert!(feed.list_state().is_following_tail());
    });
}

#[gpui::test]
fn pushing_and_replacing_rows_keep_the_list_in_step(cx: &mut TestAppContext) {
    let (feed, cx) = feed(cx);
    push(&feed, "one", cx);
    push(&feed, "two", cx);
    push(&feed, "three", cx);
    feed.update(cx, |feed, cx| {
        feed.replace(
            1,
            |_, _| UserMessage::new("two, again").into_any_element(),
            cx,
        );
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let feed = feed.read(cx);
        assert_eq!(feed.len(), 3);
        assert_eq!(feed.list_state().item_count(), 3);
        assert!(feed.list_state().is_following_tail());
    });
}

#[gpui::test]
fn setting_the_rows_starts_over_at_the_end(cx: &mut TestAppContext) {
    let (feed, cx) = feed(cx);
    push(&feed, "old", cx);
    feed.update(cx, |feed, cx| {
        feed.list_state().set_follow_mode(gpui::FollowMode::Normal);
        let rows: Vec<crampet_agent_feed::feed::FeedItem> = ["a", "b"]
            .into_iter()
            .map(|text| -> crampet_agent_feed::feed::FeedItem {
                Rc::new(move |_, _| UserMessage::new(text).into_any_element())
            })
            .collect();
        feed.set_items(rows, cx);
    });
    cx.read(|cx| {
        let feed = feed.read(cx);
        assert_eq!(feed.list_state().item_count(), 2);
        assert!(feed.list_state().is_following_tail());
    });
}

/// A composer in a window, its events recorded.
fn composer(
    cx: &mut TestAppContext,
) -> (
    Entity<FeedComposer>,
    Rc<RefCell<Vec<FeedComposerEvent>>>,
    &mut VisualTestContext,
) {
    cx.update(text_input::bind_keys);
    let (composer, cx) =
        cx.add_window_view(|window, cx| FeedComposer::new("Reply to the Worker…", window, cx));
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&events);
    cx.update(|_, cx| {
        cx.subscribe(&composer, move |_, event: &FeedComposerEvent, _| {
            recorded.borrow_mut().push(event.clone());
        })
        .detach();
    });
    cx.run_until_parked();
    (composer, events, cx)
}

fn text(composer: &Entity<FeedComposer>, cx: &mut VisualTestContext) -> String {
    cx.read(|cx| composer.read(cx).text(cx).to_owned())
}

#[gpui::test]
fn it_opens_focused_and_return_sends_the_words(cx: &mut TestAppContext) {
    let (composer, events, cx) = composer(cx);

    cx.simulate_input("Allow it");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("once");
    cx.simulate_keystrokes("enter");

    assert_eq!(
        *events.borrow(),
        [FeedComposerEvent::Submitted("Allow it\nonce".into())]
    );
    // The owner clears it once it sent them.
    assert_eq!(text(&composer, cx), "Allow it\nonce");
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    assert_eq!(text(&composer, cx), "");
}

#[gpui::test]
fn return_with_no_words_sends_nothing(cx: &mut TestAppContext) {
    let (_, events, cx) = composer(cx);

    cx.simulate_keystrokes("enter");
    cx.simulate_input("  ");
    cx.simulate_keystrokes("enter");

    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn a_closed_composer_takes_no_words_and_opening_focuses_it(cx: &mut TestAppContext) {
    let (composer, events, cx) = composer(cx);
    cx.update(|window, cx| {
        composer.update(cx, |composer, cx| composer.set_editable(false, window, cx));
        window.blur(cx);
    });

    cx.simulate_input("ignored");
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&composer, cx), "");
    assert!(events.borrow().is_empty());

    cx.update(|window, cx| {
        composer.update(cx, |composer, cx| composer.set_editable(true, window, cx));
    });
    cx.run_until_parked();
    let focused = cx.update(|window, cx| {
        composer
            .read(cx)
            .input()
            .focus_handle(cx)
            .is_focused(window)
    });
    assert!(focused);
    cx.simulate_input("now");
    assert_eq!(text(&composer, cx), "now");
}

/// Two disclosures side by side in one parent.
struct Disclosures;

impl Render for Disclosures {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let disclosure = |id: &'static str| {
            let label = div()
                .debug_selector(move || format!("{id}-label"))
                .h(px(20.))
                .child(id);
            let content = div()
                .debug_selector(move || format!("{id}-content"))
                .h(px(20.));
            TraceDisclosure::new(id, label).child(content)
        };
        div()
            .size_full()
            .child(disclosure("first"))
            .child(disclosure("second"))
    }
}

#[gpui::test]
fn a_disclosure_s_line_opens_and_closes_its_own_content(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Disclosures);
    cx.run_until_parked();
    assert!(cx.debug_bounds("first-content").is_none());

    let label = cx.debug_bounds("first-label").expect("drawn").center();
    cx.simulate_click(label, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("first-content").is_some());
    assert!(cx.debug_bounds("second-content").is_none());

    let label = cx.debug_bounds("first-label").expect("drawn").center();
    cx.simulate_click(label, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("first-content").is_none());
}

struct Lines;

impl Render for Lines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(600.)).flex().flex_col().child(
            div().debug_selector(|| "line".into()).child(
                TraceLine::new("read", Icon::Eye, "Read the screen")
                    .detail("elements")
                    .selectable(),
            ),
        )
    }
}

#[gpui::test]
fn a_selectable_lines_title_and_detail_can_be_copied(cx: &mut TestAppContext) {
    cx.update(text_input::bind_keys);
    let (_, cx) = cx.add_window_view(|_, _| Lines);
    cx.run_until_parked();
    let line = cx.debug_bounds("line").expect("the line is drawn");
    let copy = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    // A drag from one edge of the line to the other starts in the icon's room, so it's two
    // clicks along it that find each text.
    let mut taken = Vec::new();
    let mut x = line.left();
    while x < line.right() {
        let position = point(x, line.center().y);
        cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 3,
            first_mouse: false,
        });
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        cx.simulate_keystrokes(copy);
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
            && !taken.contains(&text)
        {
            taken.push(text);
        }
        x += px(4.);
    }
    assert_eq!(taken, ["Read the screen", "elements"]);
}
