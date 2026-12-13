//! `SelectorMatcher`: which element a selector means (boundary 9).

mod nearest;
mod text;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use crampet_device::{ElementNode, ElementRef, Snapshot};
use crampet_flows::{ElementSelector, Relation, Target, TextMatch, Variable};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use fancy_regex::Regex;

pub use nearest::{Candidate, Likeness, LikenessKey, LikenessKind};
pub(crate) use text::normalised_for_matching;

/// The value of a variable in a selector's strings.
pub type VariableValues = dyn Fn(&Variable) -> Result<String, CrampetError> + Send + Sync;

/// Finds the element a selector means in a snapshot (docs/04-flow-format.md, Selectors); one
/// implementation for the runner, the healer's verification and every platform.
/// - Every key must match; string keys compare after normalising both sides (D16), `role` exactly.
/// - A relation holds against any element its own selector matches (D24).
/// - A node nested in its twin counts once, as the outer one; so does a static text that only
///   repeats its parent's name when the selector matches the parent too (D21).
/// - It searches the app's descendants in tree order, as the driver does: not system surfaces,
///   whose alerts are `handleAlert` steps and runner policy (D15).
/// - Whether the element is on screen is up to the step: the driver scrolls a target into view.
///
/// It reports what it found rather than failing: the runner polls until exactly one element
/// matches (D14), and `assertNotVisible` waits for none.
#[derive(Clone)]
pub struct SelectorMatcher {
    variables: Arc<VariableValues>,
    /// `matches` patterns, compiled once: the runner matches on every poll.
    patterns: Arc<Mutex<HashMap<String, Option<Regex>>>>,
}

impl fmt::Debug for SelectorMatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelectorMatcher").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Match<'a> {
    One(&'a ElementNode),
    None,
    /// Every match, in tree order.
    Ambiguous(Vec<&'a ElementNode>),
}

impl Match<'_> {
    /// How it resolved and how many elements matched, for the debug log.
    pub(crate) fn outcome(&self) -> (&'static str, usize) {
        match self {
            Match::One(_) => ("found", 1),
            Match::None => ("not found", 0),
            Match::Ambiguous(nodes) => ("ambiguous", nodes.len()),
        }
    }
}

/// Which of a target's selectors gave the match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Selector,
    /// The fallback at this index: a pass, reported as selector drift.
    Fallback(usize),
}

impl SelectorMatcher {
    /// `variables` gives the value of a variable in a selector's strings. Selectors never hold
    /// secrets, so it's never asked for one.
    pub fn new(
        variables: impl Fn(&Variable) -> Result<String, CrampetError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            variables: Arc::new(variables),
            patterns: Arc::default(),
        }
    }

    /// `INVALID_ARGS` for a `point` selector, which names a place rather than an element; whatever
    /// `variables` fails with.
    pub fn matching<'a>(
        &self,
        selector: &ElementSelector,
        snapshot: &'a Snapshot,
    ) -> Result<Match<'a>, CrampetError> {
        if selector.point.is_some() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                "A `point` selector names a place, not an element",
            ));
        }
        let mut elements = Vec::new();
        for child in &snapshot.root.children {
            child.locate(&snapshot.root, None, &[], &mut elements);
        }
        let found = self.matches(selector, &elements)?;
        Ok(Match::new(
            without_echoes(&found).into_iter().map(|l| l.node).collect(),
        ))
    }

    /// The target's selector, else its first fallback that matches exactly one element. When none
    /// does, the first ambiguous result, so a timeout says the selector matched too much rather
    /// than nothing; otherwise the selector's `None`.
    pub fn matching_target<'a>(
        &self,
        target: &Target,
        snapshot: &'a Snapshot,
    ) -> Result<(Match<'a>, Source), CrampetError> {
        let primary = self.matching(&target.selector, snapshot)?;
        if matches!(primary, Match::One(_)) {
            return Ok((primary, Source::Selector));
        }
        let mut miss = (primary, Source::Selector);
        for (index, fallback) in target.fallbacks.iter().enumerate() {
            let found = self.matching(fallback, snapshot)?;
            match found {
                Match::One(_) => return Ok((found, Source::Fallback(index))),
                Match::Ambiguous(_) if miss.0 == Match::None => {
                    miss = (found, Source::Fallback(index));
                }
                _ => {}
            }
        }
        Ok(miss)
    }

    /// Whether `string` is what `expected` asks for, compared as a selector key is (D16): for
    /// `assertText`.
    pub(crate) fn accepts(
        &self,
        string: Option<&str>,
        expected: &TextMatch,
    ) -> Result<bool, CrampetError> {
        let Some(string) = string.map(normalised_for_matching) else {
            return Ok(false);
        };
        match expected {
            TextMatch::Equals(template) => {
                Ok(normalised_for_matching(&template.resolved(&*self.variables)?) == string)
            }
            TextMatch::Contains(template) => Ok(text::contains(
                &string,
                &normalised_for_matching(&template.resolved(&*self.variables)?),
            )),
            TextMatch::Matches(pattern) => {
                let mut patterns = self.patterns.lock().unwrap_or_else(PoisonError::into_inner);
                let regex = patterns
                    .entry(pattern.clone())
                    // A whole match, as Swift's `wholeMatch`.
                    .or_insert_with(|| Regex::new(&format!(r"\A(?:{pattern})\z")).ok());
                let Some(regex) = regex else {
                    return Err(CrampetError::new(
                        Code::FlowInvalid,
                        format!("`{pattern}` isn't a valid regular expression"),
                    ));
                };
                // Backtracking has a limit. Giving up isn't "no match", which would pass an
                // `assertNotVisible`.
                regex.is_match(&string).map_err(|error| {
                    CrampetError::new(
                        Code::FlowInvalid,
                        format!("Couldn't match the regular expression `{pattern}`: {error}"),
                    )
                })
            }
        }
    }

    fn matches<'a>(
        &self,
        selector: &ElementSelector,
        elements: &[Located<'a>],
    ) -> Result<Vec<Located<'a>>, CrampetError> {
        let mut found = Vec::new();
        for element in elements {
            if self.accepts_node(selector, element.node)? {
                found.push(element.clone());
            }
        }
        for (relation, anchor) in &selector.relations {
            let anchors = self.matches(anchor, elements)?;
            found.retain(|element| relation.holds(element, &anchors));
        }
        // Relations see every match (an anchor's echo included); an index counts what a user sees.
        let Some(index) = selector.index else {
            return Ok(found);
        };
        let distinct = without_echoes(&found);
        Ok(usize::try_from(index)
            .ok()
            .and_then(|index| distinct.get(index))
            .map_or_else(Vec::new, |element| vec![(*element).clone()]))
    }

    /// Whether `node` has every key of `selector` (relations and `index` aside).
    fn accepts_node(
        &self,
        selector: &ElementSelector,
        node: &ElementNode,
    ) -> Result<bool, CrampetError> {
        if selector.role.is_some_and(|role| node.role != role) {
            return Ok(false);
        }
        let keys = [
            (&selector.identifier, &node.identifier),
            (&selector.label, &node.label),
            (&selector.text, &node.text),
            (&selector.value, &node.value),
        ];
        for (expected, string) in keys {
            if let Some(expected) = expected
                && !self.accepts(string.as_deref(), expected)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl<'a> Match<'a> {
    fn new(nodes: Vec<&'a ElementNode>) -> Self {
        match nodes.len() {
            0 => Match::None,
            1 => Match::One(nodes[0]),
            _ => Match::Ambiguous(nodes),
        }
    }

    pub fn nodes(&self) -> Vec<&'a ElementNode> {
        match self {
            Match::One(node) => vec![node],
            Match::None => Vec::new(),
            Match::Ambiguous(nodes) => nodes.clone(),
        }
    }

    /// The matches a user could see: on screen when `on_screen` (D27), otherwise all of them.
    #[must_use]
    pub fn shown(&self, on_screen: bool, snapshot: &Snapshot) -> Match<'a> {
        if !on_screen {
            return self.clone();
        }
        let screen = crampet_primitives::Rect::from(snapshot.screen);
        Match::new(
            self.nodes()
                .into_iter()
                .filter(|node| node.frame.intersects(&screen))
                .collect(),
        )
    }
}

