//! `FlowsView.swift`, `FlowTable.swift` and `FlowDetailView.swift`: the checkout's flows (screen
//! 4). A table to browse, and a flow's steps and YAML to read and edit.
//!
//! The YAML is shown highlighted and read-only until #310's text input lands; Revert and Save act
//! on the editor's text as Swift's do.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, ElementId, SharedString, Window, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, HairlineDivider, Height, InspectorRow, InspectorSection, Page,
    PageHeader, PlatformText, SelectableText, SelectorGradeBadge, Space, StatusBadge, StatusTone,
    Stroke, TabPicker, TextStyle, Theme, Tooltip, TypeStyled, help, selectable_code_chip,
};
use crampet_execution::RecordedResult;
use crampet_flows::Grade;
use crampet_workspace::flows::{FlowRow, FlowsModel, FlowsPhase, StepRow};

use crate::presentation::{brief, grade_badge, grade_basis, relative, result_title, result_tone};
use crate::window::ProjectWindow;
use crate::window::toolbar::back_link;
use crampet_design_system::{
    ContentUnavailable, Spinner, column, table_header, table_row, tag_chip,
};

const TAGS: f32 = 150.;
const STEPS: f32 = 44.;
const SELECTORS: f32 = 64.;
const LAST_RUN: f32 = 168.;
const DURATION: f32 = 64.;

/// Which columns fit: Duration goes first in a narrow window, then Steps, then Tags; the flow, its
/// grade and its last result always show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowColumns {
    pub shows_tags: bool,
    pub shows_steps: bool,
    pub shows_duration: bool,
}

impl FlowColumns {
    /// `width` is the table's; 0 before it's laid out, when every column shows.
    pub fn new(width: f32) -> Self {
        let fits = |least: f32| width >= least || width == 0.;
        Self {
            shows_duration: fits(820.),
            shows_steps: fits(700.),
            shows_tags: fits(600.),
        }
    }
}

const GRADES: [Grade; 5] = [Grade::A, Grade::B, Grade::C, Grade::D, Grade::F];

