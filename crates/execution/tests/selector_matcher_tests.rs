//! Ported from `SelectorMatcherTests`.

mod support;

use crampet_device::Snapshot;
use crampet_execution::{Match, SelectorMatcher, Source};
use crampet_flows::{
    ElementSelector, Relation, SelectorKeys, Target, Template, TextMatch, Variable,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Rect, Role};
use support::{N, equals, equals_template, relations, screen, screen_with, selector};

fn matcher() -> SelectorMatcher {
    SelectorMatcher::new(|variable| match variable {
        Variable::Value(name) if name == "EMAIL" => Ok("ada@example.com".to_owned()),
        _ => Err(CrampetError::new(
            Code::InvalidArguments,
            format!("no {variable}"),
        )),
    })
}

fn found<'a>(selector: &ElementSelector, snapshot: &'a Snapshot) -> Match<'a> {
    matcher().matching(selector, snapshot).expect("a match")
}

/// The ref of the one match, or `None`.
fn r#ref(selector: &ElementSelector, snapshot: &Snapshot) -> Option<String> {
    match found(selector, snapshot) {
        Match::One(node) => Some(node.r#ref.to_string()),
        _ => None,
    }
}

/// The refs of an ambiguous match.
fn refs(selector: &ElementSelector, snapshot: &Snapshot) -> Vec<String> {
    refs_of(&found(selector, snapshot))
}

