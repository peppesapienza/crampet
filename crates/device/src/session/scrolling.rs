use crampet_primitives::{Point, Rect};

use crate::{ScrollDirection, Snapshot, Traits};

impl Snapshot {
    /// Where to scroll when no container is named: the largest scroll view of the app on screen,
    /// preferring one that runs the way of `direction` (taller than wide for up and down), else
    /// the screen.
    pub(crate) fn scroll_area(&self, direction: ScrollDirection) -> Rect {
        let screen = Rect::from(self.screen);
        let visible: Vec<Rect> = self
            .root
            .pre_order()
            .into_iter()
            .filter(|node| node.traits.contains(Traits::SCROLLABLE))
            .filter_map(|node| node.frame.intersection(&screen))
            .collect();
        let vertical = matches!(direction, ScrollDirection::Up | ScrollDirection::Down);
        let along: Vec<Rect> = visible
            .iter()
            .copied()
            .filter(|area| (area.height >= area.width) == vertical)
            .collect();
        let candidates = if along.is_empty() { visible } else { along };
        // Swift's `max(by:)` keeps the first of equal areas; Rust's `max_by` the last.
        candidates
            .into_iter()
            .reduce(|best, area| {
                if best.width * best.height < area.width * area.height {
                    area
                } else {
                    best
                }
            })
            .unwrap_or(screen)
    }
}

/// A drag through the middle of `area`, from 70% to 30% of the way across it, that brings in
/// content `direction` of what's shown: content below comes in on a drag upwards. Keeping clear
/// of the area's edges keeps clear of the screen's, whose swipes are the system's.
pub(crate) fn swipe(area: Rect, direction: ScrollDirection) -> (Point, Point) {
    let (near, far) = (0.3, 0.7);
    let center = area.center();
    match direction {
        ScrollDirection::Down => (
            Point::new(center.x, area.y + area.height * far),
            Point::new(center.x, area.y + area.height * near),
        ),
        ScrollDirection::Up => (
            Point::new(center.x, area.y + area.height * near),
            Point::new(center.x, area.y + area.height * far),
        ),
        ScrollDirection::Right => (
            Point::new(area.x + area.width * far, center.y),
            Point::new(area.x + area.width * near, center.y),
        ),
        ScrollDirection::Left => (
            Point::new(area.x + area.width * near, center.y),
            Point::new(area.x + area.width * far, center.y),
        ),
    }
}
