//! The system controls `SwiftUI` gave the screens for free, drawn with the design system's tokens:
//! `ContentUnavailableView`, `ProgressView`, a sheet, a `Menu` picker, a checkbox, a radio
//! group, `LabeledContent`, and the screens' own small views (`TagChip`, `CodeChip`,
//! `CopyableValue`, the table row). Each is a candidate for crates/design-system (#311's report).

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Window,
    anchored, deferred, div, point, px,
};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, HairlineDivider, Radius, Space, Stroke, TextStyle, Theme, TypeStyled, wash,
};

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// `ContentUnavailableView`: an icon, a title, what's wrong, and what to do, centred.
#[derive(IntoElement)]
pub struct ContentUnavailable {
    icon: Icon,
    title: SharedString,
    description: Option<AnyElement>,
    actions: Vec<AnyElement>,
}

impl std::fmt::Debug for ContentUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentUnavailable")
            .field("icon", &self.icon)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl ContentUnavailable {
    pub fn new(title: impl Into<SharedString>, icon: Icon) -> Self {
        Self {
            icon,
            title: title.into(),
            description: None,
            actions: Vec::new(),
        }
    }

    #[must_use]
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for ContentUnavailable {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(Space::SM)
            .size_full()
            .min_h(px(200.))
            .p(Space::XL)
            .child(self.icon.image().size(px(40.)).color(theme.ink_subtle()))
            .child(
                div()
                    .text_style(TextStyle::Title2)
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.ink())
                    .text_center()
                    .child(self.title),
            )
            .children(self.description.map(|description| {
                div()
                    .max_w(px(420.))
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_muted())
                    .text_center()
                    .child(description)
            }))
            .when(!self.actions.is_empty(), |view| {
                view.child(
                    div()
                        .flex()
                        .gap(Space::SM)
                        .pt(Space::SM)
                        .children(self.actions),
                )
            })
    }
}

/// `ProgressView()`: GPUI has no spinner, so a still ring stands in for it.
pub fn progress(theme: Theme) -> Div {
    div()
        .flex()
        .size_full()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .border_2()
                .border_color(theme.hairline_strong()),
        )
}

/// A sheet over the window: a scrim and the content in a raised panel, centred, drawn after the
/// rest so it's on top and takes the clicks.
pub fn sheet(id: impl Into<ElementId>, content: impl IntoElement, theme: Theme) -> AnyElement {
    deferred(
        div()
            .id(id)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(scrim(theme))
            .occlude()
            .child(
                div()
                    .rounded(Radius::SHEET)
                    .border(Stroke::HAIRLINE)
                    .border_color(theme.hairline_strong())
                    .bg(theme.canvas())
                    .shadow_lg()
                    .overflow_hidden()
                    .child(content),
            ),
    )
    .with_priority(1)
    .into_any_element()
}

fn scrim(theme: Theme) -> Hsla {
    let mut color = theme.canvas();
    color.l *= 0.2;
    color.a = 0.45;
    color
}

/// A choice of a [`MenuPill`] or a [`Menu`].
pub struct MenuItem {
    pub title: SharedString,
    pub checked: bool,
    pub on_click: Handler,
    /// A divider above it.
    pub separated: bool,
}

impl std::fmt::Debug for MenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuItem")
            .field("title", &self.title)
            .field("checked", &self.checked)
            .field("separated", &self.separated)
            .finish_non_exhaustive()
    }
}

impl MenuItem {
    pub fn new(
        title: impl Into<SharedString>,
        checked: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            checked,
            on_click: Box::new(on_click),
            separated: false,
        }
    }

    #[must_use]
    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }
}

/// The choices of a menu once it's open, under what opened it.
pub fn menu_popup(items: Vec<MenuItem>, theme: Theme) -> AnyElement {
    deferred(
        anchored().offset(point(px(0.), px(4.))).child(
            div()
                .id("menu")
                .occlude()
                .min_w(px(180.))
                .py(Space::XS)
                .rounded(Radius::GROUP)
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline_strong())
                .bg(theme.raised())
                .shadow_lg()
                .text_style(TextStyle::Body)
                .children(items.into_iter().enumerate().flat_map(|(index, item)| {
                    let divider = item.separated.then(|| {
                        div()
                            .py(Space::XS)
                            .child(HairlineDivider)
                            .into_any_element()
                    });
                    let handler = item.on_click;
                    let row = div()
                        .id(("menu-item", index))
                        .flex()
                        .items_center()
                        .gap(Space::XS)
                        .mx(Space::XS)
                        .px(Space::SM)
                        .py(Space::XXS)
                        .rounded(Radius::BADGE)
                        .text_color(theme.ink())
                        .hover(|row| {
                            row.bg(theme.primary_action())
                                .text_color(theme.primary_action_ink())
                        })
                        .on_click(move |event, window, cx| handler(event, window, cx))
                        .child(div().w(Space::MD).when(item.checked, |mark| {
                            mark.child(Icon::Check.image().size(px(12.)).color(theme.ink()))
                        }))
                        .child(item.title)
                        .into_any_element();
                    divider.into_iter().chain(Some(row))
                })),
        ),
    )
    .with_priority(2)
    .into_any_element()
}

/// The prototype's picker: its label in subtle type, then the choice and a chevron, in a pill
/// that opens its menu.
#[derive(IntoElement)]
pub struct MenuPill {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    open: bool,
    on_toggle: Option<Handler>,
    items: Vec<MenuItem>,
}

impl std::fmt::Debug for MenuPill {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuPill")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("value", &self.value)
            .finish_non_exhaustive()
    }
}

