//! `CrampetButtonStyle.swift`: Crampet's buttons. Height follows the control size.

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px, transparent_black,
};

use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled, wash};
use crate::{ActiveTheme, Icon, Theme, Tooltip};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonKind {
    /// The one main action of a screen: ink on light, accent-lit dark on dark.
    Primary,
    Secondary,
    /// Toolbar and row actions, and Cancel.
    Ghost,
    Destructive,
    /// Starts or steers an agent (New flow, Author): the accent, as agent activity is.
    Agent,
}

impl ButtonKind {
    pub const ALL: [Self; 5] = [
        Self::Primary,
        Self::Secondary,
        Self::Ghost,
        Self::Destructive,
        Self::Agent,
    ];
}

/// `SwiftUI`'s `ControlSize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ControlSize {
    Mini,
    Small,
    #[default]
    Regular,
    Large,
}

impl ControlSize {
    pub fn button_height(self) -> Pixels {
        px(match self {
            Self::Mini => 20.,
            Self::Small => 24.,
            Self::Regular => 28.,
            Self::Large => 32.,
        })
    }

    pub fn button_padding(self) -> Pixels {
        match self {
            Self::Mini | Self::Small => Space::SM,
            Self::Regular | Self::Large => Space::MD,
        }
    }

    /// The label's style; its weight is medium.
    pub fn button_text(self) -> TextStyle {
        match self {
            Self::Mini | Self::Small => TextStyle::Caption,
            Self::Regular | Self::Large => TextStyle::Callout,
        }
    }
}

/// What the pointer is doing to a button. GPUI tracks hover and press itself; the gallery forces
/// one to show every state side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Interaction {
    #[default]
    Rest,
    Hovered,
    Pressed,
}

/// The colours of a button of `kind` in `interaction`, as Swift's `Styled` picks them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonColors {
    pub foreground: Hsla,
    pub fill: Hsla,
    pub border: Hsla,
}

impl ButtonColors {
    pub fn new(kind: ButtonKind, interaction: Interaction, enabled: bool, theme: &Theme) -> Self {
        let pressed = interaction == Interaction::Pressed;
        // Hover lights a button only while it's enabled.
        let active = pressed || (interaction == Interaction::Hovered && enabled);
        let clear = transparent_black();
        let foreground = match kind {
            ButtonKind::Primary => theme.primary_action_ink(),
            ButtonKind::Agent => theme.canvas(),
            ButtonKind::Secondary => theme.ink(),
            ButtonKind::Ghost if active => theme.ink(),
            ButtonKind::Ghost => theme.ink_muted(),
            ButtonKind::Destructive => theme.fail(),
        };
        let fill = match kind {
            ButtonKind::Primary if pressed => theme.primary_action().opacity(0.85),
            ButtonKind::Primary => theme.primary_action(),
            ButtonKind::Agent if pressed => theme.glacier().opacity(0.85),
            ButtonKind::Agent => theme.glacier(),
            ButtonKind::Secondary | ButtonKind::Ghost if active => theme.raised(),
            ButtonKind::Secondary => theme.surface(),
            ButtonKind::Ghost => clear,
            ButtonKind::Destructive if pressed => theme.fail().opacity(0.2),
            ButtonKind::Destructive => wash(theme.fail()),
        };
        let border = match kind {
            ButtonKind::Primary => theme.primary_action_ink().opacity(0.3),
            ButtonKind::Secondary => theme.hairline_strong(),
            ButtonKind::Destructive => theme.fail().opacity(0.3),
            ButtonKind::Ghost | ButtonKind::Agent => clear,
        };
        Self {
            foreground,
            fill,
            border,
        }
    }
}

/// A disabled control draws at this opacity.
pub const DISABLED_OPACITY: f32 = 0.4;

/// The hover group a button's icon follows.
const GROUP: &str = "crampet-button";

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button: `Button::new("run", "Run").kind(ButtonKind::Primary)`.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    trailing: Option<AnyElement>,
    kind: ButtonKind,
    size: ControlSize,
    icon_only: bool,
    enabled: bool,
    forced: Option<Interaction>,
    help: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl std::fmt::Debug for Button {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Button")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("kind", &self.kind)
            .field("size", &self.size)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            trailing: None,
            kind: ButtonKind::Secondary,
            size: ControlSize::Regular,
            icon_only: false,
            enabled: true,
            forced: None,
            help: None,
            on_click: None,
        }
    }

    #[must_use]
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    /// An icon before the title, as `Button("New flow", systemImage: "sparkles")`.
    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A square button showing only the icon, as the toolbar's inspector toggle. The title stays
    /// its accessible name.
    #[must_use]
    pub fn icon_only(mut self) -> Self {
        self.icon_only = true;
        self
    }

    /// Something after the title, such as a [`KeyHint`](crate::KeyHint).
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    /// A tooltip, as `.help`; a disabled button shows it too.
    #[must_use]
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Draws `interaction` whatever the pointer does: the gallery's hovered and pressed states.
    #[must_use]
    pub fn forced(mut self, interaction: Interaction) -> Self {
        self.forced = Some(interaction);
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let rest = ButtonColors::new(
            self.kind,
            self.forced.unwrap_or_default(),
            self.enabled,
            &theme,
        );
        let hovered = ButtonColors::new(self.kind, Interaction::Hovered, self.enabled, &theme);
        let pressed = ButtonColors::new(self.kind, Interaction::Pressed, self.enabled, &theme);
        let height = self.size.button_height();
        let mut button = div()
            .id(self.id)
            .group(GROUP)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(Space::SM)
            .h(height)
            .min_w(if self.icon_only { height } else { px(0.) })
            .when_padded(!self.icon_only, self.size.button_padding())
            .rounded(Radius::CONTROL)
            .border(Stroke::HAIRLINE)
            .border_color(rest.border)
            .bg(rest.fill)
            .text_color(rest.foreground)
            .text_style(self.size.button_text())
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap();
        if let Some(help) = self.help {
            button = button.tooltip(Tooltip::text(help));
        }
        if !self.enabled {
            button = button.opacity(DISABLED_OPACITY);
        }
        if self.enabled && self.forced.is_none() {
            button = button
                .hover(move |style| style.bg(hovered.fill).text_color(hovered.foreground))
                .active(move |style| style.bg(pressed.fill).text_color(pressed.foreground));
            if let Some(handler) = self.on_click {
                button = button.on_click(handler);
            }
        }
        // An icon-only button without an icon shows its title, so it's never blank.
        let shows_title = !self.icon_only || self.icon.is_none();
        let icon = self.icon.map(|icon| {
            let image = icon
                .image()
                .size(Icon::size_for(self.size.button_text()))
                .color(rest.foreground);
            if self.enabled && self.forced.is_none() {
                // Pressed ink is hovered ink in every kind.
                image.group_hover_color(GROUP, hovered.foreground)
            } else {
                image
            }
        });
        button
            .children(icon)
            .when(shows_title, |button| button.child(self.label))
            .children(self.trailing)
    }
}

trait Padded: Styled + Sized {
    fn when_padded(self, padded: bool, padding: Pixels) -> Self {
        if padded { self.px(padding) } else { self }
    }
}

impl<T: Styled> Padded for T {}
