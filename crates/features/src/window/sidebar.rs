//! The project's places above its latest sessions, each a `Route::Session` row: one line each, so
//! a window shows all of them without scrolling (D83).

use std::path::Path;
use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context, Div, Stateful, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, Height, KeyHint, MenuItem, PlatformText, Radius, SectionLabel,
    Shortcut, Space, StatusDot, Stroke, TextStyle, Theme, Tooltip, TypeStyled,
};
use crampet_engine::SessionSummary;
use crampet_workspace::flows::FlowsPhase;
use crampet_workspace::window::Route;

use super::ProjectWindow;
use crate::presentation::{
    age, route_icon, route_title, session_status_line, session_title, session_tone,
};
use crampet_design_system::dates::date_time;

/// The rest are on the Runs page.
const SESSION_LIMIT: usize = 12;

impl ProjectWindow {
    #[expect(clippy::too_many_lines, reason = "one screen's layout")]
    pub(super) fn sidebar(&mut self, now: SystemTime, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let route = self.model.route();
        let mut rows: Vec<AnyElement> = vec![
            div()
                .py(Space::SM)
                .child(command_search(theme))
                .into_any_element(),
        ];
        for place in Route::PLACES {
            let count = self.count(place);
            rows.push(
                sidebar_row(("place", place_index(place)), route == place, theme)
                    .child(row_label(route_icon(place), route_title(place), theme))
                    .child(div().flex_1().min_w(Space::SM))
                    .children(count.map(|count| {
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .child(count.to_string())
                    }))
                    .on_click(cx.listener(move |window, _, _, cx| window.set_route(place, cx)))
                    .into_any_element(),
            );
        }
        rows.push(
            sidebar_row("agents", route == Route::Agents, theme)
                .child(row_label(
                    route_icon(Route::Agents),
                    route_title(Route::Agents),
                    theme,
                ))
                .on_click(cx.listener(|window, _, _, cx| {
                    window.model.agent_page = None;
                    window.set_route(Route::Agents, cx);
                }))
                .into_any_element(),
        );
        // An authoring session; runs start from the toolbar.
        let new_flow = Button::new("sidebar-new-flow", "New Flow")
            .kind(ButtonKind::Ghost)
            .icon(Icon::Plus)
            .icon_only()
            .size(crampet_design_system::ControlSize::Small)
            .help(format!(
                "Author a flow from a journey in words ({})",
                Shortcut::command('n').label()
            ))
            .disabled(self.model.project().is_none())
            .on_click(cx.listener(|window, _, _, cx| window.new_flow(cx)));
        rows.push(section_label("Sessions", new_flow.into_any_element()).into_any_element());
        let sessions = &self.model.sessions;
        let empty = if let Some(failure) = &sessions.failure {
            Some(format!("Can't list sessions: {}", failure.message))
        } else if sessions.sessions.is_empty() {
            Some("No sessions".to_owned())
        } else {
            None
        };
        rows.extend(empty.map(|text| {
            div()
                .px(Space::SM)
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .child(text)
                .into_any_element()
        }));
        for (index, session) in sessions.sessions.iter().take(SESSION_LIMIT).enumerate() {
            let place = Route::Session(session.id);
            rows.push(
                sidebar_row(("session", index), route == place, theme)
                    .child(session_row(index, session, now, theme))
                    .tooltip(Tooltip::text(format!(
                        "{} · {}",
                        session_status_line(session),
                        date_time(session.started_at)
                    )))
                    .on_click(cx.listener(move |window, _, _, cx| window.set_route(place, cx)))
                    .into_any_element(),
            );
        }
        if sessions.sessions.len() > SESSION_LIMIT {
            rows.push(
                sidebar_row("see-more", false, theme)
                    .child(row_label(Icon::Ellipsis, "See more", theme))
                    .on_click(cx.listener(|window, _, _, cx| window.set_route(Route::Runs, cx)))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.sidebar())
            .child(
                div()
                    .id("sidebar-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(Stroke::HAIRLINE)
                            .px(Space::SM)
                            .pb(Space::SM)
                            .children(rows),
                    ),
            )
    }

    /// A place's count: the flows, the proposals to review, the environments; none while unknown
    /// or zero.
    fn count(&self, place: Route) -> Option<usize> {
        let count = match place {
            Route::Flows => self
                .model
                .flows
                .as_ref()
                .filter(|flows| matches!(flows.phase(), FlowsPhase::Loaded))
                .map(|flows| flows.rows().len()),
            Route::HealInbox => Some(self.model.heals.pending_count()),
            Route::Environments => self.model.project().map(|p| p.config.environments.len()),
            _ => None,
        };
        count.filter(|count| *count > 0)
    }
}

fn place_index(place: Route) -> usize {
    Route::PLACES.iter().position(|p| *p == place).unwrap_or(0)
}

/// A place's row: muted until hovered, filled when selected.
fn sidebar_row(id: impl Into<gpui::ElementId>, selected: bool, theme: Theme) -> Stateful<Div> {
    let (raised, ink) = (theme.raised(), theme.ink());
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(Space::SM)
        .w_full()
        .h(Height::ROW)
        .px(Space::SM)
        .rounded(Radius::CONTROL)
        .text_style(TextStyle::Body)
        .cursor_pointer()
        .map(|row| {
            if selected {
                row.bg(raised).text_color(ink)
            } else {
                row.text_color(theme.ink_muted())
                    .hover(move |row| row.bg(raised.opacity(0.5)).text_color(ink))
            }
        })
}

/// A row's icon, in a column as wide as the scale's 16, then its title.
fn row_label(icon: Icon, title: &'static str, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(Space::LG)
                .child(icon.image().size(px(14.)).color(theme.ink_muted())),
        )
        .child(title)
}

