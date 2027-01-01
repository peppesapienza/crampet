//! The elements closest to a selector that matched nothing, for a reader of a divergence.

use crate::support;

use crampet_device::Snapshot;
use crampet_execution::{Likeness, LikenessKey, LikenessKind, SelectorMatcher};
use crampet_flows::{ElementSelector, Variable};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Role};
use support::{N, Sel, id, label, role, screen, screen_with, text};

fn matcher() -> SelectorMatcher {
    SelectorMatcher::new(|variable| match variable {
        Variable::Value(name) if name == "CARD" => Ok("Delete card".to_owned()),
        _ => Err(CrampetError::new(
            Code::InvalidArguments,
            format!("no {variable}"),
        )),
    })
}

/// The three nearest elements' refs and what makes each one near.
fn nearest(selector: Sel, snapshot: &Snapshot) -> Vec<(String, Vec<Likeness>)> {
    matcher()
        .nearest(&ElementSelector::from(selector), snapshot, 3)
        .into_iter()
        .map(|candidate| (candidate.node.r#ref.to_string(), candidate.likenesses))
        .collect()
}

fn likeness(key: LikenessKey, kind: LikenessKind) -> Likeness {
    Likeness::new(Some(key), kind)
}

#[test]
fn candidates_are_ranked_by_how_close_they_are_system_surfaces_included() {
    // Given a Delete card button in the app and in a system alert
    let screen = screen_with(
        &N::new(Role::Application).children(vec![N::new(Role::Button).label("Delete card")]),
        &[N::new(Role::Alert).label("Delete card?").children(vec![
            N::new(Role::Button).label("Cancel"),
            N::new(Role::Button).label("Delete card"),
        ])],
    );

    // When looking for a button that's nearly that
    let found = nearest(role(Role::Button).label("Delete"), &screen);

    // Then buttons that share the label come before the alert that does
    let refs: Vec<&str> = found.iter().map(|(r#ref, _)| r#ref.as_str()).collect();
    assert_eq!(refs, ["e2", "e5", "e3"]);
    let contains = likeness(LikenessKey::Label, LikenessKind::Contains);
    assert_eq!(
        found[0].1,
        [contains, Likeness::new(None, LikenessKind::Role)]
    );
    assert_eq!(found[2].1, [contains]);
}

#[test]
fn every_key_is_compared_after_normalising() {
    // Given elements named by different keys
    let screen = screen(vec![
        N::new(Role::TextField).id("signIn.email"),
        N::new(Role::StaticText).text("Sign  in"),
        N::new(Role::Button).label("Continue to Pay"),
        N::new(Role::Image).label("Logo"),
    ]);

    for (selector, expected) in [
        (
            id("signIn.emailField"),
            likeness(LikenessKey::Identifier, LikenessKind::ContainedIn),
        ),
        (
            text("Sign in"),
            likeness(LikenessKey::Text, LikenessKind::Equal),
        ),
        (
            label("pay now"),
            likeness(LikenessKey::Label, LikenessKind::SharesWord),
        ),
    ] {
        // When looking for the nearest
        let found = nearest(selector, &screen);

        // Then only the element alike in that key is near
        let likenesses: Vec<Vec<Likeness>> = found.into_iter().map(|(_, l)| l).collect();
        assert_eq!(likenesses, [vec![expected]]);
    }
}

#[test]
fn a_variable_is_resolved_and_an_unknown_one_is_skipped() {
    // Given a Delete card button
    let screen = screen(vec![N::new(Role::Button).label("Delete card")]);

    // When / Then a known variable compares by its value
    assert_eq!(
        nearest(label("${vars.CARD}"), &screen),
        [(
            "e2".to_owned(),
            vec![likeness(LikenessKey::Label, LikenessKind::Equal)]
        )]
    );

    // When / Then an unknown one gives nothing to compare
    assert_eq!(nearest(label("${vars.OTHER}"), &screen), []);
}

#[test]
fn equals_keep_tree_order_up_to_the_limit() {
    // Given four identical buttons
    let pay = || N::new(Role::Button).label("Pay");
    let screen = screen(vec![pay(), pay(), pay(), pay()]);

    // When asking for three
    let found = nearest(label("Pay now"), &screen);

    // Then the first three, in order
    let refs: Vec<&str> = found.iter().map(|(r#ref, _)| r#ref.as_str()).collect();
    assert_eq!(refs, ["e2", "e3", "e4"]);
}

#[test]
fn an_element_sharing_only_the_role_is_not_near() {
    // Given a Cancel button
    let screen = screen(vec![N::new(Role::Button).label("Cancel")]);

    // When / Then a Delete button has no neighbour
    assert_eq!(nearest(role(Role::Button).label("Delete"), &screen), []);
}
