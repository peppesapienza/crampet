//! A driver's raw tree as a `Snapshot` (docs/device-layer/snapshot-normalisation.md). What every
//! platform shares is here: refs, traits, empty attributes as none. A platform's `SnapshotRules`
//! say which role a node has, where its text is and which button goes back (#169).

use std::fmt;
use std::time::SystemTime;

use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_driver_api::{RawNode, RawSnapshot};
use crampet_primitives::{Rect, Role};

/// The nearest ancestor that isn't a plain container: what a node's role can depend on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Enclosing {
    pub role: Role,
    pub frame: Rect,
}

/// What a platform decides when its driver's raw tree becomes a `Snapshot`.
pub trait SnapshotRules: Send + Sync + fmt::Debug {
    /// The node's role, from its element type and what encloses it.
    fn role(&self, node: &RawNode, enclosing: Option<Enclosing>) -> Role;

    /// The text the node shows, if the platform reports it apart from the label.
    fn text(&self, node: &RawNode, role: Role) -> Option<String>;

    /// Whether the node is the way back (a navigation bar's back button).
    fn goes_back(&self, node: &RawNode, role: Role, enclosing: Option<Enclosing>) -> bool;

    /// Normalises the driver's raw tree. Refs are numbered `e1…` in pre-order, the app's tree
    /// first, then the system surfaces. The tree keeps every node; the agent view does the
    /// pruning.
    fn snapshot(
        &self,
        raw: &RawSnapshot,
        generation: u64,
        app_id: &str,
        taken_at: SystemTime,
    ) -> Snapshot {
        let mut numbering = 0;
        let root = node(self, &raw.app, None, &mut numbering);
        let system = raw
            .system
            .iter()
            .map(|surface| node(self, surface, None, &mut numbering))
            .collect();
        Snapshot {
            generation,
            app_id: app_id.to_owned(),
            root,
            system,
            screen: raw.screen,
            taken_at,
        }
    }
}

fn node<R: SnapshotRules + ?Sized>(
    rules: &R,
    raw: &RawNode,
    enclosing: Option<Enclosing>,
    numbering: &mut usize,
) -> ElementNode {
    let role = rules.role(raw, enclosing);
    let mut traits = Traits::NONE;
    for (has, trait_) in [
        (raw.is_enabled, Traits::ENABLED),
        (raw.is_selected, Traits::SELECTED),
        (raw.has_focus, Traits::FOCUSED),
        (
            matches!(role, Role::List | Role::ScrollView | Role::WebView),
            Traits::SCROLLABLE,
        ),
        (rules.goes_back(raw, role, enclosing), Traits::GOES_BACK),
    ] {
        if has {
            traits = traits | trait_;
        }
    }

    *numbering += 1;
    let r#ref = ElementRef::new(*numbering);
    let child_enclosing = if role == Role::Container {
        enclosing
    } else {
        Some(Enclosing {
            role,
            frame: raw.frame,
        })
    };
    let children = raw
        .children
        .iter()
        .map(|child| node(rules, child, child_enclosing, numbering))
        .collect();
    ElementNode {
        r#ref,
        role,
        native_type: raw.element_type.as_str().to_owned(),
        identifier: non_empty(raw.identifier.as_ref()),
        label: non_empty(raw.label.as_ref()),
        text: rules.text(raw, role),
        value: non_empty(raw.value.as_ref()),
        placeholder: non_empty(raw.placeholder.as_ref()),
        frame: raw.frame,
        traits,
        children,
    }
}

/// `None` for an empty string too: drivers report a missing attribute as "".
pub fn non_empty(value: Option<&String>) -> Option<String> {
    value.filter(|value| !value.is_empty()).cloned()
}
