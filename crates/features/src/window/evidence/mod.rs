//! A session's
//! evidence (D26, D30). Where each flow that didn't pass stopped, then every file the run wrote,
//! grouped by flow; the inspector previews the chosen one.
//!
//! Quick Look, Open, Show in Finder and the context menu are the platform's: crampet-app opens
//! `EvidenceModel::quick_look` and the files (#311's report).

mod comparison;
mod files;
mod image;
mod inspector;
mod stop;
mod wireframe;

use gpui::prelude::*;
use gpui::{AnyElement, Context, div, px};

use crampet_design_system::{ActiveTheme, Panel, Space, Spinner, Stroke, TextStyle, TypeStyled};
use crampet_workspace::evidence::EvidencePhase;

use super::ProjectWindow;
use crate::sessions::report::failure_message;

pub(crate) use image::evidence_image;
pub use image::image_size;
pub(super) use wireframe::{screen_size, wireframe};

impl ProjectWindow {
    /// The Evidence tab's content, while it shows.
    pub(super) fn evidence_tab(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.model.session_tab != crampet_workspace::window::SessionTab::Evidence {
            return None;
        }
        let query = self.input(super::inputs::Field::EvidenceQuery, cx);
        let theme = cx.theme();
        let session = self.session.as_ref()?;
        let run = &session.run.state;
        let model = self.model.evidence()?;
        let mut content: Vec<AnyElement> = Vec::new();
        match model.phase() {
            EvidencePhase::Loading => content.push(
                div()
                    .h(px(80.))
                    .child(Spinner::filling())
                    .into_any_element(),
            ),
            EvidencePhase::Failed(error) => content.push(
                Panel::new()
                    .flush()
                    .child(failure_message(
                        "Can't Read the Evidence",
                        &error.message,
                        theme,
                    ))
                    .into_any_element(),
            ),
            EvidencePhase::Loaded => {
                if run.running().is_some() && !run.phase().is_terminal() {
                    content.push(
                        div()
                            .px(Space::LG)
                            .py(Space::SM)
                            .border_b(Stroke::HAIRLINE)
                            .border_color(theme.hairline())
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_subtle())
                            .child("A flow's files are written when it finishes.")
                            .into_any_element(),
                    );
                }
                for (index, stop) in model.stops().iter().enumerate() {
                    content.push(stop::stop_panel(index, stop, run, theme, cx).into_any_element());
                }
                let groups = model.groups(run);
                content.push(
                    self.files_panel(&groups, query, theme, cx)
                        .into_any_element(),
                );
            }
        }
        Some(div().flex().flex_col().children(content).into_any_element())
    }
}
