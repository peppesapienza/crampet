//! What changed between two versions of a flow, line by line.

use crate::flow::Flow;

/// What changed between two versions of a flow, line by line in their canonical text, for review:
/// a patch shows as this, never as JSON (docs/04-flow-format.md, Versioning & patches). The
/// canonical writer keeps layout fixed, so only changed content shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FlowDiff {
    /// Changed lines with up to `context` unchanged lines around them; empty when nothing
    /// changed.
    pub hunks: Vec<Hunk>,
}

/// A run of changes and the unchanged lines around them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hunk {
    /// Where it starts in the base text, counting lines from 1.
    pub base_start: usize,
    /// Where it starts in the patched text, counting lines from 1.
    pub patched_start: usize,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Line {
    Unchanged(String),
    Removed(String),
    Added(String),
}

impl FlowDiff {
    pub const DEFAULT_CONTEXT: usize = 3;

    pub fn between(base: &Flow, patched: &Flow, context: usize) -> Self {
        Self::of_texts(&base.yaml(), &patched.yaml(), context)
    }

    /// From canonical texts: a heal proposal keeps its base as text (D23).
    pub fn of_texts(base: &str, patched: &str, context: usize) -> Self {
        Self {
            hunks: hunks(&edits(&lines(base), &lines(patched)), context),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.hunks.is_empty()
    }

    /// As a unified diff of the file at `path` (relative to the repository), which `git apply`
    /// takes: how CI writes a proposal's `.patch` file (docs/07-healing.md).
    pub fn unified(&self, path: &str) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = vec![format!("--- a/{path}"), format!("+++ b/{path}")];
        lines.extend(self.hunks.iter().flat_map(Hunk::unified_lines));
        lines.join("\n") + "\n"
    }
}

impl Hunk {
    pub fn base_count(&self) -> usize {
        self.lines.iter().filter(|line| !line.is_added()).count()
    }

    pub fn patched_count(&self) -> usize {
        self.lines.iter().filter(|line| !line.is_removed()).count()
    }

    /// `@@ -l,s +l,s @@`, where an empty side starts at the line before it.
    fn unified_lines(&self) -> Vec<String> {
        let side = |start: usize, count: usize| {
            format!("{},{count}", if count == 0 { start - 1 } else { start })
        };
        let mut lines = vec![format!(
            "@@ -{} +{} @@",
            side(self.base_start, self.base_count()),
            side(self.patched_start, self.patched_count())
        )];
        lines.extend(self.lines.iter().map(Line::unified));
        lines
    }
}

impl Line {
    fn is_added(&self) -> bool {
        matches!(self, Self::Added(_))
    }

    fn is_removed(&self) -> bool {
        matches!(self, Self::Removed(_))
    }

    fn is_change(&self) -> bool {
        self.is_added() || self.is_removed()
    }

    fn unified(&self) -> String {
        match self {
            Self::Unchanged(text) => format!(" {text}"),
            Self::Removed(text) => format!("-{text}"),
            Self::Added(text) => format!("+{text}"),
        }
    }
}

/// Its lines, without the newline that ends the last one.
fn lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// Every line of both texts in order, each with its line number in the base and the patched text
/// (the one after it, for a line the other side doesn't have). A removal comes before the addition
/// that takes its place.
fn edits(base: &[&str], patched: &[&str]) -> Vec<(Line, usize, usize)> {
    let (removed, inserted) = difference(base, patched);
    let mut edits = Vec::new();
    let (mut old, mut new) = (0, 0);
    while old < base.len() || new < patched.len() {
        if old < base.len() && removed.contains(&old) {
            edits.push((Line::Removed(base[old].to_owned()), old + 1, new + 1));
            old += 1;
        } else if new < patched.len() && inserted.contains(&new) {
            edits.push((Line::Added(patched[new].to_owned()), old + 1, new + 1));
            new += 1;
        } else {
            edits.push((Line::Unchanged(base[old].to_owned()), old + 1, new + 1));
            old += 1;
            new += 1;
        }
    }
    edits
}