fn refs_of(found: &Match<'_>) -> Vec<String> {
    match found {
        Match::Ambiguous(nodes) => nodes.iter().map(|node| node.r#ref.to_string()).collect(),
        _ => Vec::new(),
    }
}

/// A `located` answer naming one element, as `Option` compares with it.
#[allow(clippy::unnecessary_wraps)]
fn one(r#ref: &str) -> Option<String> {
    Some(r#ref.to_owned())
}

fn keys() -> SelectorKeys {
    SelectorKeys::default()
}

#[test]
fn matches_every_key_exactly() {
    let screen = screen(vec![
        N::new(Role::TextField).id("signIn.email").label("Email"),
        N::new(Role::Button).label("Continue"),
        N::new(Role::StaticText).text("Continue"),
        N::new(Role::Switch).label("Notifications").value("1"),
    ]);
    let by_id = selector(SelectorKeys {
        identifier: equals("signIn.email"),
        ..keys()
    });
    assert_eq!(r#ref(&by_id, &screen), one("e2"));
    let button = selector(SelectorKeys {
        role: Some(Role::Button),
        label: equals("Continue"),
        ..keys()
    });
    assert_eq!(r#ref(&button, &screen), one("e3"));
    assert_eq!(
        r#ref(
            &selector(SelectorKeys {
                text: equals("Continue"),
                ..keys()
            }),
            &screen
        ),
        one("e4")
    );
    let on = selector(SelectorKeys {
        label: equals("Notifications"),
        value: equals("1"),
        ..keys()
    });
    assert_eq!(r#ref(&on, &screen), one("e5"));
    let off = selector(SelectorKeys {
        label: equals("Notifications"),
        value: equals("0"),
        ..keys()
    });
    assert_eq!(found(&off, &screen), Match::None);
    let prefix = selector(SelectorKeys {
        identifier: equals("signIn"),
        ..keys()
    });
    assert_eq!(found(&prefix, &screen), Match::None);
}

#[test]
fn normalises_both_sides_but_stays_case_sensitive() {
    let screen = screen(vec![
        N::new(Role::Button).label("  Sign \n in  "),
        N::new(Role::StaticText).text("Cafe\u{301} au lait"),
    ]);
    let label = |label: &str| {
        selector(SelectorKeys {
            label: equals(label),
            ..keys()
        })
    };
    assert_eq!(r#ref(&label("Sign in"), &screen), one("e2"));
    assert_eq!(r#ref(&label(" Sign  in"), &screen), one("e2"));
    let text = selector(SelectorKeys {
        text: equals("Café au lait"),
        ..keys()
    });
    assert_eq!(r#ref(&text, &screen), one("e3"));
    assert_eq!(found(&label("sign in"), &screen), Match::None);
}

/// D79: what Swift's `Regex` reads beyond the `regex` crate; the answers are Swift 6.4's
/// `wholeMatch`. Lookbehind isn't Swift's: `fancy-regex` reads it as well.
#[test]
fn matches_takes_lookaround_and_backreferences() {
    for (pattern, text, matches) in [
        (r"(?=.*\d)[a-z\d]+", "abc1", true),
        (r"(?=.*\d)[a-z\d]+", "abc", false),
        (r"(?!Error).*", "All good", true),
        (r"(?!Error).*", "Error: no", false),
        (r"Total: \$(?<=\$)\d+", "Total: $42", true),
        (r".*(?<!un)read", "3 read", true),
        (r".*(?<!un)read", "3 unread", false),
        (r"(\w+) \1", "bye bye", true),
        (r"(\w+) \1", "bye now", false),
        (r"(?<word>\w+) \k<word>", "ha ha", true),
        (r"(?>a+)b", "aaab", true),
    ] {
        let screen = screen(vec![N::new(Role::StaticText).text(text)]);
        let selector = selector(SelectorKeys {
            text: Some(TextMatch::matching(pattern).unwrap()),
            ..keys()
        });
        assert_eq!(
            r#ref(&selector, &screen).is_some(),
            matches,
            "{pattern} on {text:?}"
        );
    }
}

/// A pattern that backtracks without end fails the step: reading it as "no match" would pass an
/// `assertNotVisible`.
#[test]
fn a_pattern_that_backtracks_too_far_is_an_error() {
    let screen = screen(vec![N::new(Role::StaticText).text(&"a".repeat(64))]);
    let selector = selector(SelectorKeys {
        text: Some(TextMatch::matching(r"(a+)+\1b").unwrap()),
        ..keys()
    });
    let error = matcher().matching(&selector, &screen).unwrap_err();
    assert_eq!(error.code, Code::FlowInvalid);
}

#[test]
fn contains_and_matches_are_opt_in() {
    let screen = screen(vec![
        N::new(Role::StaticText).text("Card ending 4242"),
        N::new(Role::Button).label("Pay €12"),
    ]);
    let contains = |text: &str| {
        selector(SelectorKeys {
            text: Some(TextMatch::Contains(Template::literal(text))),
            ..keys()
        })
    };
    assert_eq!(r#ref(&contains("ending"), &screen), one("e2"));
    assert_eq!(found(&contains("Ending"), &screen), Match::None);
    let pattern = TextMatch::matching(r"Card ending \d{4}").unwrap();
    assert_eq!(
        r#ref(
            &selector(SelectorKeys {
                text: Some(pattern),
                ..keys()
            }),
            &screen
        ),
        one("e2")
    );
    let partial = TextMatch::matching(r"ending \d{4}").unwrap();
    assert_eq!(
        found(
            &selector(SelectorKeys {
                text: Some(partial),
                ..keys()
            }),
            &screen
        ),
        Match::None
    );
}

#[test]
fn resolves_variables() {
    let screen = screen(vec![
        N::new(Role::StaticText).text("Signed in as ada@example.com"),
    ]);
    let signed_in = selector(SelectorKeys {
        text: equals_template("Signed in as ${vars.EMAIL}"),
        ..keys()
    });
    assert_eq!(r#ref(&signed_in, &screen), one("e2"));
    let unknown = selector(SelectorKeys {
        text: equals_template("${vars.NAME}"),
        ..keys()
    });
    assert!(matcher().matching(&unknown, &screen).is_err());
}

#[test]
fn several_matches_are_ambiguous_unless_indexed() {
    let screen = screen(vec![
        N::new(Role::Cell).label("Card"),
        N::new(Role::Cell).label("Card"),
        N::new(Role::Cell).label("Card"),
    ]);
    let card = |index: Option<i64>| {
        selector(SelectorKeys {
            label: equals("Card"),
            index,
            ..keys()
        })
    };
    assert_eq!(refs(&card(None), &screen), ["e2", "e3", "e4"]);
    assert_eq!(r#ref(&card(Some(1)), &screen), one("e3"));
    assert_eq!(found(&card(Some(3)), &screen), Match::None);
}

#[test]
fn counts_a_node_nested_in_its_twin_once() {
    // SwiftUI's alert buttons on iOS 27: the inner twin's children stay findable.
    let screen = screen(vec![N::new(Role::Alert).label("Delete card?").children(
        vec![
        N::new(Role::Button)
            .id("suc.deleteCancel")
            .label("Cancel")
            .children(vec![N::new(Role::Button)
                .id("suc.deleteCancel")
                .label("Cancel")
                .children(vec![N::new(Role::StaticText).text("Cancel")])]),
    ],
    )]);
    let by_id = selector(SelectorKeys {
        identifier: equals("suc.deleteCancel"),
        ..keys()
    });
    assert_eq!(r#ref(&by_id, &screen), one("e3"));
    assert_eq!(
        r#ref(
            &selector(SelectorKeys {
                text: equals("Cancel"),
                ..keys()
            }),
            &screen
        ),
        one("e5")
    );
}

#[test]
fn counts_a_text_that_repeats_its_parent_once() {
    // A NavigationLink row: SwiftUI puts the button's title inside it as a static text.
    let row = "Single-use card";
    let screen = screen(vec![N::new(Role::List).id("pay.list").children(vec![
        N::new(Role::Cell).children(vec![N::new(Role::Button)
            .label(row)
            .children(vec![N::new(Role::StaticText).label(row).text(row)])]),
    ])]);
    assert_eq!(
        r#ref(
            &selector(SelectorKeys {
                label: equals(row),
                ..keys()
            }),
            &screen
        ),
        one("e4")
    );
    let button = selector(SelectorKeys {
        role: Some(Role::Button),
        label: equals(row),
        ..keys()
    });
    assert_eq!(r#ref(&button, &screen), one("e4"));
    // A selector the button doesn't match still finds the text.
    let text = selector(SelectorKeys {
        role: Some(Role::StaticText),
        label: equals(row),
        ..keys()
    });
    assert_eq!(r#ref(&text, &screen), one("e5"));
    assert_eq!(
        r#ref(
            &selector(SelectorKeys {
                text: equals(row),
                ..keys()
            }),
            &screen
        ),
        one("e5")
    );
    // Relations still see the text (D24).
    let containing = selector(SelectorKeys {
        role: Some(Role::Button),
        relations: relations(vec![(
            Relation::ContainsChild,
            selector(SelectorKeys {
                label: equals(row),
                ..keys()
            }),
        )]),
        ..keys()
    });
    assert_eq!(r#ref(&containing, &screen), one("e4"));
    let in_a_cell = selector(SelectorKeys {
        label: equals(row),
        relations: relations(vec![(
            Relation::ChildOf,
            selector(SelectorKeys {
                role: Some(Role::Cell),
                ..keys()
            }),
        )]),
        ..keys()
    });
    assert_eq!(r#ref(&in_a_cell, &screen), one("e4"));
    // An index counts what a user sees.
    let first = selector(SelectorKeys {
        label: equals(row),
        index: Some(0),
        ..keys()
    });
    assert_eq!(r#ref(&first, &screen), one("e4"));
    let second = selector(SelectorKeys {
        label: equals(row),
        index: Some(1),
        ..keys()
    });
    assert_eq!(found(&second, &screen), Match::None);
}

#[test]
fn echoes_of_several_elements_leave_them_ambiguous() {
    let cell = || {
        N::new(Role::Cell).children(vec![
            N::new(Role::Button)
                .label("Card")
                .children(vec![N::new(Role::StaticText).label("Card")]),
        ])
    };
    let screen = screen(vec![cell(), cell()]);
    assert_eq!(
        refs(
            &selector(SelectorKeys {
                label: equals("Card"),
                ..keys()
            }),
            &screen
        ),
        ["e3", "e6"]
    );
}

#[test]
fn a_text_with_its_own_identifier_is_not_an_echo() {
    let screen =
        screen(vec![N::new(Role::Button).label("Done").children(vec![
            N::new(Role::StaticText).id("done.text").label("Done"),
        ])]);
    assert_eq!(
        refs(
            &selector(SelectorKeys {
                label: equals("Done"),
                ..keys()
            }),
            &screen
        ),
        ["e2", "e3"]
    );
}

#[test]
fn an_echo_inside_a_twin_counts_as_the_outer_one() {
    let screen = screen(vec![N::new(Role::Alert).label("Delete card?").children(
        vec![
        N::new(Role::Button)
            .id("suc.deleteCancel")
            .label("Cancel")
            .children(vec![N::new(Role::Button)
                .id("suc.deleteCancel")
                .label("Cancel")
                .children(vec![N::new(Role::StaticText).label("Cancel")])]),
    ],
    )]);
    assert_eq!(
        r#ref(
            &selector(SelectorKeys {
                label: equals("Cancel"),
                ..keys()
            }),
            &screen
        ),
        one("e3")
    );
    let text = selector(SelectorKeys {
        role: Some(Role::StaticText),
        label: equals("Cancel"),
        ..keys()
    });
    assert_eq!(r#ref(&text, &screen), one("e5"));
}

#[test]
fn searches_only_the_apps_descendants() {
    let screen = screen_with(
        &N::new(Role::Application)
            .label("SampleApp")
            .children(vec![N::new(Role::Button).label("Save")]),
        &[N::new(Role::Alert)
            .label("Save Password?")
            .children(vec![N::new(Role::Button).label("Not Now")])],
    );
    let label = |label: &str| {
        selector(SelectorKeys {
            label: equals(label),
            ..keys()
        })
    };
    assert_eq!(found(&label("SampleApp"), &screen), Match::None);
    assert_eq!(found(&label("Not Now"), &screen), Match::None);
    assert_eq!(r#ref(&label("Save"), &screen), one("e2"));
}

#[test]
fn relations_hold_against_any_matching_anchor() {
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
    let related = |keys_: SelectorKeys, relation: Relation, anchor: ElementSelector| {
        selector(SelectorKeys {
            relations: relations(vec![(relation, anchor)]),
            ..keys_
        })
    };
    let cell = selector(SelectorKeys {
        role: Some(Role::Cell),
        ..keys()
    });
    let edit = SelectorKeys {
        label: equals("Edit"),
        ..keys()
    };
    let edit_in_a_cell = related(edit.clone(), Relation::ChildOf, cell);
    assert_eq!(r#ref(&edit_in_a_cell, &screen), one("e5"));
    let list = selector(SelectorKeys {
        identifier: equals("pay.list"),
        ..keys()
    });
    let edit_in_the_list = related(edit, Relation::ChildOf, list);
    assert_eq!(r#ref(&edit_in_the_list, &screen), one("e5"));
    let cells = SelectorKeys {
        role: Some(Role::Cell),
        ..keys()
    };
    let card_b = related(
        cells.clone(),
        Relation::ContainsChild,
        selector(SelectorKeys {
            text: equals("Card B"),
            ..keys()
        }),
    );
    assert_eq!(r#ref(&card_b, &screen), one("e6"));
    let cells_with_text = related(
        cells,
        Relation::ContainsChild,
        selector(SelectorKeys {
            role: Some(Role::StaticText),
            ..keys()
        }),
    );
    assert_eq!(refs(&cells_with_text, &screen), ["e3", "e6"]);
}

#[test]
fn an_edit_in_each_cell_is_ambiguous() {
    let cell = || N::new(Role::Cell).children(vec![N::new(Role::Button).label("Edit")]);
    let screen = screen(vec![cell(), cell()]);
    let edit_in_a_cell = selector(SelectorKeys {
        label: equals("Edit"),
        relations: relations(vec![(
            Relation::ChildOf,
            selector(SelectorKeys {
                role: Some(Role::Cell),
                ..keys()
            }),
        )]),
        ..keys()
    });
    assert_eq!(refs(&edit_in_a_cell, &screen), ["e3", "e5"]);
}

#[test]
fn below_and_above_mean_entirely() {
    let screen = screen(vec![
        N::new(Role::StaticText)
            .text("Email")
            .frame(Rect::new(0.0, 100.0, 300.0, 20.0)),
        N::new(Role::TextField).frame(Rect::new(0.0, 120.0, 300.0, 44.0)),
        N::new(Role::StaticText)
            .text("Password")
            .frame(Rect::new(0.0, 170.0, 300.0, 20.0)),
        N::new(Role::TextField).frame(Rect::new(0.0, 190.0, 300.0, 44.0)),
        N::new(Role::StaticText)
            .text("Overlapping")
            .frame(Rect::new(0.0, 110.0, 300.0, 20.0)),
    ]);
    let text = |text: &str| {
        selector(SelectorKeys {
            text: equals(text),
            ..keys()
        })
    };
    let field = |relation: Relation, anchor: ElementSelector| {
        selector(SelectorKeys {
            role: Some(Role::TextField),
            relations: relations(vec![(relation, anchor)]),
            ..keys()
        })
    };
    assert_eq!(
        refs(&field(Relation::Below, text("Email")), &screen),
        ["e3", "e5"]
    );
    assert_eq!(
        r#ref(&field(Relation::Below, text("Password")), &screen),
        one("e5")
    );
    assert_eq!(
        r#ref(&field(Relation::Above, text("Password")), &screen),
        one("e3")
    );
    let below_overlapping = selector(SelectorKeys {
        text: equals("Email"),
        relations: relations(vec![(Relation::Below, text("Overlapping"))]),
        ..keys()
    });
    assert_eq!(found(&below_overlapping, &screen), Match::None);
}

#[test]
fn a_target_falls_back_in_order() {
    let screen = screen(vec![
        N::new(Role::Button).label("Continue"),
        N::new(Role::Cell).label("Card"),
        N::new(Role::Cell).label("Card"),
    ]);
    let by_id = selector(SelectorKeys {
        identifier: equals("signIn.continue"),
        ..keys()
    });
    let by_label = selector(SelectorKeys {
        role: Some(Role::Button),
        label: equals("Continue"),
        ..keys()
    });
    let cards = selector(SelectorKeys {
        label: equals("Card"),
        ..keys()
    });
    let matcher = matcher();

    let target = Target::with_fallbacks(by_label.clone(), vec![by_id.clone()]);
    let (_, primary) = matcher.matching_target(&target, &screen).unwrap();
    assert_eq!(primary, Source::Selector);
    let target = Target::with_fallbacks(by_id.clone(), vec![by_label.clone()]);
    let (drifted, source) = matcher.matching_target(&target, &screen).unwrap();
    assert_eq!(source, Source::Fallback(0));
    assert!(matches!(drifted, Match::One(node) if node.r#ref.as_str() == "e2"));
    let target = Target::with_fallbacks(cards, vec![by_id, by_label]);
    let (_, skips_ambiguous) = matcher.matching_target(&target, &screen).unwrap();
    assert_eq!(skips_ambiguous, Source::Fallback(1));
}

#[test]
fn a_miss_reports_the_first_ambiguous_result() {
    let screen = screen(vec![
        N::new(Role::Cell).label("Card"),
        N::new(Role::Cell).label("Card"),
    ]);
    let by_id = selector(SelectorKeys {
        identifier: equals("pay.card"),
        ..keys()
    });
    let cards = selector(SelectorKeys {
        label: equals("Card"),
        ..keys()
    });
    let matcher = matcher();
    let target = Target::with_fallbacks(by_id.clone(), vec![by_id.clone(), cards]);
    let (ambiguous, source) = matcher.matching_target(&target, &screen).unwrap();
    assert_eq!(source, Source::Fallback(1));
    assert_eq!(refs_of(&ambiguous), ["e2", "e3"]);
    let target = Target::with_fallbacks(by_id.clone(), vec![by_id]);
    let (nothing, source) = matcher.matching_target(&target, &screen).unwrap();
    assert_eq!(source, Source::Selector);
    assert_eq!(nothing, Match::None);
}

#[test]
fn refuses_a_point_selector() {
    let point = selector(SelectorKeys {
        point: Some(Point::new(0.5, 0.5)),
        ..keys()
    });
    let error = matcher().matching(&point, &screen(Vec::new())).unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}
