//! Which element a step means, and how robust that choice is.

use std::collections::BTreeMap;

use crampet_primitives::{CrampetError, Keyword, Point, Role};

use crate::flow::flow_invalid;
use crate::template::Template;

/// Which element a step means, by what a user or the accessibility tree can see; never coordinates
/// from an earlier snapshot. All keys must match (`SelectorMatcher`).
#[derive(Debug, Clone, PartialEq)]
pub struct ElementSelector {
    /// `id`: iOS `accessibilityIdentifier`, Android `resource-id` / Compose `testTag`.
    pub identifier: Option<TextMatch>,
    pub role: Option<Role>,
    /// iOS `accessibilityLabel`, Android `content-desc`.
    pub label: Option<TextMatch>,
    pub text: Option<TextMatch>,
    pub value: Option<TextMatch>,
    /// Which match to take, counting from 0 in tree order, when the other keys match several.
    pub index: Option<i64>,
    /// Where the element is relative to others: at most one selector per relation.
    pub relations: BTreeMap<Relation, ElementSelector>,
    /// Normalised screen coordinates (0…1). Grade F, and never combined with other keys.
    pub point: Option<Point>,
}

/// The keys of a selector, one `Option` each: `ElementSelector::new` checks them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelectorKeys {
    pub identifier: Option<TextMatch>,
    pub role: Option<Role>,
    pub label: Option<TextMatch>,
    pub text: Option<TextMatch>,
    pub value: Option<TextMatch>,
    pub index: Option<i64>,
    pub relations: BTreeMap<Relation, ElementSelector>,
    pub point: Option<Point>,
}

impl ElementSelector {
    /// `FLOW_INVALID` for an empty selector, a `point` with other keys or outside 0…1, a negative
    /// `index`, or a secret in any key (selectors are logged and shown in reviews).
    pub fn new(keys: SelectorKeys) -> Result<Self, CrampetError> {
        let selector = Self {
            identifier: keys.identifier,
            role: keys.role,
            label: keys.label,
            text: keys.text,
            value: keys.value,
            index: keys.index,
            relations: keys.relations,
            point: keys.point,
        };
        if let Some(point) = selector.point {
            if selector.has_non_point_keys() {
                return Err(flow_invalid("A `point` selector can't have other keys"));
            }
            if !(0.0..=1.0).contains(&point.x) || !(0.0..=1.0).contains(&point.y) {
                return Err(flow_invalid(format!(
                    "`point` is normalised: x and y go from 0 to 1, not {}, {}",
                    crampet_primitives::text::double(point.x),
                    crampet_primitives::text::double(point.y)
                )));
            }
        }
        if selector.point.is_none() && !selector.has_non_point_keys() {
            return Err(flow_invalid("A selector needs at least one key"));
        }
        if let Some(index) = selector.index.filter(|index| *index < 0) {
            return Err(flow_invalid(format!(
                "`index` counts from 0, so it can't be {index}"
            )));
        }
        if selector.text_matches().any(TextMatch::contains_secret) {
            return Err(flow_invalid("A selector can't use ${secrets.…}")
                .with_hint("Selectors are logged and shown in reviews"));
        }
        Ok(selector)
    }

    pub(crate) fn text_matches(&self) -> impl Iterator<Item = &TextMatch> {
        [&self.identifier, &self.label, &self.text, &self.value]
            .into_iter()
            .flatten()
    }

    fn has_non_point_keys(&self) -> bool {
        self.role.is_some()
            || self.index.is_some()
            || !self.relations.is_empty()
            || self.text_matches().next().is_some()
    }

    /// Relations don't change the grade; an `index` makes it at best D; `contains`/`matches`
    /// lower it by one (D16).
    pub fn grade(&self) -> Grade {
        if self.point.is_some() {
            return Grade::F;
        }
        let mut grade = if self.identifier.is_some() {
            Grade::A
        } else if self.role.is_some() && (self.label.is_some() || self.text.is_some()) {
            Grade::B
        } else if self.label.is_some() || self.text.is_some() || self.value.is_some() {
            Grade::C
        } else {
            Grade::D
        };
        if self.index.is_some() {
            grade = grade.max(Grade::D);
        }
        if self.text_matches().any(TextMatch::is_loose) {
            grade = grade.lowered();
        }
        grade
    }
}

