//! The project's runs, newest first. A row per session, a click follows it. Every session the
//! index lists is here, from the app, the CLI or CI.

use std::collections::HashSet;
use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, HairlineDivider, InspectorRow, InspectorSection, Page,
    PageHeader, Space, StatusBadge, StatusTone, TextStyle, Theme, TypeStyled, panel_surface,
};
use crampet_engine::SessionSummary;
use crampet_primitives::FlowId;
use crampet_workspace::flows::FlowRow;
use crampet_workspace::window::{Route, SessionTab};

use crate::presentation::{
    age, brief, elapsed, session_duration, session_flows_text, session_result_title, session_title,
    session_tone,
};
use crate::window::ProjectWindow;
use crampet_design_system::{
    ContentUnavailable, checkbox, column, sheet, table_header, table_row, tag_chip,
};

pub const PAGE_SIZE: usize = 25;
const STARTED: f32 = 72.;
const RESULT: f32 = 120.;
const FLOWS: f32 = 56.;
const DURATION: f32 = 72.;
/// The replay button's.
const REPLAY: f32 = 28.;

/// The page shown of `count` sessions: its number, clamped, and the range of the sessions on it.
pub fn page_range(page: usize, count: usize) -> (usize, std::ops::Range<usize>) {
    let pages = count.div_ceil(PAGE_SIZE).max(1);
    let current = page.min(pages - 1);
    let start = current * PAGE_SIZE;
    (current, start..(start + PAGE_SIZE).min(count))
}

