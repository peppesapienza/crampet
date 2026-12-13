//! What to assert instead of a list or scroll view (#342): `SwiftUI` doesn't always report a
//! container's identifier, while what's inside it is in every snapshot of the screen.

use crampet_device::trace::Target;
use crampet_device::{ElementFingerprint, ElementNode};
use crampet_flows::{ElementSelector, Grade};
use crampet_primitives::{Rect, Role};

use super::selectors::{by_role, inside, selectable, selectors};

/// The element inside the list or scroll view `target` to assert in its place, with its selector,
/// scoped to a container of that role: never by the container's identifier, which may be gone.
///
/// One a step acted on, else one with an identifier, else one whose label isn't the text it shows.
/// `None` when `target` is neither, or holds no such element: text may be data, which changes.
pub(super) fn stand_in(
    target: &Target,
    acted: &[ElementFingerprint],
) -> Option<(ElementFingerprint, ElementSelector)> {
    let role = target.fingerprint.role;
    if !matches!(role, Role::List | Role::ScrollView) {
        return None;
    }
    let screen = &target.screen;
    let container = screen
        .root
        .first(&|node| screen.fingerprint(&node.r#ref).as_ref() == Some(&target.fingerprint))?;
    let mut nodes = Vec::new();
    descendants(container, &mut nodes);
    let viewport = Rect::new(0.0, 0.0, screen.screen.width, screen.screen.height);
    let mut candidates: Vec<(bool, &ElementNode)> = nodes
        .into_iter()
        .filter(|node| !matches!(node.role, Role::Image | Role::ScrollBar))
        .filter(|node| within(node.frame, container.frame) && within(node.frame, viewport))
        .map(|node| (acted.iter().any(|seen| same(seen, node)), node))
        .filter(|(was_acted, node)| *was_acted || node.identifier.is_some() || has_a_name(node))
        .collect();
    candidates.sort_by(|(a_acted, a), (b_acted, b)| {
        (!a_acted, a.identifier.is_none())
            .cmp(&(!b_acted, b.identifier.is_none()))
            .then_with(|| {
                off_middle(a.frame, container.frame)
                    .total_cmp(&off_middle(b.frame, container.frame))
            })
    });
    // One copy of the screen for every candidate tried.
    let mut probe = target.clone();
    candidates.into_iter().find_map(|(was_acted, node)| {
        probe.fingerprint = screen.fingerprint(&node.r#ref)?;
        let selector = selectors(&probe, false)
            .ok()?
            .into_iter()
            // Unique on the whole screen; a relation could name the container again.
            .find(|selector| {
                selector.relations.is_empty() && matches!(selector.grade(), Grade::A | Grade::B)
            })?;
        // A repeated identifier leaves the text, which only a step or a name vouches for.
        if !(was_acted || selector.identifier.is_some() || has_a_name(node)) {
            return None;
        }
        let scope = by_role(role, None, None).ok()?;
        Some((probe.fingerprint.clone(), inside(&selector, &scope).ok()?))
    })
}

fn descendants<'a>(node: &'a ElementNode, into: &mut Vec<&'a ElementNode>) {
    for child in &node.children {
        into.push(child);
        descendants(child, into);
    }
}

fn within(inner: Rect, outer: Rect) -> bool {
    inner.width > 0.0
        && inner.height > 0.0
        && inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y + inner.height <= outer.y + outer.height
}

/// The same element, wherever it has scrolled to. Not by its ancestry: that holds the container's
/// identifier, which one snapshot may have and another not.
fn same(seen: &ElementFingerprint, node: &ElementNode) -> bool {
    seen.role == node.role
        && seen.identifier == node.identifier
        && seen.label == node.label
        && seen.text == node.text
}

/// Whether the label names the element instead of showing its content: a control's, not the text
/// of a `staticText`, and with no digit, as a balance or a date has.
fn has_a_name(node: &ElementNode) -> bool {
    node.role != Role::StaticText
        && node.label.as_deref().is_some_and(|label| {
            selectable(label).is_some()
                && node.text.as_deref() != Some(label)
                && !label.chars().any(char::is_numeric)
        })
}

/// The squared distance between the centres.
fn off_middle(frame: Rect, container: Rect) -> f64 {
    let x = frame.x + frame.width / 2.0 - (container.x + container.width / 2.0);
    let y = frame.y + frame.height / 2.0 - (container.y + container.height / 2.0);
    x * x + y * y
}
