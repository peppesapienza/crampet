//! `SnapshotPreview.swift`.

use std::collections::HashMap;
use std::sync::LazyLock;

use crampet_device::{ElementNode, ElementRef, Snapshot};
use crampet_execution::{Candidate as Near, Match, SelectorMatcher};
use crampet_flows::{
    Action, AlertResponse, ElementSelector, SelectorKeys, Step, Template, TextMatch,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Rect, Role, Size};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    /// What the step's selector found.
    Matched,
    /// Close to what a failed step's selector looked for (`SelectorMatcher::nearest`).
    Nearest,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreviewElement {
    pub id: String,
    pub role: Role,
    /// `button "Delete card"`, as the tree lists it.
    pub title: String,
    /// Its label, else its text, else its identifier.
    pub name: Option<String>,
    pub identifier: Option<String>,
    /// Points, as the snapshot's `screen`.
    pub frame: Rect,
    /// From 0 under the application, or under the system surface it's in.
    pub depth: usize,
    /// On a system surface (an alert, the keyboard), drawn over the app.
    pub is_system: bool,
    /// A key of the keyboard, which its name alone says (`"7"`, `"Delete"`).
    pub is_key: bool,
    pub mark: Option<Mark>,
}

/// A snapshot as the Evidence tab draws it: every element at its frame, in tree order, with the
/// one a step matched, or those nearest to what it missed, marked.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotPreview {
    pub screen: Size,
    pub elements: Vec<PreviewElement>,
}

/// For a reader without the run's values: a selector with a variable matches nothing.
pub(crate) static WITHOUT_VARIABLES: LazyLock<SelectorMatcher> = LazyLock::new(|| {
    SelectorMatcher::new(|variable| {
        Err(CrampetError::new(
            Code::InvalidArguments,
            format!("No value for {variable}"),
        ))
    })
});

/// How many elements `nearest` gives, as Swift's default.
const NEAREST_LIMIT: usize = 3;

impl SnapshotPreview {
    /// `step` is the step the snapshot is of; its element is marked when it's found.
    pub fn new(snapshot: &Snapshot, step: Option<&Step>) -> Self {
        let mut marks = HashMap::new();
        if let Some(step) = step {
            let matcher = &*WITHOUT_VARIABLES;
            let found = match step.action.target() {
                Some(target) => matcher
                    .matching_target(target, snapshot)
                    .ok()
                    .map(|(found, _)| found),
                None => looked_for(step).and_then(|s| matcher.matching(&s, snapshot).ok()),
            };
            if let Some(Match::One(node)) = found {
                marks.insert(node.r#ref.clone(), Mark::Matched);
            }
        }
        Self::marked(snapshot, &marks)
    }

    /// Where a step stopped: the elements nearest to what it looked for marked.
    pub(crate) fn with_nearest(snapshot: &Snapshot, nearest: &[Near<'_>]) -> Self {
        let mut marks = HashMap::new();
        for candidate in nearest {
            marks
                .entry(candidate.node.r#ref.clone())
                .or_insert(Mark::Nearest);
        }
        Self::marked(snapshot, &marks)
    }

    fn marked(snapshot: &Snapshot, marks: &HashMap<ElementRef, Mark>) -> Self {
        let mut elements = Vec::new();
        for child in &snapshot.root.children {
            child.collect(0, false, false, marks, &mut elements);
        }
        for surface in &snapshot.system {
            surface.collect(0, true, false, marks, &mut elements);
        }
        Self {
            screen: snapshot.screen,
            elements,
        }
    }

    /// The elements one has that the other doesn't, by role and name, in tree order: what
    /// changed between a green run's screen and a failing one's. Gives `(removed, added)`.
    pub fn changes(&self, green: &SnapshotPreview) -> (Vec<PreviewElement>, Vec<PreviewElement>) {
        let before: Vec<&str> = green.elements.iter().map(|e| e.title.as_str()).collect();
        let after: Vec<&str> = self.elements.iter().map(|e| e.title.as_str()).collect();
        (
            green
                .elements
                .iter()
                .filter(|e| !after.contains(&e.title.as_str()))
                .cloned()
                .collect(),
            self.elements
                .iter()
                .filter(|e| !before.contains(&e.title.as_str()))
                .cloned()
                .collect(),
        )
    }
}

/// What the step looks for, for one that finds an element; an alert's button by its label.
pub(crate) fn looked_for(step: &Step) -> Option<ElementSelector> {
    if let Some(selector) = step.action.selector() {
        return Some(selector.clone());
    }
    let Action::HandleAlert(AlertResponse::Tap(button)) = &step.action else {
        return None;
    };
    ElementSelector::new(SelectorKeys {
        role: Some(Role::Button),
        label: Some(TextMatch::Equals(Template::literal(button))),
        ..SelectorKeys::default()
    })
    .ok()
}

/// What the screen held nearest to what the step looked for.
pub(crate) fn nearest<'a>(step: Option<&Step>, snapshot: &'a Snapshot) -> Vec<Near<'a>> {
    step.and_then(looked_for)
        .map_or_default(|selector| WITHOUT_VARIABLES.nearest(&selector, snapshot, NEAREST_LIMIT))
}

pub(crate) trait Titled {
    /// Its label, else its text, else its identifier.
    fn name(&self) -> Option<&str>;
    /// `button "Delete card"`: how the Evidence tab names an element.
    fn title(&self) -> String;
}

impl Titled for ElementNode {
    fn name(&self) -> Option<&str> {
        self.label
            .as_deref()
            .or(self.text.as_deref())
            .or(self.identifier.as_deref())
    }

    fn title(&self) -> String {
        match self.name() {
            Some(name) => format!("{} \"{name}\"", self.role.as_str()),
            None => self.role.as_str().to_owned(),
        }
    }
}

trait Collect {
    fn collect(
        &self,
        depth: usize,
        is_system: bool,
        is_key: bool,
        marks: &HashMap<ElementRef, Mark>,
        into: &mut Vec<PreviewElement>,
    );
}

impl Collect for ElementNode {
    fn collect(
        &self,
        depth: usize,
        is_system: bool,
        is_key: bool,
        marks: &HashMap<ElementRef, Mark>,
        into: &mut Vec<PreviewElement>,
    ) {
        into.push(PreviewElement {
            id: self.r#ref.as_str().to_owned(),
            role: self.role,
            title: self.title(),
            name: self.name().map(str::to_owned),
            identifier: self.identifier.clone(),
            frame: self.frame,
            depth,
            is_system,
            is_key,
            mark: marks.get(&self.r#ref).copied(),
        });
        let is_key = is_key || self.role == Role::Keyboard;
        for child in &self.children {
            child.collect(depth + 1, is_system, is_key, marks, into);
        }
    }
}
