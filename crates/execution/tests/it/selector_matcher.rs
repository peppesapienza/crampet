//! Which elements of a screen a selector finds.

use crate::support;

use crampet_device::Snapshot;
use crampet_execution::{Match, SelectorMatcher, Source};
use crampet_flows::{ElementSelector, Relation, Target, Template, TextMatch, Variable};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Rect, Role};
use support::{N, Sel, id, label, role, screen, screen_with, text};

fn matcher() -> SelectorMatcher {
    SelectorMatcher::new(|variable| match variable {
        Variable::Value(name) if name == "EMAIL" => Ok("ada@example.com".to_owned()),
        _ => Err(CrampetError::new(
            Code::InvalidArguments,
            format!("no {variable}"),
        )),
    })
}

/// The refs a match names: one, several when ambiguous, or none.
fn refs_of(found: &Match<'_>) -> Vec<String> {
    match found {
        Match::One(node) => vec![node.r#ref.to_string()],
        Match::Ambiguous(nodes) => nodes.iter().map(|node| node.r#ref.to_string()).collect(),
        Match::None => Vec::new(),
    }
}

fn found(selector: impl Into<ElementSelector>, snapshot: &Snapshot) -> Vec<String> {
    refs_of(
        &matcher()
            .matching(&selector.into(), snapshot)
            .expect("a match"),
    )
}

/// Checks each row's selector against `screen`.
fn check(screen: &Snapshot, rows: Vec<(&str, Sel, &[&str])>) {
    for (name, selector, expected) in rows {
        assert_eq!(found(selector, screen), expected, "{name}");
    }
}

#[test]
fn a_selector_matches_only_when_every_key_matches_exactly() {
    // Given elements that share some strings
    let screen = screen(vec![
        N::new(Role::TextField).id("signIn.email").label("Email"),
        N::new(Role::Button).label("Continue"),
        N::new(Role::StaticText).text("Continue"),
        N::new(Role::Switch).label("Notifications").value("1"),
    ]);

    // When / Then each selector finds only what all its keys match
    check(
        &screen,
        vec![
            ("by identifier", id("signIn.email"), &["e2"]),
            (
                "role and label",
                role(Role::Button).label("Continue"),
                &["e3"],
            ),
            ("by text", text("Continue"), &["e4"]),
            (
                "label and value",
                label("Notifications").value("1"),
                &["e5"],
            ),
            ("another value", label("Notifications").value("0"), &[]),
            ("a prefix", id("signIn"), &[]),
        ],
    );
}

#[test]
fn strings_are_normalised_but_stay_case_sensitive() {
    // Given padded and decomposed strings
    let screen = screen(vec![
        N::new(Role::Button).label("  Sign \n in  "),
        N::new(Role::StaticText).text("Cafe\u{301} au lait"),
    ]);

    // When / Then whitespace and composition are ignored, case isn't
    check(
        &screen,
        vec![
            ("collapsed whitespace", label("Sign in"), &["e2"]),
            ("padded selector", label(" Sign  in"), &["e2"]),
            ("composed é", text("Café au lait"), &["e3"]),
            ("another case", label("sign in"), &[]),
        ],
    );
}

#[test]
fn contains_and_matches_are_opt_in() {
    // Given a card's number and a button
    let screen = screen(vec![
        N::new(Role::StaticText).text("Card ending 4242"),
        N::new(Role::Button).label("Pay €12"),
    ]);
    let contains =
        |part: &str| Sel::default().text_is(TextMatch::Contains(Template::literal(part)));
    let matching = |pattern: &str| Sel::default().text_is(TextMatch::matching(pattern).unwrap());

    // When / Then a part or a whole-string pattern can be asked for
    check(
        &screen,
        vec![
            ("contains", contains("ending"), &["e2"]),
            ("contains, another case", contains("Ending"), &[]),
            ("whole pattern", matching(r"Card ending \d{4}"), &["e2"]),
            ("partial pattern", matching(r"ending \d{4}"), &[]),
        ],
    );
}

/// D79: what Swift's `Regex` reads beyond the `regex` crate; the answers are Swift 6.4's
/// `wholeMatch`.
#[test]
fn patterns_take_lookahead_and_backreferences() {
    for (pattern, shown, matches) in [
        (r"(?=.*\d)[a-z\d]+", "abc1", true),
        (r"(?=.*\d)[a-z\d]+", "abc", false),
        (r"(?!Error).*", "All good", true),
        (r"(?!Error).*", "Error: no", false),
        (r"(\w+) \1", "bye bye", true),
        (r"(\w+) \1", "bye now", false),
        (r"(?<word>\w+) \k<word>", "ha ha", true),
        (r"(?>a+)b", "aaab", true),
    ] {
        // Given a screen showing the text
        let screen = screen(vec![N::new(Role::StaticText).text(shown)]);
        let selector = Sel::default().text_is(TextMatch::matching(pattern).unwrap());

        // When / Then the pattern answers as Swift does
        assert_eq!(
            !found(selector, &screen).is_empty(),
            matches,
            "{pattern} on {shown:?}"
        );
    }
}

/// Reading it as "no match" would pass an `assertNotVisible`.
#[test]
fn a_pattern_that_backtracks_too_far_is_an_error() {
    // Given a long text and a pattern that backtracks without end
    let screen = screen(vec![N::new(Role::StaticText).text(&"a".repeat(64))]);
    let selector = Sel::default().text_is(TextMatch::matching(r"(a+)+\1b").unwrap());

    // When matching
    let error = matcher().matching(&selector.into(), &screen).unwrap_err();

    // Then the flow is at fault
    assert_eq!(error.code, Code::FlowInvalid);
}

#[test]
fn variables_are_resolved_and_an_unknown_one_is_an_error() {
    // Given a greeting with the user's email
    let screen = screen(vec![
        N::new(Role::StaticText).text("Signed in as ada@example.com"),
    ]);

    // When / Then a known variable matches
    assert_eq!(found(text("Signed in as ${vars.EMAIL}"), &screen), ["e2"]);

    // When / Then an unknown one fails
    assert!(
        matcher()
            .matching(&text("${vars.NAME}").into(), &screen)
            .is_err()
    );
}

#[test]
fn several_matches_are_ambiguous_unless_indexed() {
    // Given three identical cells
    let cell = || N::new(Role::Cell).label("Card");
    let screen = screen(vec![cell(), cell(), cell()]);

    // When / Then only an index in range picks one
    check(
        &screen,
        vec![
            ("no index", label("Card"), &["e2", "e3", "e4"]),
            ("index 1", label("Card").index(1), &["e3"]),
            ("index past the end", label("Card").index(3), &[]),
        ],
    );
}

/// `SwiftUI`'s alert buttons on iOS 27 are nested in a twin, whose children stay findable.
#[test]
fn a_node_nested_in_its_twin_counts_once() {
    for (name, inner, selector, expected) in [
        (
            "the twin",
            N::new(Role::StaticText).text("Cancel"),
            id("suc.deleteCancel"),
            "e3",
        ),
        (
            "its text",
            N::new(Role::StaticText).text("Cancel"),
            text("Cancel"),
            "e5",
        ),
        // A label-only child is an echo, counted as the outer button.
        (
            "an echo in it",
            N::new(Role::StaticText).label("Cancel"),
            label("Cancel"),
            "e3",
        ),
        (
            "the echo, by role",
            N::new(Role::StaticText).label("Cancel"),
            role(Role::StaticText).label("Cancel"),
            "e5",
        ),
    ] {
        // Given an alert whose button is nested in its twin
        let button = || N::new(Role::Button).id("suc.deleteCancel").label("Cancel");
        let screen = screen(vec![N::new(Role::Alert).label("Delete card?").children(
            vec![button().children(vec![button().children(vec![inner])])],
        )]);

        // When / Then one element is found
        assert_eq!(found(selector, &screen), [expected], "{name}");
    }
}

/// A `NavigationLink` row: `SwiftUI` puts the button's title inside it as a static text.
#[test]
fn a_text_that_repeats_its_parent_counts_once() {
    // Given such a row in a list
    let row = "Single-use card";
    let screen = screen(vec![N::new(Role::List).id("pay.list").children(vec![
        N::new(Role::Cell).children(vec![N::new(Role::Button)
            .label(row)
            .children(vec![N::new(Role::StaticText).label(row).text(row)])]),
    ])]);

    // When / Then the button stands for both, unless the selector only fits the text
    check(
        &screen,
        vec![
            ("label", label(row), &["e4"]),
            ("button", role(Role::Button).label(row), &["e4"]),
            ("static text", role(Role::StaticText).label(row), &["e5"]),
            ("text key", text(row), &["e5"]),
            // Relations still see the text (D24).
            (
                "containing the text",
                role(Role::Button).related(Relation::ContainsChild, label(row)),
                &["e4"],
            ),
            (
                "in a cell",
                label(row).related(Relation::ChildOf, role(Role::Cell)),
                &["e4"],
            ),
            // An index counts what a user sees.
            ("index 0", label(row).index(0), &["e4"]),
            ("index 1", label(row).index(1), &[]),
        ],
    );
}

#[test]
fn only_a_real_echo_is_folded_into_its_parent() {
    let cell = || {
        N::new(Role::Cell).children(vec![
            N::new(Role::Button)
                .label("Card")
                .children(vec![N::new(Role::StaticText).label("Card")]),
        ])
    };
    let identified = N::new(Role::Button)
        .label("Card")
        .children(vec![N::new(Role::StaticText).id("card.text").label("Card")]);
    for (name, elements, expected) in [
        ("echoes of two elements", vec![cell(), cell()], ["e3", "e6"]),
        (
            "a text with its own identifier",
            vec![identified],
            ["e2", "e3"],
        ),
    ] {
        // Given the screen
        let screen = screen(elements);

        // When / Then both stay ambiguous
        assert_eq!(found(label("Card"), &screen), expected, "{name}");
    }
}

#[test]
fn only_the_apps_descendants_are_searched() {
    // Given an app under a system alert
    let screen = screen_with(
        &N::new(Role::Application)
            .label("SampleApp")
            .children(vec![N::new(Role::Button).label("Save")]),
        &[N::new(Role::Alert)
            .label("Save Password?")
            .children(vec![N::new(Role::Button).label("Not Now")])],
    );

    // When / Then neither the application nor the system surface matches
    check(
        &screen,
        vec![
            ("the application", label("SampleApp"), &[]),
            ("a system button", label("Not Now"), &[]),
            ("an app button", label("Save"), &["e2"]),
        ],
    );
}

#[test]
fn relations_hold_against_any_matching_anchor() {
    // Given two cards in a list, and an Edit button outside it
    let screen = screen(vec![
        N::new(Role::List).id("pay.list").children(vec![
            N::new(Role::Cell).children(vec![
                N::new(Role::StaticText).text("Card A"),
                N::new(Role::Button).label("Edit"),
            ]),
            N::new(Role::Cell).children(vec![N::new(Role::StaticText).text("Card B")]),
        ]),
        N::new(Role::Button).label("Edit"),
    ]);
    let cells = || role(Role::Cell);

    // When / Then ancestors and children narrow the match
    check(
        &screen,
        vec![
            (
                "in a cell",
                label("Edit").related(Relation::ChildOf, cells()),
                &["e5"],
            ),
            (
                "in the list",
                label("Edit").related(Relation::ChildOf, id("pay.list")),
                &["e5"],
            ),
            (
                "holding Card B",
                cells().related(Relation::ContainsChild, text("Card B")),
                &["e6"],
            ),
            (
                "holding a text",
                cells().related(Relation::ContainsChild, role(Role::StaticText)),
                &["e3", "e6"],
            ),
        ],
    );
}

#[test]
fn an_edit_button_in_each_cell_is_ambiguous() {
    // Given two cells with an Edit each
    let cell = || N::new(Role::Cell).children(vec![N::new(Role::Button).label("Edit")]);
    let screen = screen(vec![cell(), cell()]);

    // When / Then the relation doesn't pick one
    let selector = label("Edit").related(Relation::ChildOf, role(Role::Cell));
    assert_eq!(found(selector, &screen), ["e3", "e5"]);
}

#[test]
fn below_and_above_mean_entirely() {
    // Given labelled fields, and a text overlapping the first label
    let line = |y: f64, height: f64| Rect::new(0.0, y, 300.0, height);
    let screen = screen(vec![
        N::new(Role::StaticText)
            .text("Email")
            .frame(line(100.0, 20.0)),
        N::new(Role::TextField).frame(line(120.0, 44.0)),
        N::new(Role::StaticText)
            .text("Password")
            .frame(line(170.0, 20.0)),
        N::new(Role::TextField).frame(line(190.0, 44.0)),
        N::new(Role::StaticText)
            .text("Overlapping")
            .frame(line(110.0, 20.0)),
    ]);
    let field = |relation, anchor: &str| role(Role::TextField).related(relation, text(anchor));

    // When / Then only what's wholly past the anchor counts
    check(
        &screen,
        vec![
            (
                "below Email",
                field(Relation::Below, "Email"),
                &["e3", "e5"],
            ),
            (
                "below Password",
                field(Relation::Below, "Password"),
                &["e5"],
            ),
            (
                "above Password",
                field(Relation::Above, "Password"),
                &["e3"],
            ),
            (
                "overlapping isn't below",
                text("Email").related(Relation::Below, text("Overlapping")),
                &[],
            ),
        ],
    );
}

/// Name, selector, fallbacks, where the answer came from, its refs.
type Row = (&'static str, Sel, Vec<Sel>, Source, &'static [&'static str]);

#[test]
fn a_target_falls_back_in_order_and_a_miss_reports_the_first_ambiguity() {
    // Given one Continue and two cards
    let card = || N::new(Role::Cell).label("Card");
    let screen = screen(vec![N::new(Role::Button).label("Continue"), card(), card()]);
    let missing = || id("signIn.continue");
    let button = || role(Role::Button).label("Continue");
    let cards = || label("Card");

    let rows: [Row; 5] = [
        (
            "the selector",
            button(),
            vec![missing()],
            Source::Selector,
            &["e2"],
        ),
        (
            "the fallback",
            missing(),
            vec![button()],
            Source::Fallback(0),
            &["e2"],
        ),
        (
            "past an ambiguous one",
            cards(),
            vec![missing(), button()],
            Source::Fallback(1),
            &["e2"],
        ),
        (
            "nothing but an ambiguity",
            missing(),
            vec![missing(), cards()],
            Source::Fallback(1),
            &["e3", "e4"],
        ),
        (
            "nothing at all",
            missing(),
            vec![missing()],
            Source::Selector,
            &[],
        ),
    ];
    for (name, selector, fallbacks, source, refs) in rows {
        // Given a target
        let target = Target::with_fallbacks(
            selector.into(),
            fallbacks.into_iter().map(Into::into).collect(),
        );

        // When matching it
        let matcher = matcher();
        let (answer, from) = matcher.matching_target(&target, &screen).unwrap();

        // Then the answer says which selector it came from
        assert_eq!((from, refs_of(&answer)), (source, strings(refs)), "{name}");
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|&item| item.to_owned()).collect()
}

#[test]
fn a_point_selector_is_refused() {
    // Given a point
    let selector = Sel::default().point(0.5, 0.5);

    // When matching
    let error = matcher()
        .matching(&selector.into(), &screen(Vec::new()))
        .unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::InvalidArguments);
}
