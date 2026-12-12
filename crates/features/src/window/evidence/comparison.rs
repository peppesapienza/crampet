//! Compare with Last Green: the sheet with both screens and what changed.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div, px};

use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, PageHeader, Panel, SelectableText, Space, TextStyle, Theme,
    TypeStyled, sheet,
};
use crampet_workspace::evidence::{Comparison, SnapshotPreview};

use super::wireframe::wireframe;
use crate::presentation::relative;
use crate::window::ProjectWindow;

impl ProjectWindow {
    /// Where a flow stopped beside the same step in its last green run.
    pub(in crate::window) fn comparison_sheet(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let comparison = self.model.evidence()?.comparison.as_ref()?;
        let name = self
            .session
            .as_ref()
            .and_then(|s| s.run.state.name(&comparison.flow_id))
            .map_or_else(|| comparison.flow_id.to_string(), str::to_owned);
        let content = comparison_view(comparison, &name, SystemTime::now(), theme).child(
            div().flex().justify_end().child(
                Button::new("comparison-done", "Done")
                    .kind(ButtonKind::Primary)
                    .on_click(cx.listener(|window, _, _, cx| {
                        if let Some(evidence) = window.model.evidence_mut() {
                            evidence.comparison = None;
                        }
                        cx.notify();
                    })),
            ),
        );
        Some(sheet("comparison", content, theme))
    }
}

/// The comparison's content: the green screen, the failing one, and what changed.
fn comparison_view(comparison: &Comparison, name: &str, now: SystemTime, theme: Theme) -> Div {
    let (removed, added) = comparison.changes();
    let screen = |preview: &SnapshotPreview, caption: String| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(Space::SM)
            .child(wireframe(preview, px(200.)))
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_subtle())
                    .child(caption),
            )
    };
    let mut changes = div().flex().flex_col().gap(Space::SM).child(
        div()
            .text_style(TextStyle::Headline)
            .child(SelectableText::new("what-changed", "What Changed")),
    );
    if removed.is_empty() && added.is_empty() {
        changes = changes.child(
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .child(SelectableText::new(
                    "no-changes",
                    "The same elements, by role and name.",
                )),
        );
    }
    changes = changes
        .children(removed.iter().enumerate().map(|(index, e)| {
            div()
                .code()
                .text_color(theme.fail())
                .child(SelectableText::new(
                    ("removed", index),
                    format!("− {}", e.title),
                ))
        }))
        .children(added.iter().enumerate().map(|(index, e)| {
            div()
                .code()
                .text_color(theme.pass())
                .child(SelectableText::new(
                    ("added", index),
                    format!("+ {}", e.title),
                ))
        }));
    div()
        .flex()
        .flex_col()
        .min_w(px(760.))
        .min_h(px(520.))
        .bg(theme.canvas())
        .child(PageHeader::new(
            format!("{name} · {}", comparison.step),
            "This run against the last one that passed the flow",
        ))
        .child(
            div()
                .flex()
                .items_start()
                .gap(Space::XL)
                .p(Space::LG)
                .child(screen(
                    &comparison.green,
                    format!(
                        "Passed {}",
                        relative(comparison.last_green.finished_at, now, false)
                    ),
                ))
                .child(screen(&comparison.failing, "Stopped here".to_owned()))
                .child(div().flex_1().child(Panel::new().child(changes))),
        )
}