/// Whether `pattern` opens a `(?<=` or `(?<!` group. The same characters escaped, in a character
/// class or in a `(?#…)` comment are only text.
fn has_lookbehind(pattern: &str) -> bool {
    let mut characters = pattern.char_indices();
    let mut classes = 0_usize;
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '[' => classes += 1,
            ']' => classes = classes.saturating_sub(1),
            '(' if classes == 0 => {
                let group = &pattern[at..];
                if group.starts_with("(?<=") || group.starts_with("(?<!") {
                    return true;
                }
                if group.starts_with("(?#") {
                    characters.find(|&(_, character)| character == ')');
                }
            }
            _ => {}
        }
    }
    false
}

/// How a string key compares (D16): exactly by default, after normalising both sides (trimmed,
/// whitespace collapsed, Unicode NFC); `contains` and `matches` are opt-in and lower the
/// selector's grade by one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TextMatch {
    Equals(Template),
    Contains(Template),
    /// A regular expression the whole string must match. No variables: it's checked when the
    /// flow is read.
    Matches(String),
}

impl TextMatch {
    /// `FLOW_INVALID` when `pattern` isn't a valid regular expression.
    pub fn matching(pattern: &str) -> Result<Self, CrampetError> {
        let invalid = |reason: &str| {
            flow_invalid(format!(
                "`{pattern}` isn't a valid regular expression: {reason}"
            ))
        };
        // `fancy-regex` reads lookbehind and Swift's `Regex` doesn't: a flow one build refuses,
        // the other must too (D79). The words are Swift's.
        if has_lookbehind(pattern) {
            return Err(invalid("lookbehind is not currently supported"));
        }
        // `fancy-regex` for the lookahead and backreferences Swift's `Regex` reads (D79).
        match fancy_regex::Regex::new(pattern) {
            Ok(_) => Ok(Self::Matches(pattern.to_owned())),
            Err(error) => Err(invalid(&error.to_string())),
        }
    }

    /// Whether it's `contains` or `matches`.
    pub fn is_loose(&self) -> bool {
        !matches!(self, Self::Equals(_))
    }

    pub(crate) fn contains_secret(&self) -> bool {
        match self {
            Self::Equals(template) | Self::Contains(template) => template.contains_secret(),
            Self::Matches(_) => false,
        }
    }

    /// How a flow file spells it.
    pub(crate) fn key(&self) -> &'static str {
        match self {
            Self::Equals(_) => "equals",
            Self::Contains(_) => "contains",
            Self::Matches(_) => "matches",
        }
    }

    /// The template or pattern, as written in a flow file.
    pub(crate) fn source(&self) -> String {
        match self {
            Self::Equals(template) | Self::Contains(template) => template.to_string(),
            Self::Matches(pattern) => pattern.clone(),
        }
    }

    /// `None` for a pattern, which has no variables.
    pub fn template(&self) -> Option<&Template> {
        match self {
            Self::Equals(template) | Self::Contains(template) => Some(template),
            Self::Matches(_) => None,
        }
    }
}

/// Where an element is relative to another, itself found by a selector (D24). Its keyword is its
/// key in a selector, and the cases are in the order the flow format writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Relation {
    /// Inside an element matching the selector.
    ChildOf,
    /// Has a descendant matching the selector.
    ContainsChild,
    /// Entirely below an element matching the selector.
    Below,
    /// Entirely above an element matching the selector.
    Above,
}

impl Keyword for Relation {
    const ALL: &'static [Self] = &[Self::ChildOf, Self::ContainsChild, Self::Below, Self::Above];

    fn as_str(self) -> &'static str {
        match self {
            Self::ChildOf => "childOf",
            Self::ContainsChild => "containsChild",
            Self::Below => "below",
            Self::Above => "above",
        }
    }
}

/// How robust a selector is, A (best) to F. Computed, never stored: it feeds the UI badge and the
/// phase-2 selector-debt report (docs/04-flow-format.md, Selectors). Ordered best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Grade {
    /// By identifier.
    A,
    /// By role and label (or text): breaks on copy changes and localisation.
    B,
    /// By label, text or value alone.
    C,
    /// By position: an index, or only a role and relations.
    D,
    /// By screen coordinates.
    F,
}

impl Keyword for Grade {
    const ALL: &'static [Self] = &[Self::A, Self::B, Self::C, Self::D, Self::F];

    fn as_str(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::F => "F",
        }
    }
}

impl Grade {
    /// One grade worse: D becomes F, F stays F.
    fn lowered(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::C,
            Self::C => Self::D,
            Self::D | Self::F => Self::F,
        }
    }
}
