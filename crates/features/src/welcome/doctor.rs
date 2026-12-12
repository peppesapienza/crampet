//! This computer's health: the doctor's checks as they answer.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, SharedString, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ControlSize, PlatformText, SelectableText, Space, Spinner,
    StatusBadge, StatusDot, StatusTone, TextStyle, Theme, TypeStyled, panel_surface,
};
use crampet_engine::doctor::{Check, Item, Requirement, Status, Verdict};

use super::{WelcomeView, headline};

const DOCTOR_WIDTH: f32 = 400.;

impl WelcomeView {
    pub(super) fn doctor_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let doctor = &self.doctor;
        let mut header = div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(headline(PlatformText::CURRENT.this_computer, theme))
            .children(
                doctor
                    .report()
                    .map(|report| verdict(report.verdict(), report.has_warnings())),
            )
            .child(div().flex_1());
        if doctor.is_checking() {
            header = header.child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_muted())
                    .child(format!(
                        "{} of {}",
                        doctor.finished().len(),
                        Item::ALL.len()
                    )),
            );
        }
        header = header.child(
            Button::new("check-again", "Check Again")
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .icon(Icon::RotateCw)
                .disabled(doctor.is_checking())
                .on_click(cx.listener(|view, _, _, cx| {
                    let step = view.doctor.begin_recheck().lens(Self::doctor_lens);
                    view.doctor_task = view.run(step, cx);
                    cx.notify();
                })),
        );
        let rows = Item::ALL
            .iter()
            .map(|item| match doctor.finished().get(item) {
                Some(check) => doctor_row(check, theme).into_any_element(),
                None => pending_row(*item, theme).into_any_element(),
            });
        // The panel is as tall as the window leaves it, and its checks scroll in what's left.
        panel_surface(div(), &theme)
            .flex()
            .flex_col()
            .flex_none()
            .w(px(DOCTOR_WIDTH))
            .h_full()
            .p(Space::LG)
            .gap(Space::MD)
            .child(header)
            .child(
                div()
                    .id("doctor-checks")
                    .debug_selector(|| "doctor-checks".into())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .into_any_element()
    }
}

fn verdict(verdict: Verdict, has_warnings: bool) -> StatusBadge {
    match verdict {
        Verdict::NotReady => StatusBadge::new("Can't run flows", StatusTone::Fail),
        Verdict::ReadyForRuns => StatusBadge::new("Agents need fixes", StatusTone::Attention),
        Verdict::Ready if has_warnings => StatusBadge::new("Needs a look", StatusTone::Attention),
        Verdict::Ready => StatusBadge::new("Ready", StatusTone::Pass),
    }
}

pub fn status_tone(status: Status) -> StatusTone {
    match status {
        Status::Passed => StatusTone::Pass,
        Status::Warned => StatusTone::Attention,
        Status::Failed => StatusTone::Fail,
        Status::Skipped => StatusTone::Neutral,
    }
}

/// A check that hasn't answered yet, with what it looks at.
fn pending_row(item: Item, theme: Theme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(Space::MD)
        .py(Space::SM)
        .child(div().w(Space::LG).child(Spinner::new().small()))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(Space::XS)
                .child(div().text_color(theme.ink()).child(item.title()))
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink_muted())
                        .child(item.purpose()),
                ),
        )
}

fn doctor_row(check: &Check, theme: Theme) -> Div {
    let summary_color = if check.status == Status::Failed {
        theme.fail()
    } else {
        theme.ink_muted()
    };
    let id = |part: &str| SharedString::from(format!("doctor-{}-{part}", check.item.title()));
    div()
        .flex()
        .items_start()
        .gap(Space::MD)
        .py(Space::SM)
        .child(div().pt(Space::XS).child(StatusDot::new(
            SharedString::from(format!("doctor-{}", check.item.title())),
            status_tone(check.status),
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(Space::XS)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(div().text_color(theme.ink()).child(check.item.title()))
                        .when(check.item.requirement() == Requirement::Agents, |line| {
                            line.child(
                                div()
                                    .text_style(TextStyle::Caption)
                                    .text_color(theme.ink_subtle())
                                    .child("agents only"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(summary_color)
                        .child(SelectableText::new(id("summary"), check.summary.clone())),
                )
                .children(check.hint.clone().map(|hint| {
                    div()
                        .debug_selector(|| "doctor-hint".into())
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink())
                        .child(SelectableText::new(id("hint"), hint))
                })),
        )
}
