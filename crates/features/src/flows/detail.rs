//! A flow in full: its header and tabs, over its steps or its YAML.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div};

use crampet_design_system::Icon;
use crampet_design_system::{
    Button, ButtonKind, Page, PageHeader, Space, StatusBadge, StatusTone, Stroke, TabPicker,
    TextStyle, Theme, TypeStyled, tag_chip,
};
use crampet_workspace::flows::FlowRow;

use super::steps::step_list;
use crate::window::ProjectWindow;
use crate::window::toolbar::back_link;

impl ProjectWindow {
    /// A flow in full: its header, then its steps or its YAML.
    pub(super) fn flow_detail(
        &mut self,
        row: &FlowRow,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        let tabs = tab_bar(row, editor_view, is_dirty, theme, cx);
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
}

/// Steps or YAML, whether the YAML is edited, and where the flow runs.
fn tab_bar(
    row: &FlowRow,
    selected: usize,
    is_dirty: bool,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Div {
    let view = cx.entity().downgrade();
    div()
        .flex()
        .items_center()
        .gap(Space::SM)
        .px(Space::SM)
        .py(Space::XS)
        .border_b(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .child(
            TabPicker::new("flow-tab", ["Steps", "YAML"])
                .selected(selected)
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
        )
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
