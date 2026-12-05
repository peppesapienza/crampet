//! Ported from `SelectorMatcherNearestTests`: the elements closest to a selector that matched
//! nothing, for a reader of a divergence.

mod support;

use crampet_execution::{Likeness, LikenessKey, LikenessKind, SelectorMatcher};
use crampet_flows::{SelectorKeys, Variable};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Role};
use support::{N, equals, equals_template, screen, screen_with, selector};

fn matcher() -> SelectorMatcher {
    SelectorMatcher::new(|variable| match variable {
        Variable::Value(name) if name == "CARD" => Ok("Delete card".to_owned()),
        _ => Err(CrampetError::new(
            Code::InvalidArguments,
            format!("no {variable}"),
        )),
    })
}

fn keys() -> SelectorKeys {
    SelectorKeys::default()
}

fn likeness(key: Option<LikenessKey>, kind: LikenessKind) -> Likeness {
    Likeness::new(key, kind)
}

#[test]
fn ranks_the_alerts_buttons_by_how_close_their_labels_are() {
    let screen = screen_with(
        &N::new(Role::Application).children(vec![N::new(Role::Button).label("Delete card")]),
        &[N::new(Role::Alert).label("Delete card?").children(vec![
            N::new(Role::Button).label("Cancel"),
            N::new(Role::Button).label("Delete card"),
        ])],
    );

    let delete = selector(SelectorKeys {
        role: Some(Role::Button),
        label: equals("Delete"),
        ..keys()
    });
    let nearest = matcher().nearest(&delete, &screen, 3);

    let refs: Vec<&str> = nearest.iter().map(|c| c.node.r#ref.as_str()).collect();
    assert_eq!(refs, ["e2", "e5", "e3"]);
    assert_eq!(
        nearest[0].likenesses,
        [
            likeness(Some(LikenessKey::Label), LikenessKind::Contains),
            likeness(None, LikenessKind::Role),
        ]
    );
    assert_eq!(
        nearest[2].likenesses,
        [likeness(Some(LikenessKey::Label), LikenessKind::Contains)]
    );
}

#[test]
fn compares_every_key_after_normalising() {
    let screen = screen(vec![
        N::new(Role::TextField).id("signIn.email"),
        N::new(Role::StaticText).text("Sign  in"),
        N::new(Role::Button).label("Continue to Pay"),
        N::new(Role::Image).label("Logo"),
    ]);
    let likenesses = |keys_: SelectorKeys| -> Vec<Vec<Likeness>> {
        matcher()
            .nearest(&selector(keys_), &screen, 3)
            .into_iter()
            .map(|candidate| candidate.likenesses)
            .collect()
    };

    assert_eq!(
        likenesses(SelectorKeys {
            identifier: equals("signIn.emailField"),
            ..keys()
        }),
        [vec![likeness(
            Some(LikenessKey::Identifier),
            LikenessKind::ContainedIn
        )]]
    );
    assert_eq!(
        likenesses(SelectorKeys {
            text: equals("Sign in"),
            ..keys()
        }),
        [vec![likeness(Some(LikenessKey::Text), LikenessKind::Equal)]]
    );
    assert_eq!(
        likenesses(SelectorKeys {
            label: equals("pay now"),
            ..keys()
        }),
        [vec![likeness(
            Some(LikenessKey::Label),
            LikenessKind::SharesWord
        )]]
    );
}

#[test]
fn resolves_variables_and_skips_the_ones_it_cant_give() {
    let screen = screen(vec![N::new(Role::Button).label("Delete card")]);

    let known = matcher().nearest(
        &selector(SelectorKeys {
            label: equals_template("${vars.CARD}"),
            ..keys()
        }),
        &screen,
        3,
    );
    let unknown = matcher().nearest(
        &selector(SelectorKeys {
            label: equals_template("${vars.OTHER}"),
            ..keys()
        }),
        &screen,
        3,
    );

    let known: Vec<Vec<Likeness>> = known.into_iter().map(|c| c.likenesses).collect();
    assert_eq!(
        known,
        [vec![likeness(
            Some(LikenessKey::Label),
            LikenessKind::Equal
        )]]
    );
    assert_eq!(unknown, [] as [crampet_execution::Candidate<'_>; 0]);
}

#[test]
fn keeps_the_limit_and_tree_order_among_equals() {
    let pay = || N::new(Role::Button).label("Pay");
    let screen = screen(vec![pay(), pay(), pay(), pay()]);

    let nearest = matcher().nearest(
        &selector(SelectorKeys {
            label: equals("Pay now"),
            ..keys()
        }),
        &screen,
        3,
    );

    let refs: Vec<&str> = nearest.iter().map(|c| c.node.r#ref.as_str()).collect();
    assert_eq!(refs, ["e2", "e3", "e4"]);
}

#[test]
fn an_element_sharing_only_the_role_isnt_near() {
    let screen = screen(vec![N::new(Role::Button).label("Cancel")]);

    let delete = selector(SelectorKeys {
        role: Some(Role::Button),
        label: equals("Delete"),
        ..keys()
    });
    assert_eq!(
        matcher().nearest(&delete, &screen, 3),
        [] as [crampet_execution::Candidate<'_>; 0]
    );
}
