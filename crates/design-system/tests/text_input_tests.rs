//! The text input (#310) in a window of GPUI's test context: the keys, the clipboard, submitting,
//! the lines it shows, secrets and highlight runs (#314). The editing itself is `TextBuffer`'s,
//! tested beside it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use crampet_design_system::text_input::{self, CARET_BLINK, TextInput, TextInputEvent, text_runs};
use crampet_design_system::{TextInputChrome, TextStyle};
use gpui::{
    ClipboardItem, Entity, EntityInputHandler, Focusable, HighlightStyle, Hsla, TestAppContext,
    TextRun, VisualTestContext, font, red,
};

/// ⌘ on macOS, Ctrl elsewhere, as `bind_keys` binds them.
#[cfg(target_os = "macos")]
const SECONDARY: &str = "cmd";
#[cfg(not(target_os = "macos"))]
const SECONDARY: &str = "ctrl";

/// An input in a window, focused, its events recorded.
fn input(
    cx: &mut TestAppContext,
    make: impl FnOnce(TextInput) -> TextInput + 'static,
) -> (
    Entity<TextInput>,
    Rc<RefCell<Vec<TextInputEvent>>>,
    &mut VisualTestContext,
) {
    cx.update(text_input::bind_keys);
    let (input, cx) = cx.add_window_view(|_, cx| make(TextInput::new(cx)));
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&events);
    cx.update(|window, cx| {
        cx.subscribe(&input, move |_, event: &TextInputEvent, _| {
            recorded.borrow_mut().push(*event);
        })
        .detach();
        let handle = input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    });
    cx.run_until_parked();
    (input, events, cx)
}

fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    cx.read(|cx| input.read(cx).text().to_owned())
}

#[gpui::test]
fn typing_and_deleting_change_the_text(cx: &mut TestAppContext) {
    let (input, events, cx) = input(cx, |input| input.placeholder("Search flows"));

    cx.simulate_input("Settings");
    cx.simulate_keystrokes("backspace backspace left delete");

    assert_eq!(text(&input, cx), "Setti");
    assert!(
        events
            .borrow()
            .iter()
            .all(|event| *event == TextInputEvent::Changed)
    );
    assert_eq!(events.borrow().len(), "Settings".len() + 3);
}

#[gpui::test]
fn return_submits_and_shift_return_breaks_the_line(cx: &mut TestAppContext) {
    let (input, events, cx) = input(cx, |input| input.multi_line(1..=6));

    cx.simulate_input("Open Settings");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("then Home");
    events.borrow_mut().clear();
    cx.simulate_keystrokes("enter");

    assert_eq!(text(&input, cx), "Open Settings\nthen Home");
    assert_eq!(*events.borrow(), [TextInputEvent::Submitted]);
}

#[gpui::test]
fn a_single_line_submits_on_either_return(cx: &mut TestAppContext) {
    let (input, events, cx) = input(cx, |input| input);

    cx.simulate_input("Tap Next");
    events.borrow_mut().clear();
    cx.simulate_keystrokes("shift-enter enter");

    assert_eq!(text(&input, cx), "Tap Next");
    assert_eq!(
        *events.borrow(),
        [TextInputEvent::Submitted, TextInputEvent::Submitted]
    );
}

#[gpui::test]
fn copy_cut_and_paste_use_the_clipboard(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, |input| input);

    cx.simulate_input("Tap Next");
    cx.simulate_keystrokes(&format!(
        "shift-left shift-left shift-left shift-left {SECONDARY}-c"
    ));
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("Next")
    );
    cx.simulate_keystrokes(&format!("{SECONDARY}-x"));
    assert_eq!(text(&input, cx), "Tap ");
    cx.write_to_clipboard(ClipboardItem::new_string("Back\nnow".to_owned()));
    cx.simulate_keystrokes(&format!("{SECONDARY}-v"));

    // One line takes the break as a space.
    assert_eq!(text(&input, cx), "Tap Back now");
}

