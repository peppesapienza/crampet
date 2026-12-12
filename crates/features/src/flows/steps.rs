//! A flow's steps, as its file writes them.

use gpui::prelude::*;
use gpui::{Div, ElementId, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    HairlineDivider, SelectableText, SelectorGradeBadge, Space, StatusBadge, StatusTone, TextStyle,
    Theme, TypeStyled, help, selectable_code_chip,
};
use crampet_workspace::flows::StepRow;

use crate::presentation::grade_badge;

pub(super) fn step_list(steps: &[StepRow], theme: Theme) -> Div {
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
