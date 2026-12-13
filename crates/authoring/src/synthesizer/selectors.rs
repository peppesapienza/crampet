//! The selectors that find a traced element alone on its screen.

use std::sync::LazyLock;

use crampet_device::Ancestor;
use crampet_device::trace::Target;
use crampet_execution::{Match, SelectorMatcher};
use crampet_flows::{ElementSelector, Relation, SelectorKeys, Template, TextMatch};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Point, Role};

use crate::{invalid, is_blank};

static MATCHER: LazyLock<SelectorMatcher> = LazyLock::new(|| {
    SelectorMatcher::new(|variable| {
        // Synthesis writes literals only.
        Err(CrampetError::new(
            Code::Internal,
            format!("A synthesised selector has {variable}"),
        ))
    })
});

/// The selectors that find this element alone on its screen, best first (docs/03-domain-model.md,
/// Authoring). "Alone" is what a run would see (`SelectorMatcher`, D16, D21), and the match must
/// have this fingerprint (D33).
///
/// `allowing_point`: a `point` comes last; only `tapOn` can run one. `INVALID_ARGS` for an element
/// on a system surface, which flows answer with `handleAlert`, or when nothing finds it alone and
/// a point isn't allowed.
pub(super) fn selectors(
    target: &Target,
    allowing_point: bool,
) -> Result<Vec<ElementSelector>, CrampetError> {
    let fingerprint = &target.fingerprint;
    if fingerprint.is_system {
        return Err(invalid(format!(
            "A traced action targets {} on a system surface, which flows can't select",
            fingerprint.role.as_str()
        ))
        .with_hint("System prompts are `handleAlert` steps or the runner's interruptions (D15)"));
    }
    let anchors = fingerprint
        .ancestry
        .iter()
        .map(anchor)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let identified = fingerprint
        .identifier
        .as_deref()
        .and_then(selectable)
        .map(|identifier| {
            ElementSelector::new(SelectorKeys {
                identifier: Some(literal(identifier)),
                ..SelectorKeys::default()
            })
        })
        .transpose()?;
    // The label first: what a user reads, and iOS's accessible name (D64).
    let mut named = Vec::new();
    if let Some(label) = fingerprint.label.as_deref().and_then(selectable) {
        named.push(by_role(fingerprint.role, Some(label), None)?);
    }
    if let Some(text) = fingerprint.text.as_deref().and_then(selectable)
        && Some(text) != fingerprint.label.as_deref()
    {
        named.push(by_role(fingerprint.role, None, Some(text))?);
    }
    let by_name: Vec<ElementSelector> = identified.into_iter().chain(named.clone()).collect();
    let mut found = Vec::new();
    for name in &by_name {
        let mut candidates = vec![name.clone()];
        for anchor in &anchors {
            candidates.push(inside(name, anchor)?);
        }
        for candidate in candidates {
            if finds(target, &candidate)? {
                found.push(candidate);
            }
        }
    }
    let role = by_role(fingerprint.role, None, None)?;
    if finds(target, &role)? {
        found.push(role.clone());
    }
    for base in named.iter().chain(std::iter::once(&role)) {
        if let Some(indexed) = indexed(target, base)?
            && finds(target, &indexed)?
        {
            found.push(indexed);
        }
    }
    if allowing_point {
        found.push(point(target)?);
    }
    if found.is_empty() {
        return Err(invalid(format!(
            "No selector finds the traced {} alone on its screen",
            fingerprint.role.as_str()
        ))
        .with_hint("Give it an accessibility identifier"));
    }
    Ok(found)
}

fn finds(target: &Target, selector: &ElementSelector) -> Result<bool, CrampetError> {
    let Match::One(node) = MATCHER.matching(selector, &target.screen)? else {
        return Ok(false);
    };
    Ok(target.screen.fingerprint(&node.r#ref).as_ref() == Some(&target.fingerprint))
}

/// `base` with the index of this element among its matches, in tree order.
fn indexed(
    target: &Target,
    base: &ElementSelector,
) -> Result<Option<ElementSelector>, CrampetError> {
    let Match::Ambiguous(nodes) = MATCHER.matching(base, &target.screen)? else {
        return Ok(None);
    };
    let Some(index) = nodes.iter().position(|node| {
        target.screen.fingerprint(&node.r#ref).as_ref() == Some(&target.fingerprint)
    }) else {
        return Ok(None);
    };
    let index = i64::try_from(index).unwrap_or(i64::MAX);
    with(base, Some(index), base.relations.clone()).map(Some)
}

/// The middle of its frame, normalised to the screen and rounded to a thousandth.
fn point(target: &Target) -> Result<ElementSelector, CrampetError> {
    let frame = target.fingerprint.frame;
    let screen = target.screen.screen;
    let normalised = |value: f64, length: f64| {
        if length > 0.0 {
            ((value / length).clamp(0.0, 1.0) * 1000.0).round() / 1000.0
        } else {
            0.5
        }
    };
    ElementSelector::new(SelectorKeys {
        point: Some(Point {
            x: normalised(frame.x + frame.width / 2.0, screen.width),
            y: normalised(frame.y + frame.height / 2.0, screen.height),
        }),
        ..SelectorKeys::default()
    })
}

/// The ancestor by its identifier, else its role and label or text; `None` when it has none.
fn anchor(ancestor: &Ancestor) -> Result<Option<ElementSelector>, CrampetError> {
    if let Some(identifier) = ancestor.identifier.as_deref().and_then(selectable) {
        ElementSelector::new(SelectorKeys {
            identifier: Some(literal(identifier)),
            ..SelectorKeys::default()
        })
        .map(Some)
    } else if let Some(label) = ancestor.label.as_deref().and_then(selectable) {
        by_role(ancestor.role, Some(label), None).map(Some)
    } else if let Some(text) = ancestor.text.as_deref().and_then(selectable) {
        by_role(ancestor.role, None, Some(text)).map(Some)
    } else {
        Ok(None)
    }
}

pub(super) fn by_role(
    role: Role,
    label: Option<&str>,
    text: Option<&str>,
) -> Result<ElementSelector, CrampetError> {
    ElementSelector::new(SelectorKeys {
        role: Some(role),
        label: label.map(literal),
        text: text.map(literal),
        ..SelectorKeys::default()
    })
}

pub(super) fn inside(
    selector: &ElementSelector,
    anchor: &ElementSelector,
) -> Result<ElementSelector, CrampetError> {
    let mut relations = selector.relations.clone();
    relations.insert(Relation::ChildOf, anchor.clone());
    with(selector, selector.index, relations)
}

fn with(
    selector: &ElementSelector,
    index: Option<i64>,
    relations: std::collections::BTreeMap<Relation, ElementSelector>,
) -> Result<ElementSelector, CrampetError> {
    ElementSelector::new(SelectorKeys {
        identifier: selector.identifier.clone(),
        role: selector.role,
        label: selector.label.clone(),
        text: selector.text.clone(),
        value: selector.value.clone(),
        index,
        relations,
        point: None,
    })
}

/// Exactly this text, from the app: a `$` in it is the app's, not a variable.
pub(super) fn literal(text: &str) -> TextMatch {
    TextMatch::Equals(Template::literal(text))
}

/// Whether redaction put a `${secrets.NAME}` here: the run sees the value, so it can't match.
pub(super) fn holds_secret(text: &str) -> bool {
    Template::new(text).is_ok_and(|template| template.contains_secret())
}

/// This string, if a selector can use it.
pub(super) fn selectable(text: &str) -> Option<&str> {
    if is_blank(text) || holds_secret(text) {
        None
    } else {
        Some(text)
    }
}