#[gpui::test]
fn select_all_and_home_and_end(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, |input| input);

    cx.simulate_input("Settings");
    cx.simulate_keystrokes("home");
    cx.simulate_input("Open ");
    cx.simulate_keystrokes("end");
    cx.simulate_input("!");
    assert_eq!(text(&input, cx), "Open Settings!");
    cx.simulate_keystrokes(&format!("{SECONDARY}-a"));
    cx.simulate_input("Home");

    assert_eq!(text(&input, cx), "Home");
}

#[gpui::test]
fn up_and_down_move_between_lines(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, |input| input.multi_line(1..=6));

    cx.simulate_input("abc");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("defg");
    cx.run_until_parked();
    cx.simulate_keystrokes("up");
    let cursor = |input: &Entity<TextInput>, cx: &mut VisualTestContext| {
        cx.read(|cx| input.read(cx).buffer().cursor())
    };
    // From the end of `defg` to the end of `abc`, the nearest offset at that x.
    assert_eq!(cursor(&input, cx), 3);
    cx.simulate_keystrokes("up");
    assert_eq!(cursor(&input, cx), 0, "past the first line: the start");
    cx.simulate_keystrokes("down down");
    assert_eq!(
        cursor(&input, cx),
        "abc\ndefg".len(),
        "past the last: the end"
    );
}

#[gpui::test]
fn it_shows_its_lines_within_the_range(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, |input| {
        input
            .multi_line(1..=6)
            .chrome(TextInputChrome::Plain)
            .text_style(TextStyle::Body)
    });
    let line = TextStyle::Body.line_height();
    let height = |input: &Entity<TextInput>, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.read(|cx| {
            input
                .read(cx)
                .painted_bounds()
                .expect("painted")
                .size
                .height
        })
    };

    assert_eq!(height(&input, cx), line);
    cx.update(|_, cx| input.update(cx, |input, cx| input.set_text("1\n2\n3", cx)));
    assert_eq!(height(&input, cx), line * 3.);
    cx.update(|_, cx| input.update(cx, |input, cx| input.set_text("1\n2\n3\n4\n5\n6\n7\n8", cx)));
    assert_eq!(height(&input, cx), line * 6.);
}

#[gpui::test]
fn a_disabled_input_takes_no_input(cx: &mut TestAppContext) {
    let (input, events, cx) = input(cx, |input| input);

    cx.update(|_, cx| input.update(cx, |input, cx| input.set_enabled(false, cx)));
    cx.simulate_input("nope");
    cx.simulate_keystrokes("enter");

    assert_eq!(text(&input, cx), "");
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn a_secret_never_shows_its_value(cx: &mut TestAppContext) {
    let (input, events, cx) = input(cx, TextInput::secure);
    cx.write_to_clipboard(ClipboardItem::new_string("on the clipboard".into()));

    cx.simulate_input("hunter2");
    cx.simulate_keystrokes(&format!("{SECONDARY}-a {SECONDARY}-c {SECONDARY}-x"));

    assert_eq!(text(&input, cx), "hunter2");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("on the clipboard")
    );
    let (debug, value, for_ime) = input.update_in(cx, |input, window, cx| {
        let mut actual = None;
        let for_ime = input.text_for_range(0..7, &mut actual, window, cx);
        (format!("{input:?}"), input.accessibility_value(), for_ime)
    });
    assert!(!debug.contains("hunter2"), "{debug}");
    assert_eq!(value.as_ref(), "•••••••");
    assert_eq!(for_ime.as_deref(), Some("•••••••"));
    assert!(
        events
            .borrow()
            .iter()
            .all(|event| *event == TextInputEvent::Changed)
    );
}

#[gpui::test]
fn a_secret_takes_paste_and_the_ime(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, TextInput::secure);
    cx.write_to_clipboard(ClipboardItem::new_string("sk-ant\n".into()));

    cx.simulate_keystrokes(&format!("{SECONDARY}-v"));
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "か", None, window, cx);
        input.replace_text_in_range(None, "カ", window, cx);
    });

    // A secret is one line: the pasted break is a space.
    assert_eq!(text(&input, cx), "sk-ant カ");
}

