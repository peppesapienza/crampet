//! `/v1/act` and `/v1/swipe` (`Act.swift`). Swift's synthesised `Codable` for an enum with
//! associated values is `{"case":{…labels…}}`, and `{"case":{}}` without them: struct variants
//! (empty ones included) give serde the same shape.

use crampet_primitives::{Point, Rect};
use serde::{Deserialize, Serialize};

use crate::ElementQuery;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActPayload {
    pub app_id: String,
    pub target: ActTarget,
    pub action: ActAction,
    pub timeout_ms: i64,
    /// Points the resolved centre may drift from `expected_frame` before `TARGET_MOVED`.
    pub max_frame_drift: f64,
    /// Tap the centre of the frame re-resolved in this request when the element API can't act.
    pub allow_coordinate_fallback: bool,
}

impl ActPayload {
    /// With Swift's defaults: 3 s, 24 pt drift, coordinate fallback on.
    pub fn new(app_id: impl Into<String>, target: ActTarget, action: ActAction) -> Self {
        Self {
            app_id: app_id.into(),
            target,
            action,
            timeout_ms: 3000,
            max_frame_drift: 24.0,
            allow_coordinate_fallback: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ActTarget {
    Element {
        query: ElementQuery,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_frame: Option<Rect>,
    },
    Point {
        x: f64,
        y: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ActAction {
    Tap {},
    DoubleTap {},
    LongPress {
        duration_ms: i64,
    },
    /// `replace: true` clears the field first and verifies it is empty before typing.
    TypeText {
        text: String,
        replace: bool,
    },
    Clear {},
    ScrollIntoView {},
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActResult {
    pub method: ActMethod,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_frame: Option<Rect>,
    pub matches: i64,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActMethod {
    Element,
    CoordinateAtResolvedFrame,
    Point,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwipePayload {
    pub from: Point,
    pub to: Point,
    pub duration_ms: i64,
}

impl SwipePayload {
    /// With Swift's default duration, 300 ms.
    pub fn new(from: Point, to: Point) -> Self {
        Self {
            from,
            to,
            duration_ms: 300,
        }
    }
}
