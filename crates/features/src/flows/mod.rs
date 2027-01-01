//! The checkout's flows (screen
//! 4). A table to browse, and a flow's steps and YAML to read and edit.
//!
//! The YAML is shown highlighted and read-only until #310's text input lands; Revert and Save act
//! on the editor's text.

mod detail;
mod editor;
mod inspector;
mod steps;
mod table;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Window, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ContentUnavailable, SelectableText, Spinner, TypeStyled,
};
use crampet_workspace::flows::{FlowsModel, FlowsPhase};

use crate::window::ProjectWindow;

pub use inspector::{grades_section, inspector_sections, list};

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_tables_drop_duration_then_steps_then_tags() {
        // When / Then each narrower width drops one more column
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
        // Given one to three words
        let words = |w: &[&str]| w.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();

        // When / Then they join as a sentence would
        assert_eq!(list(&words(&["local"])), "local");
        assert_eq!(list(&words(&["local", "staging"])), "local and staging");
        assert_eq!(list(&words(&["a", "b", "c"])), "a, b, and c");
    }
}
