//! iOS's `SnapshotRules`, over `XCUIElement.ElementType`s (docs/device-layer/snapshot-normalisation.md):
//! driver-client normalises any platform's tree, this says what iOS's types mean.

use crampet_driver_api::{ElementType, RawNode};
use crampet_primitives::Role;

use crampet_driver_client::normalization::{Enclosing, SnapshotRules, non_empty};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IosRules;

impl SnapshotRules for IosRules {
    /// The role from the element type, corrected where iOS reports a generic type:
    /// - a button in a tab bar is a `tab`;
    /// - a scroll indicator is an `other` (iOS has no scroll-bar type): labelled, no identifier,
    ///   at most 32 pt thick, along the trailing (or bottom) edge of the list or scroll view it's
    ///   in and at least half its length (the rest is under the bars). Its label is localised
    ///   ("Vertical scroll bar, 3 pages"), so the shape decides, not the text.
    fn role(&self, node: &RawNode, enclosing: Option<Enclosing>) -> Role {
        let role = role_of(&node.element_type);
        let Some(enclosing) = enclosing else {
            return role;
        };
        match (role, enclosing.role) {
            (Role::Button, Role::TabBar) => Role::Tab,
            (Role::Container, Role::List | Role::ScrollView) => {
                let (frame, area) = (node.frame, enclosing.frame);
                let vertical = frame.width <= 32.0
                    && frame.height >= area.height / 2.0
                    && area.max_x() - frame.max_x() <= 8.0;
                let horizontal = frame.height <= 32.0
                    && frame.width >= area.width / 2.0
                    && area.max_y() - frame.max_y() <= 8.0;
                let is_indicator = non_empty(node.label.as_ref()).is_some()
                    && non_empty(node.identifier.as_ref()).is_none()
                    // unlike a section index (A–Z)
                    && !node.children.iter().any(is_named_tree)
                    && (vertical || horizontal);
                if is_indicator {
                    Role::ScrollBar
                } else {
                    Role::Container
                }
            }
            _ => role,
        }
    }

    /// Static text carries its text in the label; other elements in the title, if anywhere.
    fn text(&self, node: &RawNode, role: Role) -> Option<String> {
        non_empty(node.title.as_ref()).or_else(|| {
            if role == Role::StaticText {
                non_empty(node.label.as_ref())
            } else {
                None
            }
        })
    }

    /// `UIKit` and `SwiftUI` name the bar's back button `BackButton`; its Cancel and Done have other
    /// ids. It always has a label (the previous title, or "Back"). After a pop, iOS 27 leaves one
    /// without a label in the root screen's bar for about a second, animations off too (measured
    /// 2026-11-14): not a way back.
    fn goes_back(&self, node: &RawNode, role: Role, enclosing: Option<Enclosing>) -> bool {
        role == Role::Button
            && enclosing.is_some_and(|enclosing| enclosing.role == Role::NavigationBar)
            && node.identifier.as_deref() == Some("BackButton")
            && non_empty(node.label.as_ref()).is_some()
    }
}

/// Whether it or anything inside has an identifier or label.
fn is_named_tree(node: &RawNode) -> bool {
    non_empty(node.identifier.as_ref()).is_some()
        || non_empty(node.label.as_ref()).is_some()
        || node.children.iter().any(is_named_tree)
}

/// The role of an `XCUIElement.ElementType`; context-dependent roles are `IosRules::role`'s.
fn role_of(element_type: &ElementType) -> Role {
    match element_type.as_str() {
        "button" | "toolbarButton" | "menuItem" | "incrementArrow" | "decrementArrow" | "key" => {
            Role::Button
        }
        "menuButton" | "popUpButton" => Role::MenuButton,
        "disclosureTriangle" => Role::Disclosure,
        "radioButton" => Role::Radio,
        "checkBox" => Role::Checkbox,
        "link" => Role::Link,
        "tab" => Role::Tab,
        "switch" | "toggle" => Role::Switch,
        "slider" => Role::Slider,
        "stepper" => Role::Stepper,
        "picker" | "pickerWheel" | "datePicker" | "comboBox" => Role::Picker,
        "segmentedControl" | "radioGroup" => Role::SegmentedControl,
        "textField" => Role::TextField,
        "secureTextField" => Role::SecureTextField,
        "searchField" => Role::SearchField,
        "textView" => Role::TextView,
        "staticText" => Role::StaticText,
        "image" | "icon" => Role::Image,
        "table" | "collectionView" | "outline" | "grid" => Role::List,
        "cell" | "tableRow" | "outlineRow" => Role::Cell,
        "scrollView" => Role::ScrollView,
        "scrollBar" => Role::ScrollBar,
        "webView" | "browser" => Role::WebView,
        "navigationBar" => Role::NavigationBar,
        "tabBar" | "tabGroup" => Role::TabBar,
        "toolbar" => Role::Toolbar,
        "alert" | "dialog" => Role::Alert,
        "sheet" | "popover" | "drawer" => Role::Sheet,
        "keyboard" => Role::Keyboard,
        "progressIndicator" | "activityIndicator" | "pageIndicator" | "levelIndicator"
        | "ratingIndicator" | "valueIndicator" => Role::Indicator,
        "other" | "group" | "layoutArea" | "layoutItem" | "splitGroup" | "statusBar" | "matte"
        | "map" => Role::Container,
        "window" => Role::Window,
        "application" => Role::Application,
        _ => Role::Unknown,
    }
}
