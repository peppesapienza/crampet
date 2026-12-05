//! The elements closest to a selector that matched nothing.

use std::collections::HashSet;

use crampet_device::{ElementNode, Snapshot};
use crampet_flows::{ElementSelector, TextMatch};

use super::{SelectorMatcher, VariableValues, normalised_for_matching, text};

/// An element close to a selector that matched nothing, and why: what a reader of a divergence
/// looks at first (`button "Delete card"` for a missing `label: "Delete"`).
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate<'a> {
    pub node: &'a ElementNode,
    /// Strongest first.
    pub likenesses: Vec<Likeness>,
}

/// How an element's attribute compares with one of the selector's keys, both normalised (D16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Likeness {
    /// `None` for `LikenessKind::Role`.
    pub key: Option<LikenessKey>,
    pub kind: LikenessKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LikenessKey {
    Identifier,
    Label,
    Text,
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LikenessKind {
    Equal,
    /// The element's string holds the selector's (`Delete card` for `Delete`).
    Contains,
    /// The selector's string holds the element's.
    ContainedIn,
    /// A word in common, ignoring case.
    SharesWord,
    /// The element's role, when the selector names one.
    Role,
}

impl Likeness {
    pub fn new(key: Option<LikenessKey>, kind: LikenessKind) -> Self {
        Self { key, kind }
    }

    fn weight(self) -> u32 {
        match self.kind {
            LikenessKind::Equal => 4,
            LikenessKind::Contains | LikenessKind::ContainedIn => 3,
            LikenessKind::SharesWord | LikenessKind::Role => 1,
        }
    }
}

impl LikenessKey {
    pub fn as_str(self) -> &'static str {
        match self {
            LikenessKey::Identifier => "identifier",
            LikenessKey::Label => "label",
            LikenessKey::Text => "text",
            LikenessKey::Value => "value",
        }
    }

    fn string(self, node: &ElementNode) -> Option<&str> {
        match self {
            LikenessKey::Identifier => node.identifier.as_deref(),
            LikenessKey::Label => node.label.as_deref(),
            LikenessKey::Text => node.text.as_deref(),
            LikenessKey::Value => node.value.as_deref(),
        }
    }
}

impl LikenessKind {
    /// How `element` compares with `wanted`, both normalised; `None` when they share nothing.
    fn new(wanted: &str, element: &str) -> Option<Self> {
        let element = normalised_for_matching(element);
        if wanted.is_empty() || element.is_empty() {
            return None;
        }
        if element == wanted {
            Some(LikenessKind::Equal)
        } else if text::contains(&element, wanted) {
            Some(LikenessKind::Contains)
        } else if text::contains(wanted, &element) {
            Some(LikenessKind::ContainedIn)
        } else {
            let lowered = element.to_lowercase();
            let words: HashSet<&str> = lowered.split(' ').filter(|w| !w.is_empty()).collect();
            let wanted = wanted.to_lowercase();
            wanted
                .split(' ')
                .any(|word| words.contains(word))
                .then_some(LikenessKind::SharesWord)
        }
    }
}

impl SelectorMatcher {
    /// Up to `limit` elements of `snapshot` closest to `selector`, the closest first, in tree
    /// order when tied; none share anything with it but its role. Unlike `matching`, it looks at
    /// system surfaces too: an alert's buttons are what a missed `handleAlert` tap is nearest to.
    /// Relations and `index` are ignored, and a key whose variable can't be given is skipped, so
    /// a reader without the run's values still gets candidates.
    pub fn nearest<'a>(
        &self,
        selector: &ElementSelector,
        snapshot: &'a Snapshot,
        limit: usize,
    ) -> Vec<Candidate<'a>> {
        let keys = [
            (LikenessKey::Identifier, &selector.identifier),
            (LikenessKey::Label, &selector.label),
            (LikenessKey::Text, &selector.text),
            (LikenessKey::Value, &selector.value),
        ];
        let wanted: Vec<(LikenessKey, String)> = keys
            .into_iter()
            .filter_map(|(key, expected)| {
                let expected = expected.as_ref()?;
                Some((key, comparable(expected, &*self.variables)?))
            })
            .collect();
        let nodes = snapshot
            .root
            .children
            .iter()
            .chain(&snapshot.system)
            .flat_map(ElementNode::pre_order);
        let mut scored: Vec<(Candidate<'a>, u32)> = nodes
            .filter_map(|node| {
                let mut likenesses: Vec<Likeness> = wanted
                    .iter()
                    .filter_map(|(key, string)| {
                        let kind = LikenessKind::new(string, key.string(node)?)?;
                        Some(Likeness::new(Some(*key), kind))
                    })
                    .collect();
                if likenesses.is_empty() {
                    return None;
                }
                if selector.role == Some(node.role) {
                    likenesses.push(Likeness::new(None, LikenessKind::Role));
                }
                likenesses.sort_by_key(|likeness| std::cmp::Reverse(likeness.weight()));
                let score = likenesses.iter().map(|likeness| likeness.weight()).sum();
                Some((Candidate { node, likenesses }, score))
            })
            .collect();
        // A stable sort: ties keep tree order.
        scored.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        scored
            .into_iter()
            .take(limit)
            .map(|(candidate, _)| candidate)
            .collect()
    }
}

/// The string to compare with, normalised: a template resolved, a pattern as written. `None`
/// when a variable can't be resolved.
fn comparable(expected: &TextMatch, variables: &VariableValues) -> Option<String> {
    let string = match expected {
        TextMatch::Equals(template) | TextMatch::Contains(template) => {
            template.resolved(variables).ok()?
        }
        TextMatch::Matches(pattern) => pattern.clone(),
    };
    Some(normalised_for_matching(&string))
}
