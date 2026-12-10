//! `Checklist.swift`: the session's plan as a strip pinned above its feed (shadcn's Plan and
//! Queue): how far it got, and each step ticked off.

use gpui::prelude::*;
use gpui::{
    App, ElementId, FontWeight, Hsla, Pixels, SharedString, StrikethroughStyle, Window, div, px,
};

use crampet_design_system::{ActiveTheme, Space, Stroke, TextStyle, Theme, TypeStyled};

/// Where a step of the work stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChecklistState {
    Done,
    Current,
    Pending,
}

impl ChecklistState {
    pub const ALL: [Self; 3] = [Self::Done, Self::Current, Self::Pending];

    /// What a screen reader says of it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Done => "Done",
            Self::Current => "In progress",
            Self::Pending => "Not started",
        }
    }

    fn color(self, theme: Theme) -> Hsla {
        match self {
            Self::Done => theme.ink_subtle(),
            Self::Current => theme.ink(),
            Self::Pending => theme.ink_muted(),
        }
    }
}

/// A step of the work an agent session follows, as its checklist shows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChecklistItem {
    pub title: SharedString,
    pub state: ChecklistState,
}

impl ChecklistItem {
    pub fn new(title: impl Into<SharedString>, state: ChecklistState) -> Self {
        Self {
            title: title.into(),
            state,
        }
    }
}

/// How many of `sections`' items are done, of how many.
pub fn progress(sections: &[Vec<ChecklistItem>]) -> (usize, usize) {
    let items = sections.iter().flatten();
    let done = items
        .clone()
        .filter(|item| item.state == ChecklistState::Done)
        .count();
    (done, items.count())
}

const PROGRESS_WIDTH: Pixels = px(80.);
/// macOS's small linear `ProgressView`.
const PROGRESS_HEIGHT: Pixels = px(4.);
/// An SF Symbol at the callout size.
const ICON_SIZE: Pixels = px(12.);

/// The plan's strip. Sections, such as the plan's steps and the stages after them, are split by a
/// hairline. Before there are steps, it says where the plan is instead.
#[derive(Debug, IntoElement)]
pub struct Checklist {
    id: ElementId,
    title: SharedString,
    sections: Vec<Vec<ChecklistItem>>,
    status: Option<SharedString>,
}

impl Checklist {
    /// `id` keeps the steps' scroll position; it must be unique among siblings.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        sections: Vec<Vec<ChecklistItem>>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            sections,
            status: None,
        }
    }

    /// A plan still being drafted or reviewed: `Drafting…`.
    pub fn status(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        status: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            sections: Vec::new(),
            status: Some(status.into()),
        }
    }
}

impl RenderOnce for Checklist {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let strip = div()
            .flex()
            .items_center()
            .gap(Space::MD)
            .w_full()
            .px(Space::XL)
            .py(Space::SM)
            .bg(theme.surface())
            .text_style(TextStyle::Callout)
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink())
                    .child(self.title),
            );
        if let Some(status) = self.status {
            return strip.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.ink_muted())
                    .child(status),
            );
        }
        let (done, total) = progress(&self.sections);
        #[allow(clippy::cast_precision_loss, reason = "a plan's steps")]
        let fraction = done as f32 / total.max(1) as f32;
        let bar = div()
            .flex_none()
            .w(PROGRESS_WIDTH)
            .h(PROGRESS_HEIGHT)
            .rounded_full()
            .bg(theme.ink().opacity(0.1))
            .child(
                div()
                    .h_full()
                    .w(PROGRESS_WIDTH * fraction)
                    .rounded_full()
                    .bg(theme.pass()),
            );
        let mut steps = div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(Space::MD)
            .flex_1()
            .min_w_0()
            .overflow_x_scroll();
        for (index, section) in self.sections.into_iter().enumerate() {
            if index > 0 {
                steps = steps.child(
                    div()
                        .flex_none()
                        .w(Stroke::HAIRLINE)
                        .h(Space::MD)
                        .bg(theme.hairline_strong()),
                );
            }
            steps = steps.children(section.into_iter().map(|item| step(item, &theme)));
        }
        strip.child(bar).child(steps)
    }
}

fn step(item: ChecklistItem, theme: &Theme) -> impl IntoElement {
    let mut title = div()
        .whitespace_nowrap()
        .text_color(item.state.color(*theme))
        .child(item.title);
    match item.state {
        ChecklistState::Current => title = title.font_weight(FontWeight::MEDIUM),
        ChecklistState::Done => {
            Styled::text_style(&mut title).strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: Some(theme.hairline_strong()),
            });
        }
        ChecklistState::Pending => {}
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(Space::XS)
        .child(icon(item.state, theme))
        .child(title)
}

/// `checkmark.circle.fill`, `circle.inset.filled` and `circle`, drawn.
fn icon(state: ChecklistState, theme: &Theme) -> impl IntoElement {
    let circle = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(ICON_SIZE)
        .rounded_full();
    match state {
        ChecklistState::Done => circle
            .bg(theme.pass())
            .text_color(theme.canvas())
            .text_size(px(8.))
            .line_height(px(8.))
            .font_weight(FontWeight::BOLD)
            .child("✓"),
        ChecklistState::Current => circle
            .border(px(1.5))
            .border_color(theme.running())
            .child(div().size(px(5.)).rounded_full().bg(theme.running())),
        ChecklistState::Pending => circle.border(px(1.5)).border_color(theme.ink_subtle()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_counts_the_done_steps_of_every_section() {
        let sections = vec![
            vec![
                ChecklistItem::new("Open Settings", ChecklistState::Done),
                ChecklistItem::new("Turn on dark mode", ChecklistState::Current),
            ],
            vec![
                ChecklistItem::new("Review", ChecklistState::Pending),
                ChecklistItem::new("Save", ChecklistState::Done),
            ],
        ];

        assert_eq!(progress(&sections), (2, 4));
        assert_eq!(progress(&[]), (0, 0));
    }

    #[test]
    fn each_state_has_its_words() {
        let words: Vec<&str> = ChecklistState::ALL.iter().map(|s| s.words()).collect();
        assert_eq!(words, ["Done", "In progress", "Not started"]);
    }
}