/// Groups changes closer than twice `context` lines into one hunk, as `diff -u` does.
fn hunks(edits: &[(Line, usize, usize)], context: usize) -> Vec<Hunk> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for change in (0..edits.len()).filter(|&index| edits[index].0.is_change()) {
        let range = (
            change.saturating_sub(context),
            (change + context).min(edits.len() - 1),
        );
        match ranges.last_mut() {
            Some(last) if range.0 <= last.1 + 1 => last.1 = range.1,
            _ => ranges.push(range),
        }
    }
    ranges
        .into_iter()
        .map(|(lower, upper)| {
            let (_, base_start, patched_start) = edits[lower];
            Hunk {
                base_start,
                patched_start,
                lines: edits[lower..=upper]
                    .iter()
                    .map(|(line, _, _)| line.clone())
                    .collect(),
            }
        })
        .collect()
}

/// The offsets `old` loses and `new` gains: Swift's `new.difference(from: old)`, a port of the
/// standard library's linear-space Myers diff (`Diffing.swift`, `_linearSpaceMyers`), so that
/// among equally short edits it picks the same one. Checked against Swift by `tests/golden.rs`.
fn difference(old: &[&str], new: &[&str]) -> (Vec<usize>, Vec<usize>) {
    let mut removed = Vec::new();
    let mut inserted = Vec::new();
    let initial = Rect {
        left: 0,
        top: 0,
        right: signed(old.len()),
        bottom: signed(new.len()),
    }
    .shrunk(old, new);
    let mut myers = LinearMyers::new(initial.size());
    let mut stack: Vec<Rect> = Vec::new();
    let mut current = initial;
    loop {
        let (edit, snake) = myers.middle_snake(current, old, new);
        match edit {
            Some(Edit::Insert(offset)) => inserted.push(unsigned(offset)),
            Some(Edit::Remove(offset)) => removed.push(unsigned(offset)),
            None => {}
        }
        let Some(snake) = snake else {
            // No new middle snake: on to the right side of the last one.
            match stack.pop() {
                Some(next) => {
                    current = next;
                    continue;
                }
                None => return (removed, inserted),
            }
        };
        let head = current.cropped_to_top_left_of(snake).shrunk(old, new);
        let tail = current.cropped_to_bottom_right_of(snake).shrunk(old, new);
        current = head;
        stack.push(tail);
    }
}

#[derive(Debug, Clone, Copy)]
enum Edit {
    Insert(isize),
    Remove(isize),
}

/// A region of the edit graph: `left..right` in the old text, `top..bottom` in the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    left: isize,
    top: isize,
    right: isize,
    bottom: isize,
}

impl Rect {
    fn width(self) -> isize {
        self.right - self.left
    }

    fn height(self) -> isize {
        self.bottom - self.top
    }

    fn size(self) -> isize {
        self.width() + self.height()
    }

    fn delta(self) -> isize {
        self.width() - self.height()
    }

    fn is_odd(self) -> bool {
        self.delta() % 2 != 0
    }

    fn max(self) -> isize {
        (self.size() + 1) / 2
    }

    fn cropped_to_top_left_of(self, limit: Rect) -> Rect {
        Rect {
            right: limit.left,
            bottom: limit.top,
            ..self
        }
    }

    fn cropped_to_bottom_right_of(self, limit: Rect) -> Rect {
        Rect {
            left: limit.right,
            top: limit.bottom,
            ..self
        }
    }

    /// Without the equal lines at its start and its end.
    fn shrunk(self, old: &[&str], new: &[&str]) -> Rect {
        let mut rect = self;
        while rect.left < rect.right
            && rect.top < rect.bottom
            && old[unsigned(rect.left)] == new[unsigned(rect.top)]
        {
            rect.left += 1;
            rect.top += 1;
        }
        while rect.right > rect.left
            && rect.bottom > rect.top
            && old[unsigned(rect.right - 1)] == new[unsigned(rect.bottom - 1)]
        {
            rect.right -= 1;
            rect.bottom -= 1;
        }
        rect
    }
}

/// The forward and backward k-vectors, each indexed from `-size` to `size`.
struct LinearMyers {
    forward: Vec<isize>,
    backward: Vec<isize>,
    offset: isize,
}

impl LinearMyers {
    fn new(size: isize) -> Self {
        let length = unsigned(size * 2 + 1);
        Self {
            forward: vec![0; length],
            backward: vec![0; length],
            offset: size,
        }
    }

    fn forward(&self, k: isize) -> isize {
        self.forward[unsigned(self.offset + k)]
    }