/// A section's label, inset as the rows' text is, with a control on the trailing edge.
fn section_label(title: &'static str, accessory: AnyElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .pl(Space::SM)
        .pt(Space::MD)
        .pb(Space::XXS)
        .child(SectionLabel::new(title))
        .child(div().flex_1().min_w(Space::SM))
        .child(accessory)
}

/// What a secondary click on the checkout offers.
pub(super) fn checkout_menu(folder: &Path) -> Vec<MenuItem> {
    let (shown, copied) = (folder.to_path_buf(), folder.display().to_string());
    vec![
        MenuItem::action(
            PlatformText::CURRENT.show_in_file_manager,
            Icon::Folder,
            move |_, _, cx| {
                cx.open_with_system(&shown);
            },
        ),
        MenuItem::action("Copy Path", Icon::Copy, move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }),
    ]
}

/// The command palette's way in, as a search field.
fn command_search(theme: Theme) -> Stateful<Div> {
    let strong = theme.hairline_strong();
    div()
        .id("command-search")
        .cursor_pointer()
        .hover(move |field| field.border_color(strong))
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(crate::OpenCommandPalette), cx);
        })
        .flex()
        .items_center()
        .gap(Space::SM)
        .w_full()
        .h(Height::ROW)
        .px(Space::SM)
        .rounded(Radius::CONTROL)
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .bg(theme.canvas())
        .text_style(TextStyle::Callout)
        .text_color(theme.ink_subtle())
        .child(Icon::Search.image().size(px(12.)).color(theme.ink_subtle()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child("Run a command"),
        )
        .child(KeyHint::shortcut(Shortcut::command('k')))
}

/// A session: how it stands, what ran, and how long ago. Its row's tooltip says the rest.
fn session_row(index: usize, session: &SessionSummary, now: SystemTime, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .flex_1()
        .min_w_0()
        .whitespace_nowrap()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(Space::LG)
                .child(StatusDot::new(
                    ("session-dot", index),
                    session_tone(session),
                )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(session_title(session)),
        )
        .child(
            div()
                .flex_none()
                .text_style(TextStyle::Caption)
                .text_color(theme.ink_subtle())
                .child(age(session.started_at, now)),
        )
}
