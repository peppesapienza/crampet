//! `ProjectSidebar.swift`: the checkout, then the project's places above its sessions, each
//! session a `Route::Session` row. Flat rows on the `sidebar` token rather than the system's glass
//! list, so the sidebar reads as the content does (D56).

use std::path::Path;
use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context, Div, FontWeight, Stateful, div, px};

use crate::presentation::abbreviating_with_tilde;
use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ContextMenu, KeyHint, MenuItem, PlatformText, Radius,
    SectionLabel, Shortcut, Space, StatusDot, StatusTone, Stroke, TextStyle, Theme, Tooltip,
    TypeStyled,
};
use crampet_engine::SessionSummary;
use crampet_engine::sign_in::Credential;
use crampet_workspace::flows::FlowsPhase;
use crampet_workspace::window::{AgentPage, Route};

use super::ProjectWindow;
use crate::presentation::{
    age, agent_page_title, route_icon, route_title, session_status_line, session_title,
    session_tone,
};
use crampet_design_system::dates::date_time;

/// The rest are on the Runs page.
const SESSION_LIMIT: usize = 6;
/// The prototype's row: a touch taller than a regular control (28), as a source list's are.
const ROW_HEIGHT: f32 = 30.;

impl ProjectWindow {
    #[allow(
        clippy::too_many_lines,
        reason = "one screen's layout, as its SwiftUI body"
    )]
    pub(super) fn sidebar(&mut self, now: SystemTime, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let route = self.model.route();
        let mut rows: Vec<AnyElement> = vec![
            checkout_header(self, theme, cx).into_any_element(),
            div()
                .pb(Space::SM)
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
        rows.push(section_label("Settings", None).into_any_element());
        let agents_selected = route == Route::Agents && self.model.agent_page.is_none();
        rows.push(
            sidebar_row("agents", agents_selected, theme)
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
        // Each agent program under Agents, opening its page there.
        let page = AgentPage::ClaudeCode;
        let is_ready = self
            .model
            .agents
            .state()
            .is_some_and(|state| state.credential() != Credential::Missing);
        rows.push(
            sidebar_row(
                "agent-claude-code",
                route == Route::Agents && self.model.agent_page == Some(page),
                theme,
            )
            .text_style(TextStyle::Callout)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .flex_1()
                    .pl(Space::LG)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .w(Space::LG)
                            .child(StatusDot::new(
                                "claude-code-dot",
                                if is_ready {
                                    StatusTone::Pass
                                } else {
                                    StatusTone::Neutral
                                },
                            )),
                    )
                    .child(agent_page_title(page))
                    .child(div().flex_1().min_w(Space::SM))
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .child("default"),
                    ),
            )
            .on_click(cx.listener(move |window, _, _, cx| {
                window.model.agent_page = Some(page);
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
        rows.push(section_label("Sessions", Some(new_flow.into_any_element())).into_any_element());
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
                    .tooltip(Tooltip::text(date_time(session.started_at)))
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
        let footer = self.model.project().map(|project| {
            let device = project.config.device.ios.as_ref();
            sidebar_footer(
                device.map(|d| d.model.clone()),
                device.and_then(|d| d.os.clone()),
                theme,
            )
        });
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
            .children(footer)
    }

    /// A place's count, as the prototype shows it: the flows, the environments; none while unknown
    /// or zero.
    fn count(&self, place: Route) -> Option<usize> {
        let count = match place {
            Route::Flows => self
                .model
                .flows
                .as_ref()
                .filter(|flows| matches!(flows.phase(), FlowsPhase::Loaded))
                .map(|flows| flows.rows().len()),
            Route::Environments => self.model.project().map(|p| p.config.environments.len()),
            _ => None,
        };
        count.filter(|count| *count > 0)
    }
}

fn place_index(place: Route) -> usize {
    Route::PLACES.iter().position(|p| *p == place).unwrap_or(0)
}

/// A place's row: muted until hovered, raised with a hairline when selected.
fn sidebar_row(id: impl Into<gpui::ElementId>, selected: bool, theme: Theme) -> Stateful<Div> {
    let (raised, ink) = (theme.raised(), theme.ink());
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(Space::SM)
        .w_full()
        .min_h(px(ROW_HEIGHT))
        .px(Space::SM)
        // A two-line session row grows past the height; a place's row stays at it.
        .py(Space::SM)
        .rounded(Radius::CONTROL)
        .border(Stroke::HAIRLINE)
        .text_style(TextStyle::Body)
        .cursor_pointer()
        .map(|row| {
            if selected {
                row.bg(raised)
                    .border_color(theme.hairline())
                    .text_color(ink)
            } else {
                row.border_color(gpui::transparent_black())
                    .text_color(theme.ink_muted())
                    .hover(move |row| row.bg(raised).text_color(ink))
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

/// A section's label, inset as the rows' text is, with an optional control on the trailing edge.
fn section_label(title: &'static str, accessory: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .px(Space::SM)
        .pt(Space::LG)
        .pb(Space::XS)
        .child(SectionLabel::new(title))
        .child(div().flex_1().min_w(Space::SM))
        .children(accessory)
}

/// The window's checkout: the project switcher's place once Engine lists checkouts (#132).
fn checkout_header(
    window: &ProjectWindow,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> ContextMenu {
    let checkout = &window.model.checkout;
    let name = checkout.name();
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let folder = checkout.folder.display().to_string();
    let menu = checkout_menu(&checkout.folder);
    let help = format!("Show {folder} in {}", PlatformText::CURRENT.file_manager);
    let shown = abbreviating_with_tilde(&checkout.folder);
    let (subtle, muted) = (theme.ink_subtle(), theme.ink_muted());
    let header = div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .p(Space::SM)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(Space::XL)
                .rounded(Radius::CONTROL)
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline_strong())
                .bg(theme.raised())
                .text_style(TextStyle::Headline)
                .text_color(theme.glacier())
                .child(initial),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Stroke::HAIRLINE)
                .min_w_0()
                .child(
                    div()
                        .text_style(TextStyle::Headline)
                        .text_color(theme.ink())
                        .whitespace_nowrap()
                        .child(name),
                )
                .child(
                    div()
                        .id("checkout-folder")
                        .code_style(TextStyle::Caption)
                        .text_color(subtle)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .cursor_pointer()
                        .hover(move |path| path.text_color(muted).underline())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.open_with_system(Path::new(&folder));
                        }))
                        .tooltip(Tooltip::text(help))
                        .child(shown),
                ),
        );
    ContextMenu::new("checkout-menu", header, menu)
}

/// What a secondary click on the checkout offers.
fn checkout_menu(folder: &Path) -> Vec<MenuItem> {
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

/// The command palette's way in, as a search field. Disabled until the palette exists.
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
        .min_h(px(ROW_HEIGHT))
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
                .child("Search or run a command"),
        )
        .child(KeyHint::shortcut(Shortcut::command('k')))
}