impl ProjectWindow {
    pub(crate) fn flows_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let Some(model) = &self.model.flows else {
            return div().into_any_element();
        };
        match model.phase() {
            FlowsPhase::Loading => Spinner::filling().into_any_element(),
            FlowsPhase::Failed(error) => {
                ContentUnavailable::new("Can't Read the Flows", Icon::TriangleAlert)
                    .description(
                        div()
                            .id("flows-error")
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .code()
                            .child(SelectableText::new(
                                "flows-error-text",
                                error.message.clone(),
                            )),
                    )
                    .action(
                        Button::new("flows-retry", "Try Again")
                            .kind(ButtonKind::Secondary)
                            .on_click(cx.listener(|window, _, _, cx| {
                                let step = window.model.flows_step(FlowsModel::begin_load);
                                let step = step.lens(|window: &mut Self| Some(&mut window.model));
                                window.run(step, cx).detach();
                            })),
                    )
                    .into_any_element()
            }
            FlowsPhase::Loaded => {
                // In place rather than pushed: the breadcrumbs lead back (D56).
                let opened = model.opened_flow.as_ref().and_then(|id| model.row(id));
                match opened {
                    Some(row) => {
                        let row = row.clone();
                        self.flow_detail(&row, theme, cx)
                    }
                    None => self.flow_table(window, theme, cx),
                }
            }
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one screen's layout, as its SwiftUI body"
    )]
    fn flow_table(&mut self, window: &Window, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let search = self.input(crate::window::inputs::Field::FlowSearch, cx);
        let Some(model) = &self.model.flows else {
            return div().into_any_element();
        };
        let folder = model.folder();
        let header = PageHeader::new("Flows", ".crampet/flows").action(
            Button::new("reveal-flows", PlatformText::CURRENT.reveal_in_file_manager)
                .kind(ButtonKind::Ghost)
                .icon(Icon::Folder)
                .on_click(move |_, _, cx| cx.reveal_path(&folder)),
        );
        let mut page = Page::new("flows").flush().header(header);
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
        let selected_tag = model.selected_tag.clone();
        let filters = div()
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
                    .child(format!("{} of {}", visible.len(), model.rows().len())),
            );
        page = page.child(filters);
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
        let now = SystemTime::now();
        let mut table = div()
            .flex()
            .flex_col()
            .w_full()
            .child(HairlineDivider)
            .child(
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
                    }),
            );
        for (index, row) in visible.iter().enumerate() {
            let id = row.id().clone();
            table = table.child(HairlineDivider).child(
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
        page.child(table.child(HairlineDivider)).into_any_element()
    }

    /// A flow in full: its header, then its steps or its YAML.
    fn flow_detail(&mut self, row: &FlowRow, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id().clone();
        let (is_dirty, editor_view) = {
            let Some(model) = &mut self.model.flows else {
                return div().into_any_element();
            };
            let Some(editor) = model.editor(&id) else {
                return div().into_any_element();
            };
            (editor.is_dirty(), self.flow_tab)
        };
        let view = cx.entity().downgrade();
        let tabs = div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .px(Space::SM)
            .py(Space::XS)
            .border_b(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .child(
                TabPicker::new("flow-tab", ["Steps", "YAML"])
                    .selected(editor_view)
                    .on_select(move |index, _, cx| {
                        let _ = view.update(cx, |window, cx| {
                            window.flow_tab = index;
                            cx.notify();
                        });
                    }),
            )
            .child(div().flex_1().min_w(Space::MD))
            .when(is_dirty, |tabs| {
                tabs.child(StatusBadge::new("Edited", StatusTone::Attention))
            })
            .children(row.flow.environments.iter().map(|environment| {
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_muted())
                    .child(format!("▤ {environment}"))
            }))
            .children(
                row.flow
                    .tags
                    .iter()
                    .map(|tag| tag_chip(tag.clone(), false, theme)),
            );
        let content = if self.flow_tab == 0 {
            div()
                .id("flow-steps")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(step_list(&row.steps, theme))
                .into_any_element()
        } else {
            self.yaml_editor(&id, theme, cx)
        };
        // The steps scroll in their panel and the editor on its own, under the header and tabs.
        let back = back_link(
            "crumb-flows",
            "Flows",
            "Back to the flows (Esc)",
            theme,
            cx.listener(|window, _, _, cx| {
                if let Some(flows) = &mut window.model.flows {
                    flows.opened_flow = None;
                }
                cx.notify();
            }),
        );
        Page::fixed("flow-detail")
            .flush()
            .header(flow_header(row).leading(back))
            .child(tabs)
            .child(content)
            .into_any_element()
    }

    /// The flow file's text. Saving writes the canonical form, so comments aren't kept (O4).
    fn yaml_editor(
        &mut self,
        id: &crampet_primitives::FlowId,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.input(crate::window::inputs::Field::FlowYaml, cx);
        let Some(editor) = self.model.flows.as_mut().and_then(|f| f.editor(id)) else {
            return div().into_any_element();
        };
        let is_saving_now = editor.is_saving();
        if input.read(cx).is_enabled() == is_saving_now {
            input.update(cx, |input, cx| input.set_enabled(!is_saving_now, cx));
        }
        let Some(editor) = self.model.flows.as_mut().and_then(|f| f.editor(id)) else {
            return div().into_any_element();
        };
        let problem = editor.problem().map(|p| p.message.clone());
        let (is_dirty, is_saving, can_save) =
            (editor.is_dirty(), editor.is_saving(), editor.can_save());
        let note: Option<AnyElement> = match problem {
            Some(problem) => Some(
                div()
                    .flex()
                    .gap(Space::XS)
                    .text_style(TextStyle::Callout)
                    .text_color(theme.fail())
                    .child(
                        Icon::TriangleAlertFilled
                            .image()
                            .size(px(14.))
                            .color(theme.fail()),
                    )
                    .child(SelectableText::new("yaml-problem", problem))
                    .into_any_element(),
            ),
            None if is_dirty => Some(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_subtle())
                    .child("Saved in canonical form; comments aren't kept.")
                    .into_any_element(),
            ),
            None => None,
        };
        let revert_id = id.clone();
        let save_id = id.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("flow-yaml")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(Space::LG)
                    .py(Space::SM)
                    .child(input),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .px(Space::LG)
                    .h(Height::BAR)
                    .border_t(Stroke::HAIRLINE)
                    .border_color(theme.hairline())
                    .children(note)
                    .child(div().flex_1())
                    .child(
                        Button::new("revert", "Revert")
                            .kind(ButtonKind::Ghost)
                            .disabled(!is_dirty || is_saving)
                            .on_click(cx.listener(move |window, _, _, cx| {
                                if let Some(editor) = window
                                    .model
                                    .flows
                                    .as_mut()
                                    .and_then(|f| f.editor(&revert_id))
                                {
                                    editor.revert();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save", "Save")
                            .kind(ButtonKind::Primary)
                            .disabled(!can_save)
                            .on_click(cx.listener(move |window, _, _, cx| {
                                let id = save_id.clone();
                                let step = window.model.flows_step(|flows| flows.begin_save(&id));
                                let step = step.lens(|window: &mut Self| Some(&mut window.model));
                                window.run(step, cx).detach();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The sidebar's and the inspector's widths, as the detail is what's left of the window.
    fn side_columns_width(&self) -> f32 {
        match self.columns {
            crate::window::Columns::All => {
                let sidebar = if self.is_sidebar_hidden {
                    0.
                } else {
                    crate::window::SIDEBAR_WIDTH
                };
                sidebar
                    + if self.model.is_inspector_presented {
                        crate::window::INSPECTOR_WIDTH
                    } else {
                        0.
                    }
            }
            _ => 0.,
        }
    }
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

/// The flow's name, id and intent, and what can be done with it.
fn flow_header(row: &FlowRow) -> PageHeader {
    // Disabled: the Maestro exporter doesn't exist yet, and Run Flow isn't wired to the window's
    // run yet.
    PageHeader::new(row.flow.name.clone(), row.flow.intent.clone()).action(
        div()
            .flex()
            .gap(Space::SM)
            .child(
                Button::new("export-maestro", "Export to Maestro")
                    .kind(ButtonKind::Ghost)
                    .disabled(true),
            )
            .child(
                Button::new("run-flow", "Run Flow")
                    .kind(ButtonKind::Primary)
                    .icon(Icon::PlayFilled)
                    .disabled(true),
            ),
    )
}

fn step_list(steps: &[StepRow], theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .children(steps.iter().enumerate().flat_map(|(index, step)| {
            let divider = (index > 0).then(|| HairlineDivider.into_any_element());
            divider
                .into_iter()
                .chain(Some(step_row(step, theme).into_any_element()))
        }))
}

fn step_row(step: &StepRow, theme: Theme) -> Div {
    let id = |part: &str| ElementId::Name(format!("step-{}-{part}", step.id).into());
    div()
        .flex()
        .items_start()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::SM)
        .child(
            div()
                .flex_none()
                .w(px(34.))
                .code()
                .text_color(theme.ink_subtle())
                .child(step.id.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XS)
                .min_w_0()
                .child(
                    div()
                        .text_color(theme.ink())
                        .child(SelectableText::new(id("intent"), step.intent.clone())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(
                            div()
                                .code()
                                .text_color(theme.glacier())
                                .child(SelectableText::new(id("action"), step.action.clone())),
                        )
                        .children(
                            step.selector
                                .clone()
                                .map(|s| selectable_code_chip(id("selector"), s, false, theme)),
                        )
                        .children(
                            step.detail
                                .clone()
                                .map(|d| selectable_code_chip(id("detail"), d, true, theme)),
                        ),
                )
                .children(step.fallbacks.iter().enumerate().map(|(index, fallback)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(div().code().text_color(theme.ink_subtle()).child(
                            SelectableText::new(id(&format!("fallback-{index}")), "fallback"),
                        ))
                        .child(selectable_code_chip(
                            id(&format!("fallback-{index}-selector")),
                            fallback.clone(),
                            false,
                            theme,
                        ))
                }))
                .children(step.note.clone().map(|note| {
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .child(SelectableText::new(id("note"), note))
                })),
        )
        .child(div().flex_1().min_w(Space::MD))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(Space::SM)
                .when(step.is_optional, |badges| {
                    badges.child(StatusBadge::new("optional", StatusTone::Neutral))
                })
                .when(step.is_locked, |badges| {
                    badges.child(help(
                        id("locked"),
                        "Locked: a heal can't change this step",
                        StatusBadge::new("locked", StatusTone::Neutral).icon(Icon::LockFilled),
                    ))
                })
                .children(
                    step.grade
                        .map(|grade| SelectorGradeBadge::new(grade_badge(grade))),
                ),
        )
}

/// The inspector's selector debt: how many flows have each grade as their weakest.
pub fn grades_section(model: &FlowsModel, theme: Theme) -> AnyElement {
    InspectorSection::new("Weakest Selector")
        .children(GRADES.iter().map(|grade| {
            // `InspectorRow` takes a text label; this one has the grade's badge in it.
            div()
                .flex()
                .items_center()
                .gap(Space::MD)
                .w_full()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .text_color(theme.ink_subtle())
                        .child(SelectorGradeBadge::new(grade_badge(*grade)))
                        .child(grade_basis(*grade)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_color(theme.ink())
                        .child(model.flow_count(*grade).to_string()),
                )
        }))
        .into_any_element()
}

/// The inspector beside a flow: how it last ran and what it needs to run.
pub fn inspector_sections(row: &FlowRow, theme: Theme) -> Vec<AnyElement> {
    let mut last_run = InspectorSection::new("Last Run");
    match &row.last_result {
        Some(result) => {
            last_run = last_run
                .child(InspectorRow::new(
                    "Result",
                    StatusBadge::new(result_title(result.status), result_tone(result.status)),
                ))
                .child(InspectorRow::new(
                    "Finished",
                    relative(result.finished_at, SystemTime::now(), true),
                ))
                .child(InspectorRow::new("Duration", brief(result.duration)));
            if let Some(stopped) = &result.stopped_at {
                last_run = last_run.child(InspectorRow::new(
                    "Stopped At",
                    div().code().child(stopped.to_string()),
                ));
            }
        }
        None => {
            last_run = last_run.child(div().text_color(theme.ink_subtle()).child("Never run"));
        }
    }
    let names = |id: &'static str, names: Vec<String>| -> AnyElement {
        if names.is_empty() {
            div()
                .text_style(TextStyle::Body)
                .child("none")
                .into_any_element()
        } else {
            div()
                .code()
                .text_right()
                .child(SelectableText::new(id, names.join("\n")))
                .into_any_element()
        }
    };
    let environments = if row.flow.environments.is_empty() {
        "any".to_owned()
    } else {
        list(&row.flow.environments)
    };
    vec![
        last_run.into_any_element(),
        InspectorSection::new("Needs")
            .child(InspectorRow::new(
                "Variables",
                names("variable-names", row.flow.value_names()),
            ))
            .child(InspectorRow::new(
                "Secrets",
                // Their names; a flow holds no values.
                names("secret-names", row.flow.secret_names()),
            ))
            .child(InspectorRow::new("Environments", environments))
            .into_any_element(),
    ]
}

/// `a, b and c`, as `formatted()` lists in English.
pub fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_tables_drop_duration_then_steps_then_tags() {
        let all = FlowColumns::new(0.);
        assert!(all.shows_duration && all.shows_steps && all.shows_tags);
        assert_eq!(
            FlowColumns::new(820.),
            FlowColumns {
                shows_tags: true,
                shows_steps: true,
                shows_duration: true
            }
        );
        let medium = FlowColumns::new(700.);
        assert!(!medium.shows_duration && medium.shows_steps && medium.shows_tags);
        let narrow = FlowColumns::new(600.);
        assert!(!narrow.shows_steps && narrow.shows_tags);
        assert!(!FlowColumns::new(599.).shows_tags);
    }

    #[test]
    fn lists_read_as_english() {
        let words = |w: &[&str]| w.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(list(&words(&["local"])), "local");
        assert_eq!(list(&words(&["local", "staging"])), "local and staging");
        assert_eq!(list(&words(&["a", "b", "c"])), "a, b, and c");
    }
}