    fn backward(&self, c: isize) -> isize {
        self.backward[unsigned(self.offset + c)]
    }

    fn middle_snake(
        &mut self,
        rect: Rect,
        old: &[&str],
        new: &[&str],
    ) -> (Option<Edit>, Option<Rect>) {
        if rect.size() <= 1 {
            // One rightward or downward move is a removal or an insertion.
            return if rect.size() == 0 {
                (None, None)
            } else if rect.width() == 1 {
                (Some(Edit::Remove(rect.left)), None)
            } else {
                (Some(Edit::Insert(rect.top)), None)
            };
        }
        let offset = unsigned(self.offset);
        self.forward[offset + 1] = rect.left;
        self.backward[offset + 1] = rect.bottom;
        for depth in 0..=rect.max() {
            if rect.is_odd() {
                if let Some(found) = self.forward_search(rect, depth, old, new) {
                    return (Some(found.0), Some(found.1));
                }
                self.backward_search(rect, depth, old, new);
            } else {
                self.forward_search(rect, depth, old, new);
                if let Some(found) = self.backward_search(rect, depth, old, new) {
                    return (Some(found.0), Some(found.1));
                }
            }
        }
        unreachable!("a middle snake is found by depth `max`")
    }

    fn forward_search(
        &mut self,
        rect: Rect,
        depth: isize,
        old: &[&str],
        new: &[&str],
    ) -> Option<(Edit, Rect)> {
        let mut k = depth;
        while k >= -depth {
            let (mut right, left, mut bottom, edit) =
                if k == -depth || (k != depth && self.forward(k - 1) < self.forward(k + 1)) {
                    let right = self.forward(k + 1);
                    let bottom = rect.top + (right - rect.left) - k;
                    (right, right, bottom, Edit::Insert(bottom - 1))
                } else {
                    let left = self.forward(k - 1);
                    let right = left + 1;
                    let bottom = rect.top + (right - rect.left) - k;
                    (right, left, bottom, Edit::Remove(left))
                };
            let top = if depth == 0 || right != left {
                bottom
            } else {
                bottom - 1
            };
            while right < rect.right
                && bottom < rect.bottom
                && old[unsigned(right)] == new[unsigned(bottom)]
            {
                right += 1;
                bottom += 1;
            }
            self.forward[unsigned(self.offset + k)] = right;
            // Only odd-sized boxes check for overlap going forward.
            if rect.is_odd() {
                let c = k - rect.delta();
                if c >= -(depth - 1) && c < depth && bottom >= self.backward(c) {
                    return Some((
                        edit,
                        Rect {
                            left,
                            top,
                            right,
                            bottom,
                        },
                    ));
                }
            }
            k -= 2;
        }
        None
    }

    fn backward_search(
        &mut self,
        rect: Rect,
        depth: isize,
        old: &[&str],
        new: &[&str],
    ) -> Option<(Edit, Rect)> {
        let mut c = depth;
        while c >= -depth {
            let k = c + rect.delta();
            let (mut top, bottom, mut left, edit) =
                if c == -depth || (c != depth && self.backward(c - 1) > self.backward(c + 1)) {
                    let top = self.backward(c + 1);
                    let left = rect.left + (top - rect.top) + k;
                    (top, top, left, Edit::Remove(left))
                } else {
                    let bottom = self.backward(c - 1);
                    let top = bottom - 1;
                    let left = rect.left + (top - rect.top) + k;
                    (top, bottom, left, Edit::Insert(top))
                };
            let right = if depth == 0 || top != bottom {
                left
            } else {
                left + 1
            };
            while left > rect.left
                && top > rect.top
                && old[unsigned(left - 1)] == new[unsigned(top - 1)]
            {
                left -= 1;
                top -= 1;
            }
            self.backward[unsigned(self.offset + c)] = top;
            // Only even-sized boxes check for overlap going backward.
            if !rect.is_odd() && k >= -depth && k <= depth && left <= self.forward(k) {
                return Some((
                    edit,
                    Rect {
                        left,
                        top,
                        right,
                        bottom,
                    },
                ));
            }
            c -= 2;
        }
        None
    }
}

fn signed(value: usize) -> isize {
    isize::try_from(value).expect("a flow has fewer lines than isize::MAX")
}

fn unsigned(value: isize) -> usize {
    usize::try_from(value).expect("a non-negative offset")
}
