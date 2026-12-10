//! The components (packages/ui's `Components`): plain values in, no domain types (ADR-0014).

pub mod device_frame;
pub mod device_mirror;
pub mod inspector;
pub mod key_hint;
pub mod page;
pub mod panel;
pub mod section_label;
pub mod selector_grade;
pub mod snapshot_wireframe;
pub mod status;
pub mod tab_picker;

pub use device_frame::DeviceFrame;
pub use device_mirror::{DeviceMirror, DeviceMirrorStatus, MirrorFrame};
pub use inspector::{InspectorRow, InspectorSection};
pub use key_hint::{Key, KeyHint, Modifiers, Shortcut};
pub use page::{Page, PageHeader};
pub use panel::{HairlineDivider, Panel, panel_surface};
pub use section_label::SectionLabel;
pub use selector_grade::{SelectorGrade, SelectorGradeBadge};
pub use snapshot_wireframe::{Emphasis, Rect, SnapshotWireframe, WireframeBox};
pub use status::{StatusBadge, StatusDot, StatusTone};
pub use tab_picker::TabPicker;
