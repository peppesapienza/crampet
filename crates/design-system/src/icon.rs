//! The app's icons (D80): Lucide's SVGs (ISC, notice in `assets/lucide/LICENSE`, shipped as
//! [`LUCIDE_LICENSE`]), bundled here and the same on every OS, since SF Symbols may only be used
//! on Apple platforms.
//!
//! Lucide has no filled set: a `…-filled` file is derived from the Lucide icon, its outline filled
//! and any mark inside it (a check, a cross) cut out.

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, ElementId, Hsla, Pixels, Radians, SharedString, Transformation,
    Window, ease_out_quint, svg,
};

use crate::{ActiveTheme, TextStyle};

/// Lucide's licence, for the app's About window and the gallery.
pub const LUCIDE_LICENSE: &str = include_str!("../assets/lucide/LICENSE");

/// The version the SVGs in `assets/lucide` come from.
pub const LUCIDE_VERSION: &str = "0.469.0";

macro_rules! icons {
    ($($variant:ident $file:literal;)*) => {
        /// An icon: `Icon::Sparkles.image().size(px(12.)).color(theme.agent())`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon {
            $(
                #[doc = concat!("`", $file, "`")]
                $variant,
            )*
        }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The SVG's file name in `assets/lucide`, without `.svg`.
            pub fn file(self) -> &'static str {
                match self { $(Self::$variant => $file,)* }
            }

            pub fn svg(self) -> &'static [u8] {
                match self {
                    $(Self::$variant => include_bytes!(concat!("../assets/lucide/", $file, ".svg")),)*
                }
            }
        }
    };
}

icons! {
    ArrowUp "arrow-up";
    BadgeCheckFilled "badge-check-filled";
    BadgeXFilled "badge-x-filled";
    Bandage "bandage";
    Camera "camera";
    Check "check";
    ChevronDown "chevron-down";
    ChevronLeft "chevron-left";
    ChevronRight "chevron-right";
    Circle "circle";
    CircleCheck "circle-check";
    CircleCheckFilled "circle-check-filled";
    CircleDotFilled "circle-dot-filled";
    CircleMinus "circle-minus";
    CirclePlay "circle-play";
    CircleX "circle-x";
    Clock "clock";
    Columns2 "columns-2";
    Copy "copy";
    Download "download";
    Ellipsis "ellipsis";
    Eye "eye";
    File "file";
    FileSearch "file-search";
    FileText "file-text";
    Film "film";
    Folder "folder";
    Hand "hand";
    Hourglass "hourglass";
    Image "image";
    Info "info";
    KeyRound "key-round";
    Keyboard "keyboard";
    Layers "layers";
    LayoutGrid "layout-grid";
    List "list";
    // The spinner, which isn't an SF Symbol: [`crate::Spinner`] turns it.
    LoaderCircle "loader-circle";
    ListOrdered "list-ordered";
    ListTree "list-tree";
    LockFilled "lock-filled";
    Maximize2 "maximize-2";
    MessageCircleQuestion "message-circle-question";
    MessageCircleWarning "message-circle-warning";
    Minus "minus";
    OctagonAlert "octagon-alert";
    OctagonX "octagon-x";
    Package "package";
    PanelLeft "panel-left";
    PanelRight "panel-right";
    PauseFilled "pause-filled";
    PlayFilled "play-filled";
    Plus "plus";
    Pointer "pointer";
    RotateCw "rotate-cw";
    Search "search";
    Server "server";
    Settings "settings";
    ShieldCheck "shield-check";
    SlidersHorizontal "sliders-horizontal";
    Smartphone "smartphone";
    Sparkles "sparkles";
    SquareArrowOutUpRight "square-arrow-out-up-right";
    SquareFilled "square-filled";
    SquarePlay "square-play";
    SquarePlus "square-plus";
    Terminal "terminal";
    TextCursorInput "text-cursor-input";
    TriangleAlert "triangle-alert";
    TriangleAlertFilled "triangle-alert-filled";
    Undo2 "undo-2";
    UserFilled "user-filled";
    WandSparkles "wand-sparkles";
    Waypoints "waypoints";
    Wrench "wrench";
    X "x";
}

impl Icon {
    /// The icon as an element, sized for body text in ink until told otherwise.
    pub fn image(self) -> IconImage {
        IconImage {
            icon: self,
            size: Self::size_for(TextStyle::Body),
            color: None,
            rotation: Rotation::None,
            group_hover: None,
        }
    }

    /// An SF Symbol's size beside text in `style`, at the medium image scale. Lucide draws inside
    /// a 2-unit margin of its 24-unit box, so the box is a little larger than the font to match
    /// the symbol's ink.
    pub fn size_for(style: TextStyle) -> Pixels {
        (style.size() * 1.15).round()
    }

