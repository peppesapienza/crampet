//! Where a flow stopped: the panel above the files.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Stateful, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    Button, ButtonKind, Panel, PlatformText, Radius, SelectableText, Space, TextStyle, Theme,
    Tooltip, TypeStyled, code_chip,
};
use crampet_workspace::evidence::{Candidate, EvidenceItem, Stop};
use crampet_workspace::flows::StepRow;
use crampet_workspace::runs::RunViewState;

use super::image::evidence_image;
use crate::presentation::{likeness_title, relative};
use crate::window::{ProjectWindow, evidence_lens};

/// Where a flow stopped: its screen, the step and its error, what the screen held nearest to what
/// the step looked for, and the last run that passed it.
pub(super) fn stop_panel(
    index: usize,
    stop: &Stop,
    run: &RunViewState,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Panel {
    let name = run
        .name(&stop.flow_id)
        .map_or_else(|| stop.flow_id.to_string(), str::to_owned);
    let compare = stop.can_compare().then(|| compare_button(index, stop, cx));
    let screenshot = stop
        .screenshot
        .as_ref()
        .map(|shot| stop_screenshot(index, shot, theme, cx));
    Panel::titled(format!("Where It Stopped · {name}"))
        .flush()
        .trailing(
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .children(
                    stop.step
                        .as_ref()
                        .map(|step| div().code().child(step.to_string())),
                )
                .children(compare),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(Space::LG)
                .p(Space::LG)
                .children(screenshot)
                .child(stop_details(stop, theme)),
        )
}

/// Sets the stopped screen beside the last green one.
fn compare_button(index: usize, stop: &Stop, cx: &mut Context<ProjectWindow>) -> Button {
    let stop = stop.clone();
    Button::new(("compare", index), "Compare with Last Green")
        .kind(ButtonKind::Ghost)
        .icon(Icon::Columns2)
        .help("Show this screen beside the same step's in the last run that passed")
        .on_click(cx.listener(move |window, _, _, cx| {
            let (Some(session), Some(evidence)) = (&window.session, window.model.evidence_mut())
            else {
                return;
            };
            let compare = evidence
                .begin_compare(&stop, &session.run.state)
                .lens(evidence_lens);
            window.run(compare, cx).detach();
            cx.notify();
        }))
}

/// The screen it stopped on, which a click previews.
fn stop_screenshot(
    index: usize,
    shot: &EvidenceItem,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Stateful<Div> {
    let item = shot.clone();
    div()
        .id(("stop-screenshot", index))
        .flex_none()
        .cursor_pointer()
        .tooltip(Tooltip::text(format!(
            "{} {}",
            PlatformText::CURRENT.preview,
            shot.name()
        )))
        .on_click(cx.listener(move |window, _, _, cx| {
            if let Some(evidence) = window.model.evidence_mut() {
                evidence.reveal(&item);
                evidence.toggle_quick_look();
            }
            cx.notify();
        }))
        .child(evidence_image(&shot.file, |_| px(150.), theme))
}

/// The step, its error, the nearest elements and the last run that passed.
fn stop_details(stop: &Stop, theme: Theme) -> Div {
    let mut details = div().flex().flex_col().gap(Space::MD).flex_1().min_w_0();
    if let Some(definition) = &stop.definition {
        details = details.child(step_summary(definition, theme));
    }
    if let Some(error) = &stop.error {
        details = details.child(
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.fail())
                .child(SelectableText::new("stop-error", error.message.clone())),
        );
    }
    if !stop.nearest.is_empty() {
        details = details.child(nearest_elements(&stop.nearest, theme));
    }
    details.child(
        div()
            .text_style(TextStyle::Callout)
            .text_color(theme.ink_subtle())
            .child(match &stop.last_green {
                Some(green) => format!(
                    "Last passed {}",
                    relative(green.finished_at, SystemTime::now(), false)
                ),
                None => "No earlier run passed this flow, so there's nothing to compare with."
                    .to_owned(),
            }),
    )
}

/// The step as its flow file writes it: its intent, action, selector and detail.
fn step_summary(definition: &StepRow, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .child(
            div()
                .text_style(TextStyle::Headline)
                .text_color(theme.ink())
                .child(definition.intent.clone()),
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
                        .child(definition.action.clone()),
                )
                .children(
                    definition
                        .selector
                        .clone()
                        .map(|s| code_chip(s, false, theme)),
                )
                .children(definition.detail.clone().map(|d| code_chip(d, true, theme))),
        )
}

fn nearest_elements(nearest: &[Candidate], theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .child(
            div()
                .text_style(TextStyle::Caption)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.ink_subtle())
                .child("Nearest Elements"),
        )
        .children(nearest.iter().map(|candidate| {
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .px(Space::SM)
                .py(Space::XS)
                .rounded(Radius::CONTROL)
                .bg(theme.canvas())
                .child(
                    div()
                        .code()
                        .text_color(theme.ink())
                        .child(candidate.title.clone()),
                )
                .child(div().flex_1().min_w(Space::SM))
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .child(
                            candidate
                                .likenesses
                                .iter()
                                .map(|l| likeness_title(*l))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        ),
                )
        }))
}
