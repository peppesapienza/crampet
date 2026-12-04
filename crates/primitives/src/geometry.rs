//! Geometry shared by the driver wire format and the domain: plain values in points, encoded as
//! `{"x":…,"y":…,"width":…,"height":…}`. Platform code converts to its own types at its edge.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Screen coordinates in points, origin top-left, in the current orientation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl Size {
    pub fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

impl From<Size> for Rect {
    /// A rectangle at the origin, e.g. the screen.
    fn from(size: Size) -> Self {
        Self::new(0.0, 0.0, size.width, size.height)
    }
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// No area: zero or negative width or height.
    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// Whether the two overlap with a positive area (touching edges don't count).
    pub fn intersects(&self, other: &Rect) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.x < other.max_x()
            && other.x < self.max_x()
            && self.y < other.max_y()
            && other.y < self.max_y()
    }

    /// The area both cover, or `None` when they don't overlap with a positive area.
    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        if !self.intersects(other) {
            return None;
        }
        let (min_x, min_y) = (self.x.max(other.x), self.y.max(other.y));
        Some(Rect::new(
            min_x,
            min_y,
            self.max_x().min(other.max_x()) - min_x,
            self.max_y().min(other.max_y()) - min_y,
        ))
    }
}

/// `(152.7, 498.3, 96.7×20.3)`: origin and size, rounded to 0.1 pt. `{:?}` on `f64` spells a
/// whole number `90.0`, as Swift's `description` does.
impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rounded = |value: f64| (value * 10.0).round() / 10.0;
        write!(
            f,
            "({:?}, {:?}, {:?}×{:?})",
            rounded(self.x),
            rounded(self.y),
            rounded(self.width),
            rounded(self.height)
        )
    }
}