    /// As [`Icon::size_for`] at `.imageScale(.small)`.
    pub fn small_size_for(style: TextStyle) -> Pixels {
        (style.size() * 0.95).round()
    }
}

#[derive(Debug, Clone)]
enum Rotation {
    None,
    Fixed(Radians),
    /// Turns from one angle to the other over the duration, once per `id`.
    Animated {
        id: ElementId,
        from: Radians,
        to: Radians,
        duration: Duration,
    },
    /// A full turn every `period`, for as long as it's drawn.
    Spinning {
        id: ElementId,
        period: Duration,
    },
}

/// A drawn icon. Its colour is its own: an SVG doesn't inherit the text colour around it.
#[derive(Debug, IntoElement)]
pub struct IconImage {
    icon: Icon,
    size: Pixels,
    color: Option<Hsla>,
    rotation: Rotation,
    /// The colour while a named ancestor group is hovered, as a ghost button's ink lights.
    group_hover: Option<(SharedString, Hsla)>,
}

impl IconImage {
    /// Takes `color` while the ancestor `group` is hovered: an SVG can't follow the text colour
    /// around it.
    #[must_use]
    pub fn group_hover_color(mut self, group: impl Into<SharedString>, color: Hsla) -> Self {
        self.group_hover = Some((group.into(), color));
        self
    }

    #[must_use]
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    #[must_use]
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Turned clockwise by `angle`.
    #[must_use]
    pub fn rotate(mut self, angle: Radians) -> Self {
        self.rotation = Rotation::Fixed(angle);
        self
    }

    /// Turns clockwise forever, a full turn every `period`, in step with every other spinner.
    #[must_use]
    pub fn spin(mut self, id: impl Into<ElementId>, period: Duration) -> Self {
        self.rotation = Rotation::Spinning {
            id: id.into(),
            period,
        };
        self
    }

    /// Turns from `from` to `to` over `duration`. A new
    /// `id` starts the turn again, so key it by the state it turns to.
    #[must_use]
    pub fn rotate_animated(
        mut self,
        id: impl Into<ElementId>,
        from: Radians,
        to: Radians,
        duration: Duration,
    ) -> Self {
        self.rotation = Rotation::Animated {
            id: id.into(),
            from,
            to,
            duration,
        };
        self
    }
}

/// A quarter turn, as a disclosure chevron's.
pub const QUARTER_TURN: Radians = Radians(FRAC_PI_2);

impl RenderOnce for IconImage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or_else(|| cx.theme().ink());
        let image = svg()
            .data(self.icon.svg())
            .flex_none()
            .size(self.size)
            .text_color(color)
            .when_some(self.group_hover, |image, (group, hovered)| {
                image.group_hover(group, move |style| style.text_color(hovered))
            });
        match self.rotation {
            Rotation::None => image.into_any_element(),
            Rotation::Fixed(angle) => image
                .with_transformation(Transformation::rotate(angle))
                .into_any_element(),
            Rotation::Animated {
                id,
                from,
                to,
                duration,
            } => image
                // Ease out, so the turn settles rather than stops.
                .with_animation(
                    id,
                    Animation::new(duration).with_easing(ease_out_quint()),
                    move |image, delta| {
                        let angle = Radians(from.0 + (to.0 - from.0) * delta);
                        image.with_transformation(Transformation::rotate(angle))
                    },
                )
                .into_any_element(),
            Rotation::Spinning { id, period } => image
                .with_animation(
                    id,
                    Animation::new(period).repeat_synced(),
                    |image, delta| {
                        image.with_transformation(Transformation::rotate(Radians(
                            std::f32::consts::TAU * delta,
                        )))
                    },
                )
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_icon_is_a_lucide_svg_of_its_own_shipped_with_its_licence() {
        // Given the embedded icons
        let mut files = HashSet::new();
        for icon in Icon::ALL {
            // When its file is read
            let svg = std::str::from_utf8(icon.svg()).expect("UTF-8");

            // Then it's a Lucide SVG of the licensed version, listed once
            assert!(svg.contains("<svg"), "{}", icon.file());
            assert!(svg.contains("lucide"), "{} names its source", icon.file());
            assert!(
                svg.contains(LUCIDE_VERSION),
                "{} is from v{LUCIDE_VERSION}",
                icon.file()
            );
            assert!(files.insert(icon.file()), "{} is listed twice", icon.file());
        }
        assert!(LUCIDE_LICENSE.starts_with("ISC License"));
    }
}
