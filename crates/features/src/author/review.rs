//! `AuthorSynthesisReview.swift`: what the Synthesiser pass changed in the draft written from the
//! walk: each step it added, removed or changed, then the flow's text as a diff, for the person
//! to read before saving.

use gpui::prelude::*;
use gpui::{AnyElement, App, ElementId, FontWeight, Hsla, div, px};

use crampet_agent_feed::{Trace, TraceDisclosure, TraceLine, TraceStatus};
use crampet_design_system::{
    ActiveTheme, HairlineDivider, Icon, Radius, SelectableText, Space, TextStyle, TypeStyled,
};
use crampet_flows::{FlowDiff, Line};
use crampet_workspace::authoring::{Change, ChangeKind, SynthesisReview};

use super::presentation::counted;

fn id(name: String) -> ElementId {
    ElementId::Name(name.into())
}

/// The pass's changes as a trace; `is_dropped` once its draft failed verification and the
/// deterministic one took its place.
pub(crate) fn review(key: &str, review: &SynthesisReview, is_dropped: bool, cx: &App) -> Trace {
    let title = if review.is_empty() {
        "Kept the draft as it was"
    } else {
        "Polished the draft"
    };
    let mut line = TraceLine::new(id(format!("{key}-review")), Icon::WandSparkles, title);
    if let Some(tally) = tally(review).filter(|_| !review.is_empty()) {
        line = line.detail(tally);
    }
    let mut trace = Trace::new().child(line.selectable());
    if is_dropped {
        trace = trace.child(
            TraceLine::new(
                id(format!("{key}-dropped")),
                Icon::Undo2,
                "Its changes failed verification and were dropped",
            )
            .detail("the walk's draft is verified instead")
            .status(TraceStatus::Warning)
            .selectable(),
        );
    }
    if review.is_empty() {
        return trace;
    }
    let theme = cx.theme();
    let rows = review
        .flow_fields
        .iter()
        .map(|field| ChangeRow {
            sign: "~",
            tint: theme.attention(),
            id: None,
            title: format!("Changed the flow's {field}"),
            struck: false,
            detail: None,
        })
        .chain(
            review
                .changes
                .iter()
                .map(|change| ChangeRow::of(change, cx)),
        )
        .enumerate()
        .map(|(index, row)| row.draw(&format!("{key}-change-{index}"), cx));
    trace
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XXS)
                .pb(Space::XS)
                .children(rows),
        )
        .child(
            TraceDisclosure::new(
                id(format!("{key}-text")),
                TraceLine::new(
                    id(format!("{key}-text-line")),
                    Icon::FileSearch,
                    "The flow's text",
                )
                .detail(format!(
                    "{} changed",
                    counted(changed_lines(&review.diff), "line")
                )),
            )
            .child(diff_view(key, &review.diff, cx)),
        )
}