impl ProjectWindow {
    pub(crate) fn runs_screen(&mut self, now: SystemTime, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let header = PageHeader::new("Runs", "Every run of this project, newest first").action(
            Button::new("new-run", "New Run")
                .kind(ButtonKind::Ghost)
                .icon(Icon::PlayFilled)
                .disabled(self.model.flows.is_none() || self.model.run_setup.is_starting)
                .on_click(cx.listener(|window, _, _, cx| {
                    window.present_new_run();
                    cx.notify();
                })),
        );
        let page = Page::new("runs").flush().header(header);
        let sessions = &self.model.sessions.sessions;
        if sessions.is_empty() {
            return page
                .child(
                    ContentUnavailable::new("No Runs Yet", Icon::SquarePlay)
                        .description("Run the project's flows, here or with `crampet run`."),
                )
                .into_any_element();
        }
        let (current, range) = page_range(self.runs_page, sessions.len());
        let pages = sessions.len().div_ceil(PAGE_SIZE);
        let mut table = div().flex().flex_col().w_full().child(
            table_header(theme)
                .child(column(STARTED).child("Started"))
                .child(div().flex_1().child("Selection"))
                .child(column(RESULT).child("Result"))
                .child(column(FLOWS).text_right().child("Flows"))
                .child(column(DURATION).text_right().child("Duration"))
                .child(column(REPLAY)),
        );
        for (index, session) in sessions[range.clone()].iter().enumerate() {
            let (id, route) = (session.id, Route::Session(session.id));
            // A finished run can be replayed (#136); a live one, or one that ended before its run
            // started, has nothing to play.
            let replay = (session.state.is_terminal() && session.run.is_some()).then(|| {
                Button::new(("replay-run", index), "Replay")
                    .kind(ButtonKind::Ghost)
                    .icon(Icon::SquarePlay)
                    .icon_only()
                    .help("Replay the run's screen beside its events")
                    .on_click(cx.listener(move |window, _, _, cx| {
                        cx.stop_propagation();
                        window.set_route(Route::Session(id), cx);
                        window.model.session_tab = SessionTab::Replay;
                        window.replay_focus_pending = true;
                    }))
            });
            table = table.child(HairlineDivider).child(
                runs_row(index, session, now, theme)
                    .child(column(REPLAY).children(replay))
                    .on_click(cx.listener(move |window, _, _, cx| window.set_route(route, cx))),
            );
        }
        if pages > 1 {
            table = table.child(HairlineDivider).child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::MD)
                    .px(Space::LG)
                    .py(Space::XS)
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .child(format!(
                                "{}–{} of {}",
                                range.start + 1,
                                range.end,
                                sessions.len()
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("runs-previous", "Previous")
                            .kind(ButtonKind::Ghost)
                            .icon(Icon::ChevronLeft)
                            .icon_only()
                            .disabled(current == 0)
                            .on_click(cx.listener(move |window, _, _, cx| {
                                window.runs_page = current.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("runs-next", "Next")
                            .kind(ButtonKind::Ghost)
                            .icon(Icon::ChevronRight)
                            .icon_only()
                            .disabled(current + 1 >= pages)
                            .on_click(cx.listener(move |window, _, _, cx| {
                                window.runs_page = current + 1;
                                cx.notify();
                            })),
                    ),
            );
        }
        page.child(table.child(HairlineDivider)).into_any_element()
    }

    /// Picks the flows of a run: every one to begin with, narrowed by hand or by a tag. The
    /// environment and the device are the toolbar's, shown here as the line they make.
    #[expect(clippy::too_many_lines, reason = "one screen's layout")]
    pub(crate) fn new_run_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dropped = &self.new_run.as_ref()?.dropped;
        let flows = self.model.flows.as_ref()?;
        let theme = cx.theme();
        let rows = flows.rows();
        let chosen: Vec<&FlowRow> = rows.iter().filter(|r| !dropped.contains(r.id())).collect();
        let setup = &self.model.run_setup;
        let setup_line = [
            setup.environment.as_ref().map(|env| format!("env {env}")),
            Some(setup.device_title().to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let tags = flows.tags();
        let tag_chips = tags.iter().enumerate().map(|(index, tag)| {
            let tagged = tagged(rows, tag);
            let is_chosen = tagged.is_disjoint(dropped);
            div()
                .id(("run-tag", index))
                .cursor_pointer()
                .on_click(cx.listener(move |window, _, _, cx| {
                    if let Some(new_run) = &mut window.new_run {
                        // Chooses the tag's flows, or drops them when every one is chosen.
                        if tagged.is_disjoint(&new_run.dropped) {
                            new_run.dropped.extend(tagged.iter().cloned());
                        } else {
                            new_run.dropped.retain(|id| !tagged.contains(id));
                        }
                    }
                    cx.notify();
                }))
                .child(tag_chip(tag.clone(), is_chosen, theme))
        });
        let list = panel_surface(div(), &theme)
            .id("new-run-flows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows.iter().enumerate().flat_map(|(index, row)| {
                let divider = (index > 0).then(|| HairlineDivider.into_any_element());
                let id = row.id().clone();
                let line = div()
                    .id(("run-flow", index))
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .px(Space::MD)
                    .py(Space::SM)
                    .cursor_pointer()
                    .on_click(cx.listener(move |window, _, _, cx| {
                        if let Some(new_run) = &mut window.new_run
                            && !new_run.dropped.remove(&id)
                        {
                            new_run.dropped.insert(id.clone());
                        }
                        cx.notify();
                    }))
                    .child(checkbox(!dropped.contains(row.id()), theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(Space::XXS)
                            .child(div().text_color(theme.ink()).child(row.flow.name.clone()))
                            .child(
                                div()
                                    .code()
                                    .text_color(theme.ink_subtle())
                                    .child(row.id().to_string()),
                            ),
                    )
                    .into_any_element();
                divider.into_iter().chain(Some(line))
            }));
        let nothing_chosen = chosen.is_empty();
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::LG)
            .w(px(480.))
            .h(px(520.))
            .p(Space::XL)
            .bg(theme.canvas())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .child(
                        div()
                            .text_style(TextStyle::Title2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("New Run"),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_subtle())
                            .child(setup_line),
                    ),
            )
            .when(!tags.is_empty(), |sheet| {
                sheet.child(div().flex().gap(Space::SM).children(tag_chips))
            })
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .child(format!("{} of {} flows", chosen.len(), rows.len())),
                    )
                    .child(div().flex_1().min_w(Space::MD))
                    .child(
                        Button::new("new-run-cancel", "Cancel")
                            .kind(ButtonKind::Ghost)
                            .on_click(cx.listener(|window, _, _, cx| {
                                window.new_run = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-run-start", "Run")
                            .kind(ButtonKind::Primary)
                            .icon(Icon::PlayFilled)
                            .disabled(nothing_chosen)
                            .on_click(cx.listener(|window, _, _, cx| window.start_new_run(cx))),
                    ),
            );
        Some(sheet("new-run", content, theme))
    }

    /// The New Run sheet's Run button, and Return on it: the flows still chosen, if any.
    pub(crate) fn start_new_run(&mut self, cx: &mut Context<Self>) {
        let (Some(new_run), Some(flows)) = (&self.new_run, &self.model.flows) else {
            return;
        };
        let rows = flows.rows();
        let chosen: Vec<FlowId> = rows
            .iter()
            .filter(|r| !new_run.dropped.contains(r.id()))
            .map(|r| r.id().clone())
            .collect();
        if chosen.is_empty() {
            return;
        }
        // Every flow is asked for by naming none.
        let flows = if chosen.len() == rows.len() {
            Vec::new()
        } else {
            chosen
        };
        self.new_run = None;
        self.start_run(flows, cx);
    }
}

fn tagged(rows: &[FlowRow], tag: &str) -> HashSet<FlowId> {
    rows.iter()
        .filter(|r| r.flow.tags.iter().any(|t| t == tag))
        .map(|r| r.id().clone())
        .collect()
}

fn runs_row(
    index: usize,
    session: &SessionSummary,
    now: SystemTime,
    theme: Theme,
) -> gpui::Stateful<Div> {
    let duration = match session_duration(session) {
        Some(duration) => brief(duration),
        // Ended without a time, as a killed run's log does: nothing to count.
        None if session.state.is_terminal() => "–".to_owned(),
        None => elapsed(now.duration_since(session.started_at).unwrap_or_default()),
    };
    table_row(("runs-row", index), theme)
        .child(
            column(STARTED)
                .text_color(theme.ink_subtle())
                .child(age(session.started_at, now)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.ink())
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(session_title(session)),
        )
        .child(column(RESULT).child(StatusBadge::new(
            session_result_title(session),
            session_tone(session),
        )))
        .child(
            column(FLOWS)
                .text_right()
                .child(session_flows_text(session)),
        )
        .child(
            column(DURATION)
                .text_right()
                .code()
                .text_color(theme.ink_subtle())
                .child(duration),
        )
}

/// The inspector beside the runs: how many there are and how they ended.
pub fn summary_section(sessions: &[SessionSummary]) -> AnyElement {
    let count = |tone: StatusTone| {
        sessions
            .iter()
            .filter(|s| session_tone(s) == tone)
            .count()
            .to_string()
    };
    InspectorSection::new("Runs")
        .child(InspectorRow::new("Total", sessions.len().to_string()))
        .child(InspectorRow::new("Running", count(StatusTone::Running)))
        .child(InspectorRow::new("Passed", count(StatusTone::Pass)))
        .child(InspectorRow::new("Failed", count(StatusTone::Fail)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_hold_twenty_five_and_the_last_holds_the_rest() {
        // When / Then a page and a count give a clamped page and its rows
        assert_eq!(page_range(0, 0), (0, 0..0));
        assert_eq!(page_range(0, 30), (0, 0..25));
        assert_eq!(page_range(1, 30), (1, 25..30));
        // A page past the end shows the last, as the list shrank.
        assert_eq!(page_range(4, 30), (1, 25..30));
    }
}