/// An element, the element its parent counts as, and the refs of its ancestors below the
/// application, for relations.
#[derive(Debug, Clone)]
struct Located<'a> {
    node: &'a ElementNode,
    /// `None` at the top, under the application.
    parent: Option<&'a ElementNode>,
    ancestors: Vec<&'a ElementRef>,
}

trait Locating {
    fn locate<'a>(
        &'a self,
        parent: &'a ElementNode,
        counted: Option<&'a ElementNode>,
        path: &[&'a ElementRef],
        into: &mut Vec<Located<'a>>,
    );
}

impl Locating for ElementNode {
    /// This node and its descendants in tree order, leaving out a node nested in its twin (D21).
    /// The twin's own descendants stay, as the outer one's children. `counted` is the element
    /// `parent` counts as: itself, or the outer one of a twin.
    fn locate<'a>(
        &'a self,
        parent: &'a ElementNode,
        counted: Option<&'a ElementNode>,
        path: &[&'a ElementRef],
        into: &mut Vec<Located<'a>>,
    ) {
        let is_twin = self.is_twin_of(parent);
        if !is_twin {
            into.push(Located {
                node: self,
                parent: counted,
                ancestors: path.to_vec(),
            });
        }
        let mut path = path.to_vec();
        path.push(&self.r#ref);
        let counted = if is_twin { counted } else { Some(self) };
        for child in &self.children {
            child.locate(self, counted, &path, into);
        }
    }
}

/// `elements` without a static text that only repeats the name of a parent that's there too:
/// it's the same element to a user (D21).
fn without_echoes<'e, 'a>(elements: &'e [Located<'a>]) -> Vec<&'e Located<'a>> {
    let refs: HashSet<&ElementRef> = elements.iter().map(|e| &e.node.r#ref).collect();
    elements
        .iter()
        .filter(|element| match element.parent {
            Some(parent) if refs.contains(&parent.r#ref) => !element.node.repeats_name_of(parent),
            _ => true,
        })
        .collect()
}

trait Holding {
    fn holds(&self, element: &Located<'_>, anchors: &[Located<'_>]) -> bool;
}

impl Holding for Relation {
    /// Whether `element` stands in this relation to any of `anchors` (D24). `Below` and `Above`
    /// mean entirely: no vertical overlap.
    fn holds(&self, element: &Located<'_>, anchors: &[Located<'_>]) -> bool {
        anchors.iter().any(|anchor| match self {
            Relation::ChildOf => element.ancestors.contains(&&anchor.node.r#ref),
            Relation::ContainsChild => anchor.ancestors.contains(&&element.node.r#ref),
            Relation::Below => element.node.frame.y >= anchor.node.frame.max_y(),
            Relation::Above => element.node.frame.max_y() <= anchor.node.frame.y,
        })
    }
}