/// `2 steps changed · 1 check added`, then the flow's own fields: `name changed`; nothing when
/// only the text's layout differs.
fn tally(review: &SynthesisReview) -> Option<String> {
    let parts: Vec<String> = [
        (review.changed() > 0).then(|| format!("{} changed", counted(review.changed(), "step"))),
        (review.added() > 0).then(|| format!("{} added", counted(review.added(), "check"))),
        (review.removed() > 0).then(|| format!("{} removed", counted(review.removed(), "step"))),
    ]
    .into_iter()
    .flatten()
    .chain(
        review
            .flow_fields
            .iter()
            .map(|field| format!("{field} changed")),
    )
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// A line replaced counts once: per hunk, the larger of the lines removed and added.
fn changed_lines(diff: &FlowDiff) -> usize {
    diff.hunks
        .iter()
        .map(|hunk| {
            let removed = hunk
                .lines
                .iter()
                .filter(|l| matches!(l, Line::Removed(_)))
                .count();
            let added = hunk
                .lines
                .iter()
                .filter(|l| matches!(l, Line::Added(_)))
                .count();
            removed.max(added)
        })
        .sum()
}

/// One step the pass changed: a sign, its id, its intent and what changed.
struct ChangeRow {
    sign: &'static str,
    tint: Hsla,
    id: Option<String>,
    title: String,
    struck: bool,
    detail: Option<String>,
}

impl ChangeRow {
    fn of(change: &Change, cx: &App) -> Self {
        let theme = cx.theme();
        match &change.kind {
            ChangeKind::Added => Self {
                sign: "+",
                tint: theme.pass(),
                id: Some(change.id.clone()),
                title: change.intent.clone(),
                struck: false,
                detail: Some(format!("added · {}", change.action)),
            },
            ChangeKind::Removed => Self {
                sign: "−",
                tint: theme.fail(),
                id: Some(change.id.clone()),
                title: change.intent.clone(),
                struck: true,
                detail: Some(format!("removed · {}", change.action)),
            },
            ChangeKind::Changed { fields } => {
                // The intent shows as what it was; the other fields by their keys.
                let others = fields
                    .iter()
                    .filter(|field| *field != "intent")
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                let detail = match (&change.was, others.is_empty()) {
                    (Some(was), true) => format!("was “{was}”"),
                    (Some(was), false) => format!("was “{was}” · {others}"),
                    (None, _) => others,
                };
                Self {
                    sign: "~",
                    tint: theme.attention(),
                    id: Some(change.id.clone()),
                    title: change.intent.clone(),
                    struck: false,
                    detail: Some(detail),
                }
            }
        }
    }

    fn draw(self, key: &str, cx: &App) -> AnyElement {
        let text =
            |part: &str, text: String| SelectableText::new(id(format!("{key}-{part}")), text);
        let theme = cx.theme();
        let mut title = div()
            .min_w_0()
            .truncate()
            .text_color(theme.ink_muted())
            .child(text("title", self.title));
        if self.struck {
            title = title.line_through();
        }
        div()
            .flex()
            .items_baseline()
            .gap(Space::SM)
            .min_h(px(22.))
            .text_style(TextStyle::Callout)
            .child(
                div()
                    .w(Space::LG)
                    .flex_none()
                    .code()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.tint)
                    .child(self.sign),
            )
            .children(self.id.map(|id| {
                div()
                    .flex_none()
                    .code()
                    .text_color(theme.ink_subtle())
                    .child(text("id", id.clone()))
            }))
            .child(title)
            .children(self.detail.map(|detail| {
                div()
                    .flex_none()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_subtle())
                    .child(text("detail", detail))
            }))
            .into_any_element()
    }
}

/// A flow's text as a unified diff: removed lines red, added green, each hunk after a rule.
fn diff_view(key: &str, diff: &FlowDiff, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let mut lines: Vec<AnyElement> = Vec::new();
    for (index, hunk) in diff.hunks.iter().enumerate() {
        if index > 0 {
            lines.push(
                div()
                    .py(Space::XS)
                    .child(HairlineDivider)
                    .into_any_element(),
            );
        }
        for line in &hunk.lines {
            let (sign, text, tint) = match line {
                Line::Unchanged(text) => (" ", text, None),
                Line::Removed(text) => ("−", text, Some(theme.fail())),
                Line::Added(text) => ("+", text, Some(theme.pass())),
            };
            lines.push(
                div()
                    .flex()
                    .gap(Space::SM)
                    .px(Space::MD)
                    .w_full()
                    .when_some(tint, |row, tint| row.bg(tint.opacity(0.12)))
                    .child(
                        div()
                            .w(Space::SM)
                            .flex_none()
                            .text_color(tint.unwrap_or(theme.ink_subtle()))
                            .child(sign),
                    )
                    .child(
                        div()
                            .text_color(if tint.is_none() {
                                theme.ink_muted()
                            } else {
                                theme.ink()
                            })
                            .child(SelectableText::new(
                                // The lines drawn so far: a different number for each.
                                id(format!("{key}-line-{}", lines.len())),
                                if text.is_empty() {
                                    " ".to_owned()
                                } else {
                                    text.clone()
                                },
                            )),
                    )
                    .into_any_element(),
            );
        }
    }
    div()
        .mb(Space::XS)
        .py(Space::SM)
        .w_full()
        .code()
        .rounded(Radius::CONTROL)
        .bg(theme.raised())
        .children(lines)
        .into_any_element()
}
