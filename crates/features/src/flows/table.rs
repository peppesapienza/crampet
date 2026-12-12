//! The flows' table, with its search and tag filters.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, SharedString, Window, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    Button, ButtonKind, ContentUnavailable, HairlineDivider, Page, PageHeader, PlatformText,
    SelectorGradeBadge, Space, StatusBadge, TextInput, TextStyle, Theme, Tooltip, TypeStyled,
    column, help, table_header, table_row, tag_chip,
};
use crampet_execution::RecordedResult;
use crampet_workspace::flows::{FlowRow, FlowsModel};

use super::FlowColumns;
use crate::presentation::{brief, grade_badge, relative, result_title, result_tone};
use crate::window::{Columns, INSPECTOR_WIDTH, ProjectWindow, SIDEBAR_WIDTH};

const TAGS: f32 = 150.;
const STEPS: f32 = 44.;
const SELECTORS: f32 = 64.;
const LAST_RUN: f32 = 168.;
const DURATION: f32 = 64.;

impl ProjectWindow {
    pub(super) fn flow_table(
        &mut self,
        window: &Window,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search = self.input(crate::window::inputs::Field::FlowSearch, cx);
        let Some(model) = &self.model.flows else {
            return div().into_any_element();
        };
        let mut page = Page::new("flows").flush().header(table_page_header(model));
        if model.rows().is_empty() {
            return page
                .child(
                    ContentUnavailable::new("No Flows Yet", Icon::List).description(
                        "Describe a journey in New Flow, or add a .flow.yaml to .crampet/flows.",
                    ),
                )
                .into_any_element();
        }
        let visible: Vec<FlowRow> = model.visible_rows().into_iter().cloned().collect();
        page = page.child(filter_bar(model, search, visible.len(), theme, cx));
        if visible.is_empty() {
            return page
                .child(
                    ContentUnavailable::new(
                        format!("No Results for \"{}\"", model.search_text),
                        Icon::Search,
                    )
                    .description("Check the spelling or try a new search."),
                )
                .into_any_element();
        }
        // The detail's width: GPUI can't read a laid-out one.
        let window_width = self
            .frame_width
            .unwrap_or_else(|| f32::from(window.viewport_size().width));
        let width = window_width - self.side_columns_width();
        let columns = FlowColumns::new(width.max(1.));
        page.child(table(&visible, columns, theme, cx))
            .into_any_element()
    }

    /// The sidebar's and the inspector's widths, as the detail is what's left of the window.
    fn side_columns_width(&self) -> f32 {
        match self.columns {
            Columns::All => {
                let sidebar = if self.is_sidebar_hidden {
                    0.
                } else {
                    SIDEBAR_WIDTH
                };
                sidebar
                    + if self.model.is_inspector_presented {
                        INSPECTOR_WIDTH
                    } else {
                        0.
                    }
            }
            _ => 0.,
        }
    }
}

fn table_page_header(model: &FlowsModel) -> PageHeader {
    let folder = model.folder();
    PageHeader::new("Flows", ".crampet/flows").action(
        Button::new("reveal-flows", PlatformText::CURRENT.reveal_in_file_manager)
            .kind(ButtonKind::Ghost)
            .icon(Icon::Folder)
            .on_click(move |_, _, cx| cx.reveal_path(&folder)),
    )
}

/// The search field, a chip for each tag, and how many flows they leave.
fn filter_bar(
    model: &FlowsModel,
    search: Entity<TextInput>,
    shown: usize,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Div {
    let selected_tag = model.selected_tag.clone();
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .px(Space::LG)
        .py(Space::SM)
        .child(div().w(px(240.)).child(search))
        .children(model.tags().into_iter().enumerate().map(|(index, tag)| {
            let selected = selected_tag.as_ref() == Some(&tag);
            let chosen = tag.clone();
            div()
                .id(("tag-filter", index))
                .cursor_pointer()
                .on_click(cx.listener(move |window, _, _, cx| {
                    if let Some(flows) = &mut window.model.flows {
                        flows.selected_tag = if flows.selected_tag.as_ref() == Some(&chosen) {
                            None
                        } else {
                            Some(chosen.clone())
                        };
                    }
                    cx.notify();
                }))
                .child(tag_chip(tag, selected, theme))
        }))
        .child(div().flex_1().min_w(Space::SM))
        .child(
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme.ink_subtle())
                .child(format!("{shown} of {}", model.rows().len())),
        )
}