/// Colours each run of digits, as the flow editor's YAML highlighter colours its scalars.
fn digits(text: &str) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut runs = Vec::new();
    let mut start = None;
    for (index, character) in text.char_indices().chain([(text.len(), ' ')]) {
        match (character.is_ascii_digit(), start) {
            (true, None) => start = Some(index),
            (false, Some(from)) => {
                runs.push((from..index, HighlightStyle::color(red())));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

#[gpui::test]
fn highlights_follow_each_edit_and_the_marked_text(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, |input| {
        input.multi_line(1..=6).highlighter(|text, _| digits(text))
    });
    let highlights =
        |cx: &mut VisualTestContext| cx.read(|cx| input.read(cx).highlights().to_vec());

    cx.simulate_input("wait: 12");
    assert_eq!(highlights(cx), [(6..8, HighlightStyle::color(red()))]);
    cx.simulate_keystrokes("backspace");
    assert_eq!(highlights(cx), [(6..7, HighlightStyle::color(red()))]);

    // The IME marks "3" while composing: highlighted, and underlined as marked.
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "3", None, window, cx);
    });
    assert_eq!(text(&input, cx), "wait: 13");
    assert_eq!(highlights(cx), [(6..8, HighlightStyle::color(red()))]);
    let marked = cx.read(|cx| input.read(cx).buffer().marked_range());
    let base = TextRun {
        len: 0,
        font: font("Inter"),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = text_runs("wait: 13", &base, &highlights(cx), marked);
    let shape: Vec<(usize, bool, bool)> = runs
        .iter()
        .map(|run| (run.len, run.color == red(), run.underline.is_some()))
        .collect();
    assert_eq!(
        shape,
        [(6, false, false), (1, true, false), (1, true, true)]
    );

    input.update_in(cx, EntityInputHandler::unmark_text);
    cx.simulate_input(" and 4");
    assert_eq!(
        highlights(cx),
        [
            (6..8, HighlightStyle::color(red())),
            (13..14, HighlightStyle::color(red()))
        ]
    );
}

#[test]
fn runs_drop_highlights_past_the_text_or_inside_a_character() {
    let base = TextRun {
        len: 0,
        font: font("Inter"),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let stale = [
        (0..2, HighlightStyle::color(red())),
        (4..40, HighlightStyle::color(red())),
    ];
    // "é" is two bytes: 0..2 is whole, so it stays; 4..40 runs past the end, so it goes.
    let runs = text_runs("éabc", &base, &stale, Some(2..3));
    let lens: Vec<usize> = runs.iter().map(|run| run.len).collect();
    assert_eq!(lens, [2, 1, 2]);
    assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), "éabc".len());
    assert_eq!(runs[0].color, red());
    assert!(runs[1].underline.is_some());
}

#[gpui::test]
fn the_caret_blinks_while_focused_and_steadies_on_a_key(cx: &mut TestAppContext) {
    let (input, _, cx) = input(cx, |input| input);
    let caret_on = |cx: &mut VisualTestContext| cx.read(|cx| input.read(cx).is_caret_on());

    cx.simulate_input("a");
    assert!(caret_on(cx));
    cx.executor().advance_clock(CARET_BLINK);
    cx.run_until_parked();
    assert!(!caret_on(cx));
    cx.executor().advance_clock(CARET_BLINK);
    cx.run_until_parked();
    assert!(caret_on(cx));
    cx.executor().advance_clock(CARET_BLINK);
    cx.run_until_parked();
    assert!(!caret_on(cx));

    // A key shows it again, and its blink starts over.
    cx.simulate_input("b");
    assert!(caret_on(cx));
    cx.executor().advance_clock(CARET_BLINK / 2);
    cx.run_until_parked();
    assert!(caret_on(cx));
}
