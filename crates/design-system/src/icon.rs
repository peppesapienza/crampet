//! The app's icons (D80): Lucide's SVGs (ISC, notice in `assets/lucide/LICENSE`, shipped as
//! [`LUCIDE_LICENSE`]), bundled here and the same on every OS, since SF Symbols may only be used
//! on Apple platforms. Each SF Symbol packages/ui uses maps to its closest Lucide icon in
//! [`Icon::from_sf_symbol`]; the table below is that mapping.
//!
//! Lucide has no filled set. An SF Symbol's `.fill` variant maps to a `…-filled` file derived from
//! the Lucide icon: its outline filled, and any mark inside it (a check, a cross) cut out.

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
    ($($variant:ident $file:literal [$($symbol:literal),*];)*) => {
        /// An icon: `Icon::Sparkles.image().size(px(12.)).color(theme.agent())`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon {
            $(
                #[doc = concat!("`", $file, "`, for SF Symbols ", $("`", $symbol, "` ",)*)]
                $variant,
            )*
        }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// The SVG's file name in `assets/lucide`, without `.svg`.
            pub fn file(self) -> &'static str {
                match self { $(Self::$variant => $file,)* }
            }

            /// The SF Symbols this icon stands for in the Swift app.
            pub fn sf_symbols(self) -> &'static [&'static str] {
                match self { $(Self::$variant => &[$($symbol),*],)* }
            }

            /// The icon for an SF Symbol packages/ui uses, as a port reads `systemImage:`.
            pub fn from_sf_symbol(symbol: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|icon| icon.sf_symbols().contains(&symbol))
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
    ArrowUp "arrow-up" ["arrow.up"];
    BadgeCheckFilled "badge-check-filled" ["checkmark.seal.fill"];
    BadgeXFilled "badge-x-filled" ["xmark.seal.fill"];
    Bandage "bandage" ["bandage"];
    Camera "camera" ["camera"];
    Check "check" ["checkmark"];
    ChevronDown "chevron-down" ["chevron.down"];
    ChevronLeft "chevron-left" ["chevron.left", "chevron.backward"];
    ChevronRight "chevron-right" ["chevron.right"];
    Circle "circle" ["circle"];
    CircleCheck "circle-check" ["checkmark.circle"];
    CircleCheckFilled "circle-check-filled" ["checkmark.circle.fill"];
    CircleDotFilled "circle-dot-filled" ["circle.inset.filled", "largecircle.fill.circle", "record.circle"];
    CircleMinus "circle-minus" ["minus.circle"];
    CirclePlay "circle-play" ["play.circle"];
    CircleX "circle-x" ["xmark.circle"];
    Clock "clock" ["clock"];
    Columns2 "columns-2" ["rectangle.split.2x1"];
    Copy "copy" ["doc.on.doc"];
    Download "download" ["tray.and.arrow.down"];
    Ellipsis "ellipsis" ["ellipsis"];
    Eye "eye" ["eye"];
    File "file" ["doc"];
    FileSearch "file-search" ["doc.text.magnifyingglass"];
    FileText "file-text" ["doc.text"];
    Film "film" ["film"];
    Folder "folder" ["folder"];
    Hand "hand" ["hand.draw"];
    Hourglass "hourglass" ["hourglass"];
    Image "image" ["photo"];
    Info "info" ["info.circle"];
    KeyRound "key-round" ["key"];
    Keyboard "keyboard" ["keyboard.chevron.compact.down"];
    Layers "layers" ["sparkles.rectangle.stack"];
    LayoutGrid "layout-grid" ["square.grid.2x2"];
    List "list" ["list.bullet.rectangle"];
    // `ProgressView()`'s spinner, which isn't a symbol: [`crate::Spinner`] turns it.
    LoaderCircle "loader-circle" [];
    ListOrdered "list-ordered" ["list.number"];
    ListTree "list-tree" ["list.bullet.indent"];
    LockFilled "lock-filled" ["lock.fill"];
    Maximize2 "maximize-2" ["arrow.up.left.and.arrow.down.right"];
    MessageCircleQuestion "message-circle-question" ["questionmark.bubble"];
    MessageCircleWarning "message-circle-warning" ["exclamationmark.bubble"];
    Minus "minus" ["minus"];
    OctagonAlert "octagon-alert" ["exclamationmark.octagon"];
    OctagonX "octagon-x" ["xmark.octagon"];
    Package "package" ["shippingbox"];
    PanelLeft "panel-left" ["sidebar.leading"];
    PanelRight "panel-right" ["sidebar.trailing"];
    PlayFilled "play-filled" ["play.fill"];
    Plus "plus" ["plus"];
    Pointer "pointer" ["hand.tap"];
    RotateCw "rotate-cw" ["arrow.clockwise"];
    Search "search" ["magnifyingglass"];
    Server "server" ["server.rack"];
    Settings "settings" ["gearshape"];
    ShieldCheck "shield-check" ["checkmark.shield"];
    SlidersHorizontal "sliders-horizontal" ["slider.horizontal.3"];
    Smartphone "smartphone" ["iphone"];
    Sparkles "sparkles" ["sparkles"];
    SquareArrowOutUpRight "square-arrow-out-up-right" ["arrow.up.forward.app"];
    SquareFilled "square-filled" ["stop.fill"];
    SquarePlay "square-play" ["play.square"];
    SquarePlus "square-plus" ["plus.square.dashed"];
    Terminal "terminal" ["terminal"];
    TextCursorInput "text-cursor-input" ["character.cursor.ibeam"];
    TriangleAlert "triangle-alert" ["exclamationmark.triangle"];
    TriangleAlertFilled "triangle-alert-filled" ["exclamationmark.triangle.fill"];
    Undo2 "undo-2" ["arrow.uturn.backward"];
    UserFilled "user-filled" ["person.fill"];
    WandSparkles "wand-sparkles" ["wand.and.stars"];
    Waypoints "waypoints" ["point.3.connected.trianglepath.dotted"];
    Wrench "wrench" ["wrench.adjustable"];
    X "x" ["xmark"];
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

    /// Turned clockwise by `angle`, as `.rotationEffect` in `SwiftUI`.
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

    /// Turns from `from` to `to` over `duration`, as `.rotationEffect` under `.animation`. A new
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
                // Ease out, as SwiftUI's `.snappy` settles.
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
    fn every_icon_has_its_svg_and_its_own_symbols() {
        let mut symbols = HashSet::new();
        for icon in Icon::ALL {
            let svg = std::str::from_utf8(icon.svg()).expect("UTF-8");
            assert!(svg.contains("<svg"), "{}", icon.file());
            assert!(svg.contains("lucide"), "{} names its source", icon.file());
            for symbol in icon.sf_symbols() {
                assert!(symbols.insert(*symbol), "{symbol} is mapped twice");
                assert_eq!(Icon::from_sf_symbol(symbol), Some(*icon));
            }
        }
        assert_eq!(Icon::from_sf_symbol("not.a.symbol"), None);
    }

    #[test]
    fn the_licence_ships_with_the_icons() {
        assert!(LUCIDE_LICENSE.starts_with("ISC License"));
        for icon in Icon::ALL {
            let svg = std::str::from_utf8(icon.svg()).expect("UTF-8");
            assert!(
                svg.contains(LUCIDE_VERSION),
                "{} is from v{LUCIDE_VERSION}",
                icon.file()
            );
        }
    }
}
