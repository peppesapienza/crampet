use serde::{Deserialize, Serialize};

use crate::keyword::keywords;

/// What an element is for, the same on every platform. Adapters map their native types onto it
/// (docs/device-layer/snapshot-normalisation.md); matching and the agent view use it. Several
/// native types share a role, so a role is never sent back to a driver: queries echo
/// `ElementNode.nativeType` (D2). A native type gets its own role only when it *behaves*
/// differently (a menu button opens a menu), not for where it sits (a toolbar button is a `button`
/// in a `toolbar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    // Controls
    Button,
    /// Opens a menu or pop-up list.
    MenuButton,
    /// Expands or collapses what follows it.
    Disclosure,
    Link,
    Tab,
    Switch,
    Checkbox,
    /// One choice in a group.
    Radio,
    Slider,
    Stepper,
    Picker,
    SegmentedControl,
    // Text
    TextField,
    SecureTextField,
    SearchField,
    TextView,
    StaticText,
    Image,
    // Collections and scrolling
    List,
    Cell,
    ScrollView,
    ScrollBar,
    WebView,
    // Bars and surfaces
    NavigationBar,
    TabBar,
    Toolbar,
    Alert,
    Sheet,
    Keyboard,
    // Status
    Indicator,
    // Structure
    Container,
    Window,
    Application,
    Unknown,
}

keywords!(Role {
    Button => "button",
    MenuButton => "menuButton",
    Disclosure => "disclosure",
    Link => "link",
    Tab => "tab",
    Switch => "switch",
    Checkbox => "checkbox",
    Radio => "radio",
    Slider => "slider",
    Stepper => "stepper",
    Picker => "picker",
    SegmentedControl => "segmentedControl",
    TextField => "textField",
    SecureTextField => "secureTextField",
    SearchField => "searchField",
    TextView => "textView",
    StaticText => "staticText",
    Image => "image",
    List => "list",
    Cell => "cell",
    ScrollView => "scrollView",
    ScrollBar => "scrollBar",
    WebView => "webView",
    NavigationBar => "navigationBar",
    TabBar => "tabBar",
    Toolbar => "toolbar",
    Alert => "alert",
    Sheet => "sheet",
    Keyboard => "keyboard",
    Indicator => "indicator",
    Container => "container",
    Window => "window",
    Application => "application",
    Unknown => "unknown",
});
