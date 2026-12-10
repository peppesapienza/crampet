//! `Space.swift` and `Radius.swift`: spacing, corner radii and line widths, in points (GPUI's
//! logical pixels).

use gpui::{Pixels, px};

/// Spacing on Tailwind's 4 pt scale, which shadcn uses (`0.5`, `1`, `2`, `3`, `4`, `6`, `8`). Use a
/// step as it is: a value between steps rounds to the nearest one rather than adding two.
#[derive(Debug, Clone, Copy)]
pub struct Space;

impl Space {
    pub const XXS: Pixels = px(2.);
    pub const XS: Pixels = px(4.);
    pub const SM: Pixels = px(8.);
    pub const MD: Pixels = px(12.);
    pub const LG: Pixels = px(16.);
    pub const XL: Pixels = px(24.);
    pub const XXL: Pixels = px(32.);

    /// Every step with Swift's name, smallest first.
    pub const ALL: [(&str, Pixels); 7] = [
        ("xxs", Self::XXS),
        ("xs", Self::XS),
        ("sm", Self::SM),
        ("md", Self::MD),
        ("lg", Self::LG),
        ("xl", Self::XL),
        ("xxl", Self::XXL),
    ];
}

/// Corner radii, growing with the element; pills use a full radius rather than a large token.
#[derive(Debug, Clone, Copy)]
pub struct Radius;

impl Radius {
    /// Badges, key caps, tags.
    pub const BADGE: Pixels = px(4.);
    /// Buttons and fields.
    pub const CONTROL: Pixels = px(6.);
    /// Groups of controls: a segmented tab bar, a toolbar cluster.
    pub const GROUP: Pixels = px(8.);
    pub const PANEL: Pixels = px(10.);
    pub const SHEET: Pixels = px(12.);

    pub const ALL: [(&str, Pixels); 5] = [
        ("badge", Self::BADGE),
        ("control", Self::CONTROL),
        ("group", Self::GROUP),
        ("panel", Self::PANEL),
        ("sheet", Self::SHEET),
    ];
}

/// Line widths. Borders are 1 pt hairlines in place of shadows (docs/09-macos-app.md).
#[derive(Debug, Clone, Copy)]
pub struct Stroke;

impl Stroke {
    pub const HAIRLINE: Pixels = px(1.);
    /// A focused field's ring, outside its border.
    pub const FOCUS_RING: Pixels = px(3.);

    pub const ALL: [(&str, Pixels); 2] = [
        ("hairline", Self::HAIRLINE),
        ("focusRing", Self::FOCUS_RING),
    ];
}
