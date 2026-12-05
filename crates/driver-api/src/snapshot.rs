use crampet_primitives::{Rect, Size};
use serde::{Deserialize, Serialize};

use crate::ElementType;

/// The app's raw tree and the system surfaces (`Snapshot.swift`). Mapping to roles, refs and
/// pruning happen on the host (docs/device-layer/snapshot-normalisation.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawSnapshot {
    pub app: RawNode,
    /// Alerts, permission prompts and the keyboard (`SpringBoard` on iOS).
    pub system: Vec<RawNode>,
    pub screen: Size,
    pub orientation: Orientation,
    pub duration_ms: i64,
}

/// Swift's `RawSnapshot.Node`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawNode {
    /// Platform-native type (`XCUIElement.ElementType` name on iOS, widget class on Android).
    pub element_type: ElementType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    pub frame: Rect,
    pub is_enabled: bool,
    pub is_selected: bool,
    /// Keyboard focus: the field typing goes into (on iOS, not `XCTest`'s tvOS-only `hasFocus`).
    pub has_focus: bool,
    pub children: Vec<RawNode>,
}

impl RawNode {
    /// With Swift's defaults: enabled, not selected, unfocused, no text, no children.
    pub fn new(element_type: ElementType, frame: Rect) -> Self {
        Self {
            element_type,
            identifier: None,
            label: None,
            title: None,
            value: None,
            placeholder: None,
            frame,
            is_enabled: true,
            is_selected: false,
            has_focus: false,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Orientation {
    Portrait,
    PortraitUpsideDown,
    LandscapeLeft,
    LandscapeRight,
}
