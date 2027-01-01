//! A heal's page: what broke, the triage, the repair as a diff with its checks, the screen before
//! and after, the runs that verified it, and Accept or Reject while nobody has decided.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div, px};

use crampet_design_system::components::device_frame::DEFAULT_ASPECT_RATIO;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, Icon, InspectorRow, Page, PageHeader, Panel, Space, Spinner,
    StatusBadge, Stroke, TextStyle, Theme, TypeStyled,
};
use crampet_engine::{HealDetail, ProposalStatus};
use crampet_execution::RunResultStatus;
use crampet_workspace::heals::{HealPage, Picture, Pictures, RepairView};
use crampet_workspace::window::Route;

use super::notice;
use super::presentation::{class_title, no_repair_reason, outcome, outcome_title, outcome_tone};
use crate::author::presentation::dollars;
use crate::author::review::diff_view;
use crate::controls::footnote;
use crate::presentation::{age, brief_ms, route_title};
use crate::window::ProjectWindow;
use crate::window::evidence_image;
use crate::window::toolbar::back_link;

/// A before or after picture's width, and a step's.
const COMPARED: f32 = 200.;
const STEP: f32 = 96.;

impl ProjectWindow {
    pub(super) fn heal_page(&mut self, now: SystemTime, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(page) = self.model.heals.page() else {
            return div().into_any_element();
        };
        let back = back_link(
            "crumb-heals",
            route_title(Route::HealInbox),
            "Back to the inbox",
            theme,
            cx.listener(|window, _, _, cx| {
                window.model.heals.show(None);
                cx.notify();
            }),
        );
        let detail = match &page.detail {
            None => return Spinner::filling().into_any_element(),
            Some(Err(error)) => {
                let header = PageHeader::new("Heal", "").leading(back);
                return Page::new("heal")
                    .readable()
                    .header(header)
                    .child(notice(
                        format!("Can't read this heal: {}", error.message),
                        theme,
                    ))
                    .into_any_element();
            }
            Some(Ok(detail)) => detail,
        };
        let shown = outcome(&detail.summary);
        let step = page
            .state
            .cause
            .as_ref()
            .map(|cause| format!(" · step {} of {}", cause.step, cause.flow));
        let subtitle = format!(
            "Started {}{}",
            age(detail.summary.started_at, now),
            step.unwrap_or_default()
        );
        let mut header = PageHeader::new(detail.summary.flow.to_string(), subtitle)
            .leading(back)
            .action(StatusBadge::new(outcome_title(shown), outcome_tone(shown)));
        for action in self.decisions(page, detail, cx) {
            header = header.action(action);
        }
        let mut content = Page::new("heal").readable().header(header);
        content = content.children(page_notices(page, detail, theme));
        content = content.child(facts(page, detail));
        if detail.proposal.is_none() && page.state.is_over() {
            content = content.child(no_repair(page, theme));
        }
        content = content.children(triage(page, detail, theme));
        if let Some(proposal) = &detail.proposal {
            for (index, repair) in RepairView::of(proposal).iter().enumerate() {
                content = content.child(repair_panel(index, repair, theme, cx));
            }
        }
        let pictures = page.pictures();
        content
            .children(before_and_after(&pictures, theme))
            .children(runs(page, &pictures, theme))
            .into_any_element()
    }

    /// Accept and Reject, while nobody has decided about the proposal; Cancel while a heal this
    /// window started works.
    fn decisions(
        &self,
        page: &HealPage,
        detail: &HealDetail,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let id = page.id;
        if self.model.can_cancel() {
            return vec![
                Button::new("heal-cancel", "Cancel")
                    .kind(ButtonKind::Secondary)
                    .on_click(cx.listener(|window, _, _, cx| window.cancel_run(cx)))
                    .into_any_element(),
            ];
        }
        let Some(status @ (ProposalStatus::Pending | ProposalStatus::Superseded)) =
            detail.summary.proposal
        else {
            return Vec::new();
        };
        let is_deciding = self.model.heals.is_deciding();
        let reject = Button::new("heal-reject", "Reject")
            .kind(ButtonKind::Secondary)
            .disabled(is_deciding)
            .on_click(cx.listener(move |window, _, _, cx| {
                window.perform(|model| model.heals_step(|heals| heals.begin_reject(id)), cx);
            }));
        let accept = Button::new("heal-accept", "Accept")
            .kind(ButtonKind::Primary)
            .icon(Icon::Check)
            .disabled(is_deciding || status == ProposalStatus::Superseded)
            .on_click(cx.listener(move |window, _, _, cx| {
                window.perform(|model| model.begin_accept_heal(id), cx);
            }));
        vec![reject.into_any_element(), accept.into_any_element()]
    }
}

fn page_notices(page: &HealPage, detail: &HealDetail, theme: Theme) -> Vec<Div> {
    let superseded = (detail.summary.proposal == Some(ProposalStatus::Superseded)).then(|| {
        "A flow this repairs has changed since, so it can't be accepted. Run the flow again, \
         then heal that run."
            .to_owned()
    });
    let follow = page
        .follow_failure
        .as_ref()
        .map(|error| format!("Can't follow this heal's log: {}", error.message));
    [superseded, follow]
        .into_iter()
        .flatten()
        .map(|text| notice(text, theme))
        .collect()
}