/// The headings, then a row for each flow, which a click opens.
fn table(
    visible: &[FlowRow],
    columns: FlowColumns,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Div {
    let now = SystemTime::now();
    let mut table = div()
        .flex()
        .flex_col()
        .w_full()
        .child(HairlineDivider)
        .child(headings(columns, theme));
    for (index, row) in visible.iter().enumerate() {
        let id = row.id().clone();
        table =
            table
                .child(HairlineDivider)
                .child(
                    flow_row(index, row, columns, now, theme).on_click(cx.listener(
                        move |window, _, _, cx| {
                            if let Some(flows) = &mut window.model.flows {
                                flows.opened_flow = Some(id.clone());
                            }
                            cx.notify();
                        },
                    )),
                );
    }
    table.child(HairlineDivider)
}

fn headings(columns: FlowColumns, theme: Theme) -> Div {
    table_header(theme)
        .child(div().flex_1().child("Flow"))
        .when(columns.shows_tags, |row| {
            row.child(column(TAGS).child("Tags"))
        })
        .when(columns.shows_steps, |row| {
            row.child(column(STEPS).text_right().child("Steps"))
        })
        .child(column(SELECTORS).child("Selectors"))
        .child(column(LAST_RUN).child("Last Run"))
        .when(columns.shows_duration, |row| {
            row.child(column(DURATION).text_right().child("Duration"))
        })
}

fn flow_row(
    index: usize,
    row: &FlowRow,
    columns: FlowColumns,
    now: SystemTime,
    theme: Theme,
) -> gpui::Stateful<Div> {
    table_row(("flow-row", index), theme)
        .tooltip(Tooltip::text(row.id().to_string()))
        .text_color(theme.ink())
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(theme.ink())
                        .child(row.flow.name.clone()),
                )
                // A narrow column is the name's; the id is in the row's tooltip and the detail.
                .when(columns.shows_steps, |cell| {
                    cell.child(
                        div()
                            .flex_none()
                            .code_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .child(row.id().to_string()),
                    )
                }),
        )
        .when(columns.shows_tags, |line| {
            line.child(
                column(TAGS).flex().gap(Space::XS).children(
                    row.flow
                        .tags
                        .iter()
                        .map(|tag| tag_chip(tag.clone(), false, theme)),
                ),
            )
        })
        .when(columns.shows_steps, |line| {
            line.child(
                column(STEPS)
                    .text_right()
                    .child(row.step_count().to_string()),
            )
        })
        .child(
            column(SELECTORS).child(match row.worst_grade() {
                Some(grade) => help(
                    SharedString::from(format!("worst-grade-{}", row.flow.id)),
                    "The weakest selector in this flow",
                    SelectorGradeBadge::new(grade_badge(grade)),
                )
                .into_any_element(),
                None => div()
                    .text_color(theme.ink_subtle())
                    .child("–")
                    .into_any_element(),
            }),
        )
        .child(column(LAST_RUN).child(last_result(row.last_result.as_ref(), now, theme)))
        .when(columns.shows_duration, |line| {
            line.child(
                column(DURATION)
                    .text_right()
                    .code()
                    .text_color(theme.ink_subtle())
                    .child(
                        row.last_result
                            .as_ref()
                            .map_or_else(String::new, |r| brief(r.duration)),
                    ),
            )
        })
}

/// When a flow last ran and how it ended; "Never run" before that.
fn last_result(result: Option<&RecordedResult>, now: SystemTime, theme: Theme) -> Div {
    match result {
        Some(result) => div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(StatusBadge::new(
                result_title(result.status),
                result_tone(result.status),
            ))
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_subtle())
                    .whitespace_nowrap()
                    .child(relative(result.finished_at, now, true)),
            ),
        None => div()
            .text_style(TextStyle::Callout)
            .text_color(theme.ink_subtle())
            .child("Never run"),
    }
}