impl MenuPill {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            open: false,
            on_toggle: None,
            items: Vec::new(),
        }
    }

    /// Open, with `items`.
    #[must_use]
    pub fn open(mut self, open: bool, items: Vec<MenuItem>) -> Self {
        self.open = open;
        self.items = items;
        self
    }

    #[must_use]
    pub fn on_toggle(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MenuPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let on_toggle = self.on_toggle;
        div()
            .flex_none()
            .child(
                div()
                    .id(self.id)
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .h(px(28.))
                    .px(Space::MD)
                    .rounded(Radius::CONTROL)
                    .border(Stroke::HAIRLINE)
                    .border_color(theme.hairline())
                    .bg(theme.surface())
                    .text_style(TextStyle::Callout)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when_some(on_toggle, |pill, handler| {
                        pill.on_click(move |event, window, cx| handler(event, window, cx))
                    })
                    .child(div().text_color(theme.ink_subtle()).child(self.label))
                    .child(div().text_color(theme.ink_muted()).child(self.value))
                    .child(chevron_down(theme)),
            )
            .when(self.open, |pill| pill.child(menu_popup(self.items, theme)))
    }
}

pub fn chevron_down(theme: Theme) -> Div {
    div().child(
        Icon::ChevronDown
            .image()
            .size(px(10.))
            .color(theme.ink_subtle()),
    )
}

pub fn chevron_right(theme: Theme) -> Div {
    div().child(
        Icon::ChevronRight
            .image()
            .size(px(12.))
            .color(theme.ink_subtle()),
    )
}

/// `.toggleStyle(.checkbox)`'s box.
pub fn checkbox(checked: bool, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(Radius::BADGE)
        .border(Stroke::HAIRLINE)
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .map(|check| {
            if checked {
                check
                    .bg(theme.primary_action())
                    .border_color(theme.primary_action())
                    .child(
                        Icon::Check
                            .image()
                            .size(px(10.))
                            .color(theme.primary_action_ink()),
                    )
            } else {
                check
                    .bg(theme.surface())
                    .border_color(theme.hairline_strong())
            }
        })
}

/// A radio group's button.
pub fn radio(selected: bool, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded_full()
        .border(Stroke::HAIRLINE)
        .map(|button| {
            if selected {
                button
                    .bg(theme.primary_action())
                    .border_color(theme.primary_action())
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(theme.primary_action_ink()),
                    )
            } else {
                button
                    .bg(theme.surface())
                    .border_color(theme.hairline_strong())
            }
        })
}

/// A flow's tag, quiet unless it's the table's filter (`TagChip.swift`).
pub fn tag_chip(tag: impl Into<SharedString>, selected: bool, theme: Theme) -> Div {
    div()
        .flex_none()
        .px(Space::SM)
        .py(Space::XXS)
        .rounded(Radius::BADGE)
        .text_style(TextStyle::Caption)
        .whitespace_nowrap()
        .map(|chip| {
            if selected {
                chip.bg(theme.glacier()).text_color(theme.canvas())
            } else {
                chip.bg(theme.raised()).text_color(theme.ink_muted())
            }
        })
        .child(tag.into())
}

/// A selector or a value as a flow file writes it, in a quiet code pill (`CodeChip`).
pub fn code_chip(text: impl Into<SharedString>, is_value: bool, theme: Theme) -> Div {
    div()
        .flex_none()
        .min_w_0()
        .px(Space::SM)
        .rounded(Radius::BADGE)
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .bg(theme.canvas())
        .text_color(if is_value {
            theme.glacier()
        } else {
            theme.ink_muted()
        })
        .code()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(text.into())
}

/// A row of a table panel, raised on hover as the prototype's are (`TableRowButtonStyle`).
pub fn table_row(id: impl Into<ElementId>, theme: Theme) -> Stateful<Div> {
    let raised = theme.raised();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(Space::MD)
        .w_full()
        .px(Space::MD)
        .py(Space::SM)
        .cursor_pointer()
        .hover(move |row| row.bg(raised))
}

/// The header row of a table panel.
pub fn table_header(theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .w_full()
        .px(Space::MD)
        .py(Space::SM)
        .text_style(TextStyle::Caption)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.ink_subtle())
        .whitespace_nowrap()
}

/// A column of a fixed width.
pub fn column(width: f32) -> Div {
    div().flex_none().w(px(width)).overflow_hidden()
}

/// `CopyableValue`: a long value on one line, copied on click, "Copied" for a moment after.
/// The view keeps which value was just copied.
/// The widest a copyable value draws, so it truncates inside the inspector.
const COPYABLE_WIDTH: f32 = 170.;

pub fn copyable_value(
    id: impl Into<ElementId>,
    shown: impl Into<SharedString>,
    copied: bool,
    theme: Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_w_0()
        // `InspectorRow` doesn't let its value shrink: the inspector's width less the label's.
        .max_w(px(COPYABLE_WIDTH))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .cursor_pointer()
        .on_click(on_click)
        .map(|value| {
            if copied {
                value
                    .flex()
                    .items_center()
                    .gap(Space::XS)
                    .text_color(theme.pass())
                    .child(Icon::Check.image().size(px(12.)).color(theme.pass()))
                    .child("Copied")
            } else {
                value.child(shown.into())
            }
        })
}

/// A wash of `color` behind a row, as a mark's background.
pub fn washed(color: Hsla) -> Hsla {
    wash(color)
}

/// A footnote under a group: caption type, subtle.
pub fn footnote(text: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .text_style(TextStyle::Caption)
        .text_color(theme.ink_subtle())
        .child(text.into())
}
