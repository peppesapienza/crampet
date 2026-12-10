//! `AgentFeedGallery.swift`: every agent feed component in one made-up session, to review them
//! in both themes apart from any screen.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, FontWeight, Window, div};

use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ColorToken, ControlSize, HairlineDivider, Icon,
    SelectableText, Space, StatusTone, TextStyle, TypeStyled,
};

use crate::feed::FeedItem;
use crate::{
    AgentIdentity, AgentMessage, Checklist, ChecklistItem, ChecklistState, ContextChip, Feed,
    FeedComposer, FeedMarker, ReviewCard, StatusChip, StopButton, Trace, TraceDetail,
    TraceDisclosure, TraceLine, TraceStatus, UserMessage, UserNote,
};

/// The gallery: `cx.new(|cx| AgentFeedGallery::new(window, cx))`.
#[derive(Debug)]
pub struct AgentFeedGallery {
    feed: Entity<Feed>,
}

impl AgentFeedGallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            FeedComposer::new("Reply to the Worker…", window, cx)
                .accessory(|_, _| "Or allow it above".into_any_element())
                .action(|_, _| ContextChip::new("sonnet · $0.02").into_any_element())
                .action(|_, _| {
                    Button::new("send", "Send")
                        .kind(ButtonKind::Secondary)
                        .size(ControlSize::Small)
                        .into_any_element()
                })
                .action(|_, _| StopButton::new("stop").into_any_element())
        });
        let feed = cx.new(|cx| {
            let mut feed = Feed::new().composer(composer);
            feed.set_items(items(), cx);
            feed
        });
        Self { feed }
    }

    pub fn feed(&self) -> &Entity<Feed> {
        &self.feed
    }
}

fn item(build: impl Fn() -> AnyElement + 'static) -> FeedItem {
    std::rc::Rc::new(move |_: &mut Window, _: &mut App| build())
}

fn items() -> Vec<FeedItem> {
    let planner = AgentIdentity::new("Planner", ColorToken::Iris);
    let worker = AgentIdentity::new("Worker", ColorToken::Glacier);
    vec![
        item(|| UserMessage::new("Open Settings and turn on dark mode").into_any_element()),
        item(move || {
            AgentMessage::new(planner.clone())
                .detail("opus")
                .child("Two steps. Which account should it sign in with?")
                .into_any_element()
        }),
        item(|| {
            UserNote::new("You answered “the test one” and approved the plan").into_any_element()
        }),
        item(|| {
            FeedMarker::new("Explore")
                .detail("00:12")
                .into_any_element()
        }),
        item(move || {
            AgentMessage::new(worker.clone())
                .detail("sonnet · turn 1")
                .child("I'm on Home. Settings is in the tab bar.")
                .child(trace())
                .into_any_element()
        }),
        item(|| {
            ReviewCard::new("The Worker needs your OK", Icon::ShieldCheck)
                .child("May I tap Delete Account?")
                .action(
                    Button::new("allow-once", "Allow Once")
                        .kind(ButtonKind::Primary)
                        .icon(Icon::ShieldCheck),
                )
                .into_any_element()
        }),
        item(|| {
            ReviewCard::new("Saved", Icon::CircleCheck)
                .tone(StatusTone::Pass)
                .child(div().code().child("settings/dark-mode.flow.yaml"))
                .into_any_element()
        }),
    ]
}

fn trace() -> Trace {
    Trace::new()
        .child(
            TraceDisclosure::new(
                "worked",
                TraceLine::new("worked-line", Icon::Wrench, "Worked for 9s")
                    .medium()
                    .detail("4 actions · 1 blocked"),
            )
            .child(TraceLine::new("read", Icon::Eye, "Read the screen").detail("14 elements"))
            .child(
                TraceLine::new("tap-settings", Icon::Pointer, "Tapped Settings")
                    .detail("#tab.settings"),
            )
            .child(
                TraceDisclosure::new(
                    "blocked",
                    TraceLine::new("blocked-line", Icon::Pointer, "Couldn't tap Delete Account")
                        .detail("needs your OK")
                        .status(TraceStatus::Failed),
                )
                .child(TraceDetail::new().child(SelectableText::new(
                    "blocked-output",
                    "CONFIRMATION_REQUIRED: “Delete Account” is dangerous.",
                ))),
            )
            .child(
                TraceLine::new("marked", Icon::CircleCheckFilled, "Marked a step done")
                    .detail("Open Settings")
                    .tint(ColorToken::Pass),
            ),
        )
        .child(
            TraceLine::new("dark-mode", Icon::Pointer, "Turning on dark mode")
                .status(TraceStatus::Running),
        )
        .child(TraceLine::new("review", Icon::Film, "Review the walk").status(TraceStatus::Pending))
        .child(
            TraceLine::new("skipped", Icon::TriangleAlert, "Skipped the review pass")
                .status(TraceStatus::Warning),
        )
}

impl Render for AgentFeedGallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let header = div()
            .flex()
            .items_center()
            .gap(Space::MD)
            .w_full()
            .px(Space::XL)
            .py(Space::SM)
            .child(
                div()
                    .text_style(TextStyle::Headline)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink())
                    .child("Open Settings"),
            )
            .child(div().flex_1())
            .child(StatusChip::new("Needs your OK", StatusTone::Attention))
            .child(ContextChip::new("sonnet · $0.02"));
        let plan = Checklist::new(
            "plan",
            "Plan",
            vec![
                vec![
                    ChecklistItem::new("Open Settings", ChecklistState::Done),
                    ChecklistItem::new("Turn on dark mode", ChecklistState::Current),
                ],
                vec![
                    ChecklistItem::new("Review", ChecklistState::Pending),
                    ChecklistItem::new("Save", ChecklistState::Pending),
                ],
            ],
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.canvas())
            .child(header)
            .child(HairlineDivider)
            .child(plan)
            .child(HairlineDivider)
            .child(div().flex_1().min_h_0().child(self.feed.clone()))
    }
}
