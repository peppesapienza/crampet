//! The window's title bar and resize edges, drawn by us for a compositor that won't (GNOME on
//! Wayland, #321), and on macOS the strip under the traffic lights of a window without a title bar
//! of its own (D83). Everywhere else the OS draws its own (D77): `framed` then adds nothing.

use crampet_design_system::{
    ActiveTheme, Icon, Radius, Space, Stroke, TextStyle, TypeStyled, wash,
};
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, CursorStyle, Decorations, Div, ElementId, MouseButton, Pixels, Point,
    ResizeEdge, SharedString, Stateful, Tiling, Window, div, point, px,
};

/// The title bar's height, which a window of a fixed size grows by.
pub(crate) const BAR_HEIGHT: Pixels = px(38.);
/// Where macOS puts the traffic lights: in the middle of [`BAR_HEIGHT`].
pub(crate) const TRAFFIC_LIGHTS: Point<Pixels> = point(px(12.), px(12.));
/// How far in from the window's edge a drag resizes it.
const EDGE: Pixels = px(5.);
/// Where a corner's reach ends along each of its edges.
const CORNER: Pixels = px(12.);
const BUTTON: Pixels = px(24.);

/// Whether `framed` puts a bar over the window's content; `has_own_bar` when the content draws
/// one for macOS's traffic lights.
pub(crate) fn draws_bar(window: &Window, has_own_bar: bool) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
        || (cfg!(target_os = "macos") && !has_own_bar)
}

/// `content` under the bar [`draws_bar`] says it needs.
pub(crate) fn framed(
    content: AnyView,
    title: SharedString,
    has_own_bar: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    if !draws_bar(window, has_own_bar) {
        return content.into_any_element();
    }
    let Decorations::Client { tiling } = window.window_decorations() else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .child(title_strip(title, cx))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element();
    };
    let resizable = window.is_resizable() && !window.is_maximized();
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(title_bar(title, window, cx))
        .child(div().flex_1().min_h_0().child(content))
        .when(resizable, |frame| {
            frame.children(resize_edges(tiling).into_iter().map(handle))
        })
        .into_any_element()
}

/// macOS's title bar, whose buttons the OS draws over it.
fn title_strip(title: SharedString, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .id("title-strip")
        .h(BAR_HEIGHT)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // Clear of the traffic lights on both sides, so the title stays in the middle.
        .px(px(76.))
        .bg(theme.sidebar())
        .border_b(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .child(
            div()
                .text_style(TextStyle::Headline)
                .text_color(theme.ink_muted())
                .truncate()
                .child(title),
        )
}

fn title_bar(title: SharedString, window: &Window, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let controls = window.window_controls();
    let buttons = div()
        .flex()
        .gap(Space::XS)
        .when(controls.minimize, |row| {
            row.child(button("window-minimize", Icon::Minus, cx, |window| {
                window.minimize_window();
            }))
        })
        .when(controls.maximize && window.is_resizable(), |row| {
            row.child(button("window-maximize", Icon::Maximize2, cx, |window| {
                window.zoom_window();
            }))
        })
        .child(button("window-close", Icon::X, cx, Window::remove_window));
    // As wide as the buttons, so the title sits in the middle of the window.
    let side = || div().w(BUTTON * 3. + Space::XS * 2.).flex().justify_end();
    div()
        .id("title-bar")
        .h(BAR_HEIGHT)
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .px(Space::SM)
        .bg(theme.sidebar())
        .border_b(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position);
        })
        .child(side())
        .child(
            div()
                .text_style(TextStyle::Body)
                .text_color(theme.ink())
                .truncate()
                .child(title),
        )
        .child(side().child(buttons))
}

fn button(
    id: &'static str,
    icon: Icon,
    cx: &App,
    press: impl Fn(&mut Window) + 'static,
) -> Stateful<Div> {
    let theme = cx.theme();
    div()
        .id(id)
        .size(BUTTON)
        .flex()
        .items_center()
        .justify_center()
        .rounded(Radius::CONTROL)
        .hover(move |style| style.bg(wash(theme.glacier())))
        // Not the start of a drag of the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, _| press(window))
        .child(icon.image())
}

/// The edges and corners that resize: those the compositor hasn't tiled against something.
/// Corners come last, as they lie over the edges' ends.
fn resize_edges(tiling: Tiling) -> Vec<ResizeEdge> {
    let (top, bottom) = (!tiling.top, !tiling.bottom);
    let (left, right) = (!tiling.left, !tiling.right);
    [
        (top, ResizeEdge::Top),
        (bottom, ResizeEdge::Bottom),
        (left, ResizeEdge::Left),
        (right, ResizeEdge::Right),
        (top && left, ResizeEdge::TopLeft),
        (top && right, ResizeEdge::TopRight),
        (bottom && left, ResizeEdge::BottomLeft),
        (bottom && right, ResizeEdge::BottomRight),
    ]
    .into_iter()
    .filter_map(|(free, edge)| free.then_some(edge))
    .collect()
}

/// The strip along the window's side that a drag resizes from.
fn handle(edge: ResizeEdge) -> impl IntoElement {
    let strip = div()
        .id(ElementId::Name(format!("resize-{edge:?}").into()))
        .absolute()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        });
    let corner = |strip: Stateful<Div>| strip.size(CORNER);
    match edge {
        ResizeEdge::Top => strip.top_0().left_0().right_0().h(EDGE),
        ResizeEdge::Bottom => strip.bottom_0().left_0().right_0().h(EDGE),
        ResizeEdge::Left => strip.left_0().top_0().bottom_0().w(EDGE),
        ResizeEdge::Right => strip.right_0().top_0().bottom_0().w(EDGE),
        ResizeEdge::TopLeft => corner(strip).top_0().left_0(),
        ResizeEdge::TopRight => corner(strip).top_0().right_0(),
        ResizeEdge::BottomLeft => corner(strip).bottom_0().left_0(),
        ResizeEdge::BottomRight => corner(strip).bottom_0().right_0(),
    }
    .cursor(match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    })
}

#[cfg(test)]
mod tests {
    use gpui::{ResizeEdge, Tiling};

    use super::resize_edges;

    #[test]
    fn a_tiled_side_doesnt_resize_nor_do_its_corners() {
        // Given a floating window, and one tiled on the left
        let left = Tiling {
            left: true,
            ..Tiling::default()
        };
        for (tiling, expected) in [
            (
                Tiling::default(),
                &[
                    ResizeEdge::Top,
                    ResizeEdge::Bottom,
                    ResizeEdge::Left,
                    ResizeEdge::Right,
                    ResizeEdge::TopLeft,
                    ResizeEdge::TopRight,
                    ResizeEdge::BottomLeft,
                    ResizeEdge::BottomRight,
                ][..],
            ),
            (
                left,
                &[
                    ResizeEdge::Top,
                    ResizeEdge::Bottom,
                    ResizeEdge::Right,
                    ResizeEdge::TopRight,
                    ResizeEdge::BottomRight,
                ],
            ),
        ] {
            // When / Then only the free sides and corners resize
            assert_eq!(resize_edges(tiling), expected, "{tiling:?}");
        }
    }
}
