//! Menus: a pop-up `Picker`'s pill ([`MenuPill`]), `.contextMenu` ([`ContextMenu`]), and the list
//! of choices both open ([`menu_popup`]).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, MouseButton, Pixels, Point, SharedString, Window,
    anchored, deferred, div, point, px,
};

use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};
use crate::{ActiveTheme, HairlineDivider, Icon, Theme, Tooltip};

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A choice in a menu.
pub struct MenuItem {
    pub title: SharedString,
    /// A check mark before it, as a picker marks its value.
    pub checked: bool,
    /// Before the title, as a `Button(_, systemImage:)` in a menu.
    pub icon: Option<Icon>,
    pub on_click: Handler,
    /// A divider above it.
    pub separated: bool,
}

impl std::fmt::Debug for MenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuItem")
            .field("title", &self.title)
            .field("checked", &self.checked)
            .field("icon", &self.icon)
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
            icon: None,
            on_click: Rc::new(on_click),
            separated: false,
        }
    }

    /// An action, as a context menu's: no check mark, an icon before the title.
    pub fn action(
        title: impl Into<SharedString>,
        icon: Icon,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: Some(icon),
            ..Self::new(title, false, on_click)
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
        anchored()
            .offset(point(px(0.), px(4.)))
            .snap_to_window()
            .child(menu_list(items, theme, None)),
    )
    .with_priority(2)
    .into_any_element()
}

/// The list itself; `close` runs after any choice, as a context menu closes.
fn menu_list(items: Vec<MenuItem>, theme: Theme, close: Option<Handler>) -> impl IntoElement {
    let marks = items.iter().any(|item| item.checked || item.icon.is_some());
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
        .children(
            items
                .into_iter()
                .enumerate()
                .flat_map(move |(index, item)| {
                    let divider = item.separated.then(|| {
                        div()
                            .py(Space::XS)
                            .child(HairlineDivider)
                            .into_any_element()
                    });
                    let handler = item.on_click;
                    let close = close.clone();
                    let mark = item.icon.or(item.checked.then_some(Icon::Check));
                    let row = div()
                        .id(("menu-item", index))
                        .group("crampet-menu-item")
                        .flex()
                        .items_center()
                        .gap(Space::XS)
                        .mx(Space::XS)
                        .px(Space::SM)
                        .py(Space::XXS)
                        .rounded(Radius::BADGE)
                        .whitespace_nowrap()
                        .text_color(theme.ink())
                        .hover(|row| {
                            row.bg(theme.primary_action())
                                .text_color(theme.primary_action_ink())
                        })
                        .on_click(move |event, window, cx| {
                            handler(event, window, cx);
                            if let Some(close) = &close {
                                close(event, window, cx);
                            }
                        })
                        .when(marks, |row| {
                            row.child(div().flex().w(Space::LG).when_some(mark, |slot, mark| {
                                slot.child(
                                    mark.image()
                                        .size(px(12.))
                                        .color(theme.ink())
                                        .group_hover_color(
                                            "crampet-menu-item",
                                            theme.primary_action_ink(),
                                        ),
                                )
                            }))
                        })
                        .child(item.title)
                        .into_any_element();
                    divider.into_iter().chain(Some(row))
                }),
        )
}

/// The prototype's picker: its label in subtle type, then the choice and a chevron, in a pill
/// that opens its menu. The caller keeps whether it's open.
#[derive(IntoElement)]
pub struct MenuPill {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    open: bool,
    help: Option<SharedString>,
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
            help: None,
            on_toggle: None,
            items: Vec::new(),
        }
    }

    /// A tooltip, as `.help`; none while the menu is open, which it would cover.
    #[must_use]
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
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
        self.on_toggle = Some(Rc::new(handler));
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
                    .when_some(self.help.filter(|_| !self.open), |pill, help| {
                        pill.tooltip(Tooltip::text(help))
                    })
                    .when_some(on_toggle, |pill, handler| {
                        pill.on_click(move |event, window, cx| handler(event, window, cx))
                    })
                    .child(div().text_color(theme.ink_subtle()).child(self.label))
                    .child(div().text_color(theme.ink_muted()).child(self.value))
                    .child(
                        Icon::ChevronDown
                            .image()
                            .size(px(10.))
                            .color(theme.ink_subtle()),
                    ),
            )
            .when(self.open, |pill| pill.child(menu_popup(self.items, theme)))
    }
}

/// `.contextMenu`: a secondary click on the content opens `items` where it was clicked; a choice
/// or a click elsewhere closes them. The open menu is element state, so the caller keeps nothing.
#[derive(IntoElement)]
pub struct ContextMenu {
    id: ElementId,
    content: AnyElement,
    items: Vec<MenuItem>,
}

impl std::fmt::Debug for ContextMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextMenu")
            .field("id", &self.id)
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

impl ContextMenu {
    pub fn new(id: impl Into<ElementId>, content: impl IntoElement, items: Vec<MenuItem>) -> Self {
        Self {
            id: id.into(),
            content: content.into_any_element(),
            items,
        }
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let key = ElementId::NamedChild(self.id.clone().into(), "context-menu".into());
        let opened = window.use_keyed_state(key, cx, |_, _| None::<Point<Pixels>>);
        let at = *opened.read(cx);
        let open = opened.clone();
        let close: Handler = {
            let opened = opened.clone();
            Rc::new(move |_, _, cx| opened.update(cx, close_menu))
        };
        div()
            .id(self.id)
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                open.update(cx, |at, cx| {
                    *at = Some(event.position);
                    cx.notify();
                });
            })
            .child(self.content)
            .when_some(at, |content, at| {
                let dismiss = opened.clone();
                content.child(
                    deferred(
                        anchored().position(at).snap_to_window().child(
                            div()
                                .on_mouse_down_out(move |_, _, cx| {
                                    dismiss.update(cx, close_menu);
                                })
                                .child(menu_list(self.items, theme, Some(close))),
                        ),
                    )
                    .with_priority(2),
                )
            })
    }
}

fn close_menu(at: &mut Option<Point<Pixels>>, cx: &mut gpui::Context<Option<Point<Pixels>>>) {
    *at = None;
    cx.notify();
}