/// A session as the prototype lists it: its status dot, what ran and how long ago, then its kind
/// and where it is or how it ended.
fn session_row(index: usize, session: &SessionSummary, now: SystemTime, theme: Theme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(Space::SM)
        .flex_1()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(Space::LG)
                .child(StatusDot::new(
                    ("session-dot", index),
                    session_tone(session),
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Stroke::HAIRLINE)
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_color(theme.ink())
                                .child(session_title(session)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_style(TextStyle::Caption)
                                .text_color(theme.ink_subtle())
                                .child(age(session.started_at, now)),
                        ),
                )
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(session_status_line(session)),
                ),
        )
}

/// The device runs use, and Settings. The doctor's verdict ("Ready to run") joins it once the
/// window can ask for it.
fn sidebar_footer(model: Option<String>, os: Option<String>, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .border_t(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .px(Space::MD)
                .py(Space::SM)
                .text_style(TextStyle::Callout)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w(Space::LG)
                        .child(
                            Icon::Smartphone
                                .image()
                                .size(px(16.))
                                .color(theme.ink_muted()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(Stroke::HAIRLINE)
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .child(
                            div()
                                .text_color(theme.ink_muted())
                                .child(model.unwrap_or_else(|| "No device".to_owned())),
                        )
                        .child(
                            div()
                                .text_style(TextStyle::Caption)
                                .text_color(theme.ink_subtle())
                                .child(os.map_or_else(
                                    || "Newest iOS".to_owned(),
                                    |os| format!("iOS {os}"),
                                )),
                        ),
                )
                // Settings is the app's window, which crampet-app opens.
                .child(
                    Button::new("settings", "Settings")
                        .kind(ButtonKind::Ghost)
                        .icon(Icon::Settings)
                        .icon_only()
                        .help(format!("Settings ({})", Shortcut::command(',').label()))
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::OpenSettings), cx);
                        }),
                ),
        )
        .font_weight(FontWeight::NORMAL)
}