fn facts(page: &HealPage, detail: &HealDetail) -> Panel {
    let mut panel = Panel::new().child(InspectorRow::new("Cost", dollars(detail.summary.cost_usd)));
    if let Some(runs) = page.state.verified_runs {
        panel = panel.child(InspectorRow::new(
            "Verification",
            format!("{runs} runs in a row passed"),
        ));
    } else if detail
        .proposal
        .as_ref()
        .is_some_and(|proposal| proposal.verification_runs == 0)
    {
        panel = panel.child(InspectorRow::new(
            "Verification",
            "No runs needed: the flow passed with this selector",
        ));
    }
    if let Some(cause) = &page.state.cause
        && !cause.also_failing.is_empty()
    {
        let flows: Vec<String> = cause.also_failing.iter().map(ToString::to_string).collect();
        panel = panel.child(InspectorRow::new("Also failing", flows.join(", ")));
    }
    panel.child(InspectorRow::new("Run", detail.summary.run.to_string()))
}

fn no_repair(page: &HealPage, theme: Theme) -> Panel {
    Panel::titled("Why there's no repair").child(body(
        no_repair_reason(&page.state)
            .into_iter()
            .map(|line| div().text_color(theme.ink()).child(line)),
    ))
}

/// A titled panel's padded content.
fn body(children: impl IntoIterator<Item = Div>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::SM)
        .p(Space::MD)
        .children(children)
}

/// The proposal's triage, else the session's: a heal without a repair has one too.
fn triage(page: &HealPage, detail: &HealDetail, theme: Theme) -> Option<Panel> {
    let proposed = detail.proposal.as_ref().and_then(|p| p.triage.as_ref());
    let (class, confidence, rationale) = if let Some(triage) = proposed {
        (
            triage.class().into(),
            triage.confidence(),
            triage.rationale().to_owned(),
        )
    } else {
        let triage = page.state.triage.as_ref()?;
        (triage.class, triage.confidence, triage.rationale.clone())
    };
    Some(
        Panel::titled("Triage")
            .trailing(format!(
                "{} · {:.0}% sure",
                class_title(class),
                confidence * 100.
            ))
            .child(body([div().text_color(theme.ink()).child(rationale)])),
    )
}

fn repair_panel(
    index: usize,
    repair: &RepairView,
    theme: Theme,
    cx: &Context<ProjectWindow>,
) -> Panel {
    let operations = match repair.operations {
        1 => "1 operation".to_owned(),
        count => format!("{count} operations"),
    };
    let checks = [
        "Locked steps and assertions are unchanged".to_owned(),
        "No step is removed or reordered".to_owned(),
        format!("Changes only: {}", repair.changes.join(", ")),
    ];
    let checks = checks.into_iter().map(|check| {
        div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(Icon::Check.image().size(px(12.)).color(theme.pass()))
            .child(div().text_color(theme.ink_muted()).child(check))
    });
    Panel::titled(format!("Patch to {}", repair.flow))
        .trailing(operations)
        .child(
            body([div().text_color(theme.ink()).child(repair.reason.clone())])
                .children(checks)
                .child(diff_view(&format!("heal-diff-{index}"), &repair.diff, cx)),
        )
}

/// A heal that got no further than one of the two is titled for the one it has.
fn before_and_after(pictures: &Pictures, theme: Theme) -> Option<Panel> {
    let (title, shown) = match (&pictures.before, &pictures.after) {
        (Some(before), Some(after)) => (
            "Before and after",
            vec![
                ("Before: where it stopped", before),
                ("After: the repaired step", after),
            ],
        ),
        (Some(before), None) => ("Where it stopped", vec![("The last screen", before)]),
        (None, Some(after)) => ("The repaired step", vec![("The last run", after)]),
        (None, None) => return None,
    };
    let shown = shown
        .into_iter()
        .map(|(caption, picture)| captioned(caption, picture, COMPARED, theme));
    Some(
        Panel::titled(title).child(
            div()
                .flex()
                .flex_wrap()
                .gap(Space::XL)
                .p(Space::MD)
                .children(shown),
        ),
    )
}

/// A picture over its caption; one that's gone says so in its place.
fn captioned(caption: &str, picture: &Picture, width: f32, theme: Theme) -> Div {
    let image = match &picture.file {
        Some(file) if file.is_file() => evidence_image(file, |_| px(width), theme),
        _ => div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(width))
            .h(px(width / DEFAULT_ASPECT_RATIO))
            .p(Space::SM)
            .border(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .text_style(TextStyle::Caption)
            .text_color(theme.ink_subtle())
            .text_center()
            .child("Picture gone"),
    };
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .child(image)
        .child(footnote(caption.to_owned(), theme))
}

/// Each run of the failed flow, and the pictures of the last verification run's steps.
fn runs(page: &HealPage, pictures: &Pictures, theme: Theme) -> Option<Panel> {
    if page.state.runs.is_empty() {
        return None;
    }
    let rows = page.state.runs.iter().map(|run| {
        let passed = run.result.status == RunResultStatus::Passed;
        let kind = if run.attempt == 1 {
            "Reproduction"
        } else {
            "Verification"
        };
        div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(
                if passed { Icon::Check } else { Icon::X }
                    .image()
                    .size(px(12.))
                    .color(if passed { theme.pass() } else { theme.fail() }),
            )
            .child(div().flex_1().text_color(theme.ink()).child(format!(
                "{kind} · run {} · {}",
                run.attempt,
                if passed { "passed" } else { "failed" }
            )))
            .child(
                div()
                    .code()
                    .text_color(theme.ink_subtle())
                    .child(brief_ms(run.result.duration_ms)),
            )
    });
    let mut content = body(rows);
    if !pictures.steps.is_empty() {
        content = content
            .child(
                div().flex().flex_wrap().gap(Space::MD).children(
                    pictures
                        .steps
                        .iter()
                        .map(|picture| captioned(&picture.step, picture, STEP, theme)),
                ),
            )
            .child(footnote(
                "A heal records no screen video: these are the last run's steps.",
                theme,
            ));
    }
    Some(Panel::titled("Runs").child(content))
}
