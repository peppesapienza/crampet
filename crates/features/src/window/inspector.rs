//! The window's context column, chosen by the route. A session's device
//! and chosen evidence file, the runs' summary, on Flows the selector debt, the agents' roles or
//! sign-in, then the checkout.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div};

use crampet_design_system::TypeStyled;
use crampet_design_system::{ActiveTheme, InspectorRow, InspectorSection, Space, TextStyle};
use crampet_workspace::flows::FlowsPhase;
use crampet_workspace::window::{AgentPage, Route, SessionTab};

use super::ProjectWindow;
use crate::presentation::abbreviating_with_tilde;
use crampet_design_system::copyable_value;

impl ProjectWindow {
    pub(super) fn inspector(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let route = self.model.route();
        let mut sections: Vec<AnyElement> = Vec::new();
        if let Route::Session(id) = route {
            if self.model.session_tab == SessionTab::Evidence
                && let Some(section) = self.evidence_inspector(cx)
            {
                sections.push(section);
            }
            if let Some(section) = self.replay_inspector(cx) {
                sections.push(section);
            }
            let is_over = self.is_session_over(id);
            sections.push(self.device_section(is_over, cx));
            sections.push(self.session_section(&id.to_string(), cx));
        }
        if route == Route::Author {
            sections.extend(self.author_inspector_sections(cx));
        }
        if route == Route::Runs {
            sections.push(crate::runs::summary_section(&self.model.sessions.sessions));
        }
        if route == Route::Agents
            && let Some(project) = self.model.project()
        {
            let agents = project.config.agents();
            let sign_in = self.model.agents.state();
            sections.extend(match self.model.agent_page {
                Some(AgentPage::ClaudeCode) => {
                    crate::claude_code::inspector_sections(agents, sign_in, theme)
                }
                None => crate::agents::inspector_sections(agents, sign_in, theme),
            });
        }
        if route == Route::Flows
            && let Some(flows) = &self.model.flows
            && matches!(flows.phase(), FlowsPhase::Loaded)
        {
            match flows.opened_flow.as_ref().and_then(|id| flows.row(id)) {
                Some(row) => sections.extend(crate::flows::inspector_sections(row, theme)),
                None => sections.push(crate::flows::grades_section(flows, theme)),
            }
        }
        // The checkout is the same on every route, so it comes after what the route is about.
        if route != Route::Agents {
            sections.push(self.checkout_section(cx));
        }
        div().size_full().bg(theme.sidebar()).child(
            div().id("inspector").size_full().overflow_y_scroll().child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::LG)
                    .p(Space::LG)
                    .children(sections),
            ),
        )
    }

    /// The session's id, which `crampet run --output` and its folder are named after.
    fn session_section(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let copied = self.is_copied(id);
        let value = id.to_owned();
        InspectorSection::new("Session")
            .child(InspectorRow::new(
                "ID",
                copyable_value(
                    "copy-session-id",
                    id.to_owned(),
                    id.to_owned(),
                    copied,
                    cx.theme(),
                    cx.listener(move |window, _, _, cx| window.copy(&value, cx)),
                ),
            ))
            .into_any_element()
    }

    fn checkout_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let folder = self.model.checkout.folder.display().to_string();
        let shown = abbreviating_with_tilde(&self.model.checkout.folder);
        let copied = self.is_copied(&folder);
        let value = folder.clone();
        let mut section = InspectorSection::new("Checkout").child(InspectorRow::new(
            "Folder",
            copyable_value(
                "copy-folder",
                shown,
                folder,
                copied,
                theme,
                cx.listener(move |window, _, _, cx| window.copy(&value, cx)),
            ),
        ));
        if let Some(project) = self.model.project() {
            let id = project.config.id.to_string();
            let copied = self.is_copied(&id);
            let value = id.clone();
            section = section.child(InspectorRow::new(
                "Project ID",
                copyable_value(
                    "copy-project-id",
                    id.clone(),
                    id,
                    copied,
                    theme,
                    cx.listener(move |window, _, _, cx| window.copy(&value, cx)),
                ),
            ));
        }
        div()
            .text_style(TextStyle::Callout)
            .child(section)
            .into_any_element()
    }
}
