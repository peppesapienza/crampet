use std::collections::{HashMap, HashSet};

use crampet_primitives::Point;

use crate::{ElementNode, ElementQuery, ElementRef, Snapshot};

/// Hands out a session's refs (`e12`). An app element keeps its ref from one screen to the next
/// while it's unmistakably the same element (its identity query is unique without an index and
/// its centre is within `max_drift` points), so an agent can batch actions on elements an earlier
/// action didn't touch. Anything else gets a new number, never reused, so an old ref names the
/// same element or is rejected as stale.
#[derive(Debug, Clone)]
pub(crate) struct SessionRefs {
    /// Matches the driver's default tolerance for `TARGET_MOVED`.
    max_drift: f64,
    committed: Memory,
}

/// Where each kept identity was on the last committed screen.
#[derive(Debug, Clone)]
pub(crate) struct Memory {
    seen: HashMap<ElementQuery, (ElementRef, Point)>,
    /// The first number the next screen may hand out.
    next: usize,
}

impl Default for SessionRefs {
    fn default() -> Self {
        Self {
            max_drift: 24.0,
            committed: Memory {
                seen: HashMap::new(),
                next: 1,
            },
        }
    }
}

impl SessionRefs {
    /// `snapshot` with session refs, compared against the last committed screen, and what to
    /// remember if it becomes the screen refs resolve against. Snapshots that aren't committed
    /// (the polls while a screen settles) use no numbers up.
    pub fn number(&self, snapshot: &Snapshot) -> (Snapshot, Memory) {
        let mut memory = Memory {
            seen: HashMap::new(),
            next: self.committed.next,
        };
        let mut used: HashSet<ElementRef> = HashSet::new();
        let root = snapshot.root.renumbered(&mut |node| {
            let identity = snapshot
                .query(node)
                .filter(|query| query.index_value().is_none());
            let center = node.frame.center();
            if let Some(identity) = &identity
                && let Some((seen_ref, seen_center)) = self.committed.seen.get(identity)
                && !used.contains(seen_ref)
                && distance(*seen_center, center) <= self.max_drift
            {
                memory
                    .seen
                    .insert(identity.clone(), (seen_ref.clone(), center));
                used.insert(seen_ref.clone());
                return seen_ref.clone();
            }
            let fresh = ElementRef::new(memory.next);
            memory.next += 1;
            if let Some(identity) = identity {
                memory.seen.insert(identity, (fresh.clone(), center));
            }
            fresh
        });
        let system = snapshot
            .system
            .iter()
            .map(|surface| {
                surface.renumbered(&mut |_| {
                    let fresh = ElementRef::new(memory.next);
                    memory.next += 1;
                    fresh
                })
            })
            .collect();
        let numbered = Snapshot {
            root,
            system,
            ..snapshot.clone()
        };
        (numbered, memory)
    }

    /// Makes `memory` the screen the next snapshot is compared against.
    pub fn commit(&mut self, mut memory: Memory) {
        // Never move `next` backwards, even if screens were committed out of order.
        memory.next = memory.next.max(self.committed.next);
        self.committed = memory;
    }
}

impl ElementNode {
    /// The same tree with refs from `ref`, called parents first.
    fn renumbered(&self, r#ref: &mut dyn FnMut(&ElementNode) -> ElementRef) -> ElementNode {
        let own = r#ref(self);
        ElementNode {
            r#ref: own,
            children: self
                .children
                .iter()
                .map(|child| child.renumbered(r#ref))
                .collect(),
            ..self.clone()
        }
    }
}

fn distance(a: Point, b: Point) -> f64 {
    ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt()
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use crampet_primitives::{Rect, Role, Size};

    use super::*;

    fn buttons(labels: &[&str]) -> Snapshot {
        let children = labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
                let y = index as f64 * 40.0;
                ElementNode::new(
                    ElementRef::new(index + 2),
                    Role::Button,
                    "Button",
                    Rect::new(0.0, y, 100.0, 40.0),
                )
                .with_label(*label)
            })
            .collect();
        Snapshot {
            generation: 1,
            app_id: "app".to_owned(),
            root: ElementNode::new(
                ElementRef::new(1),
                Role::Application,
                "Application",
                Rect::new(0.0, 0.0, 400.0, 800.0),
            )
            .with_children(children),
            system: Vec::new(),
            screen: Size::new(400.0, 800.0),
            taken_at: SystemTime::now(),
        }
    }

    #[test]
    fn ref_numbers_never_go_backwards() {
        // Given two screens numbered against the same memory
        let mut refs = SessionRefs::default();
        let (_, first) = refs.number(&buttons(&["A"]));
        let (_, second) = refs.number(&buttons(&["B", "C"]));

        // When they're committed out of order
        refs.commit(second);
        refs.commit(first);
        let (next, _) = refs.number(&buttons(&["D"]));

        // Then the next screen starts after both
        assert_eq!(
            next.root.r#ref,
            ElementRef::new(4),
            "e1–e3 were handed out by the second screen"
        );
    }
}
