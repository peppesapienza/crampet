//! A finished run's replay (#136, D62, D81): its frame track, a scrubber with its events marked,
//! the events, and the step at the playhead in the inspector (docs/09-macos-app.md, Replay).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;

use gpui::{
    AnyElement, Context, Div, Image, ImageFormat, SharedString, Task, Window, div, px, size,
};

use crampet_design_system::components::device_frame::aspect_ratio;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, DeviceFrame, HairlineDivider, Height, Icon, InspectorRow,
    InspectorSection, KeyHint, Panel, Radius, Scrubber, ScrubberMark, SelectableText, Space,
    Spinner, StatusBadge, StatusDot, StatusTone, Stroke, TextStyle, Theme, TypeStyled,
};
use crampet_engine::SessionFrame;
use crampet_engine::session_event::LogLevel;
use crampet_engine::session_event::SessionState;

use crampet_execution::{RunResultStatus, StepStatus};
use crampet_workspace::evidence::Mark;
use crampet_workspace::replay::{
    Marker, ReplayEvent, ReplayEventKind, ReplayModel, ReplayPhase, ReplayStep,
};
use crampet_workspace::window::SessionTab;

use super::evidence::{screen_size, wireframe};
use super::{
    INSPECTOR_WIDTH, NextEvent, PausePlayback, PlayFaster, PlaySlower, PreviousEvent,
    ProjectWindow, TogglePlayback,
};
use crate::presentation::{brief_ms, step_title};
use crate::sessions::report::failure_message;

/// The screen's width in the detail: a phone's glass beside the list.
const SCREEN_WIDTH: f32 = 220.;
/// A step's thumbnail in the list.
const THUMBNAIL_WIDTH: f32 = 16.;
/// How often the playhead moves while playing: the track is ~4 pictures a second.
const PLAY_PERIOD: Duration = Duration::from_millis(50);

impl ProjectWindow {
    /// The Replay tab's content, while it shows.
    pub(super) fn replay_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.model.session_tab != SessionTab::Replay || !self.can_replay() {
            return None;
        }
        if std::mem::take(&mut self.replay_focus_pending) {
            window.focus(&self.replay_focus, cx);
        }
        let theme = cx.theme();
        let mut images = std::mem::take(&mut self.replay_images);
        let replay = self.model.replay()?;
        let content = match replay.phase() {
            ReplayPhase::Idle | ReplayPhase::Loading => div()
                .h(px(80.))
                .child(Spinner::filling())
                .into_any_element(),
            ReplayPhase::Failed(error) => Panel::new()
                .flush()
                .child(failure_message(
                    "Can't Read the Session",
                    &error.message,
                    theme,
                ))
                .into_any_element(),
            ReplayPhase::Loaded if replay.timeline().is_empty() => div()
                .px(Space::LG)
                .py(Space::MD)
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .child("Nothing to replay: the session ended before its run started.")
                .into_any_element(),
            ReplayPhase::Loaded => div()
                .flex()
                .flex_col()
                .child(transport(replay, theme, cx))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(Space::LG)
                        .p(Space::LG)
                        .child(screen(replay, &mut images, theme))
                        .child(div().flex_1().min_w_0().child(event_list(
                            replay,
                            &mut images,
                            theme,
                            cx,
                        ))),
                )
                .into_any_element(),
        };
        self.replay_images = images;
        Some(
            div()
                .key_context("Replay")
                .track_focus(&self.replay_focus)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|window, _, gpui_window, cx| {
                        gpui_window.focus(&window.replay_focus, cx);
                    }),
                )
                .on_action(cx.listener(|w, _: &PreviousEvent, _, cx| {
                    w.replay_intent(ReplayModel::previous_event, cx);
                }))
                .on_action(cx.listener(|w, _: &NextEvent, _, cx| {
                    w.replay_intent(ReplayModel::next_event, cx);
                }))
                .on_action(cx.listener(|w, _: &TogglePlayback, _, cx| {
                    w.replay_intent(ReplayModel::toggle_playing, cx);
                }))
                .on_action(cx.listener(|w, _: &PlaySlower, _, cx| {
                    w.replay_intent(ReplayModel::slower, cx);
                }))
                .on_action(cx.listener(|w, _: &PausePlayback, _, cx| {
                    w.replay_intent(ReplayModel::pause, cx);
                }))
                .on_action(cx.listener(|w, _: &PlayFaster, _, cx| {
                    w.replay_intent(ReplayModel::faster, cx);
                }))
                .child(content)
                .into_any_element(),
        )
    }

    /// Whether the session on screen has ended, so it can be replayed.
    pub(crate) fn can_replay(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.run.state.phase().is_terminal())
    }

    fn replay_intent(&mut self, intent: impl FnOnce(&mut ReplayModel), cx: &mut Context<Self>) {
        if let Some(replay) = self.model.replay_mut() {
            intent(replay);
        }
        self.sync_replay(cx);
        cx.notify();
    }

    /// Reads the replay the first time its tab shows, the pictures near its playhead as it moves,
    /// and moves it while it plays. Another session's replay drops what this one's reads started.
    pub(super) fn sync_replay(&mut self, cx: &mut Context<Self>) {
        let shows = self.model.session_tab == SessionTab::Replay && self.can_replay();
        let session = self.model.replay().map(|replay| replay.session);
        if session != self.replay_key {
            self.replay_key = session;
            self.replay_task = Task::ready(());
            self.replay_clock = None;
            self.replay_images.clear();
        }
        let Some(replay) = self.model.replay_mut() else {
            return;
        };
        if !shows {
            replay.pause();
            self.replay_clock = None;
            return;
        }
        if *replay.phase() == ReplayPhase::Idle {
            let step = replay
                .begin_load()
                .lens(|window: &mut Self| window.model.replay_mut());
            self.replay_task = self.run(step, cx);
            return;
        }
        // Each read applies only while this session's replay is the window's.
        let pictures = replay.begin_pictures();
        let playing = replay.is_playing();
        let kept: Vec<PathBuf> = self
            .replay_images
            .keys()
            .filter(|file| replay.jpeg(file).is_none())
            .cloned()
            .collect();
        for file in kept {
            self.replay_images.remove(&file);
        }
        if !pictures.is_done() {
            let step = pictures.lens(|window: &mut Self| window.model.replay_mut());
            self.run(step, cx).detach();
        }
        if !playing {
            self.replay_clock = None;
        } else if self.replay_clock.is_none() && !self.preloading {
            self.replay_clock = Some(cx.spawn(async move |window, cx| {
                let mut last = Instant::now();
                loop {
                    cx.background_executor().timer(PLAY_PERIOD).await;
                    let now = Instant::now();
                    let playing = window.update(cx, |window, cx| {
                        cx.notify();
                        window.model.replay_mut().is_some_and(|replay| {
                            replay.advance(now - last);
                            replay.is_playing()
                        })
                    });
                    last = now;
                    if !matches!(playing, Ok(true)) {
                        return;
                    }
                }
            }));
        }
    }

    /// The inspector's section on the Replay tab: the step at the playhead and its snapshot.
    pub(super) fn replay_inspector(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.model.session_tab != SessionTab::Replay || !self.can_replay() {
            return None;
        }
        let theme = cx.theme();
        let replay = self.model.replay()?;
        if *replay.phase() != ReplayPhase::Loaded {
            return None;
        }
        let mut section = InspectorSection::new("Step");
        let Some((event, step)) = replay
            .current_step()
            .and_then(|event| Some((event, event.step()?)))
        else {
            return Some(
                section
                    .child(
                        div()
                            .text_color(theme.ink_subtle())
                            .child("Play, or choose a step, to see its evidence."),
                    )
                    .into_any_element(),
            );
        };
        let flow = replay
            .run()
            .name(&step.flow_id)
            .map_or_else(|| step.flow_id.to_string(), str::to_owned);
        section = section.child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XXS)
                .child(div().text_color(theme.ink()).child(step.intent.clone()))
                .child(
                    div()
                        .code()
                        .text_color(theme.ink_subtle())
                        .child(format!("{flow} · {}", step_title(&step.path))),
                ),
        );
        let (title, tone) = step_status(step);
        section = section
            .child(InspectorRow::new("Result", StatusBadge::new(title, tone)))
            .child(InspectorRow::new(
                "At",
                div().code().child(timecode(event.at)),
            ));
        if let Some(result) = &step.result {
            section = section.child(InspectorRow::new(
                "Took",
                div().code().child(brief_ms(result.duration_ms)),
            ));
            if !result.warnings.is_empty() {
                section = section.child(InspectorRow::new(
                    "Warnings",
                    div()
                        .text_color(theme.attention())
                        .child(result.warnings.len().to_string()),
                ));
            }
            if let Some(error) = &result.error {
                section = section.child(
                    div()
                        .text_color(theme.fail())
                        .child(SelectableText::new("replay-error", error.message.clone())),
                );
            }
        }
        section = section.children(snapshot_evidence(replay, step, theme));
        Some(section.into_any_element())
    }
}

/// The step's snapshot in the inspector, with the element it matched or nearly did.
fn snapshot_evidence(replay: &ReplayModel, step: &ReplayStep, theme: Theme) -> Vec<AnyElement> {
    let Some(snapshot) = replay.snapshot(&step.flow_id, &step.path) else {
        return vec![
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme.ink_subtle())
                .child("This step left no snapshot.")
                .into_any_element(),
        ];
    };
    let ratio = aspect_ratio(Some(screen_size(snapshot)));
    let mut rows = vec![
        div()
            .text_style(TextStyle::Caption)
            .text_color(theme.ink_subtle())
            .child(if replay.timeline().has_frames() {
                "The screen the step left, from its snapshot: exact, where a frame is only near \
                 its moment."
            } else {
                "The screen the step left, from its snapshot."
            })
            .into_any_element(),
        div()
            .flex()
            .justify_center()
            .child(wireframe(snapshot, fitted_width(ratio)))
            .into_any_element(),
    ];
    if let Some(marked) = snapshot.elements.iter().find(|e| e.mark.is_some()) {
        rows.push(
            InspectorRow::new(
                if marked.mark == Some(Mark::Matched) {
                    "Matched"
                } else {
                    "Nearest"
                },
                div().code().child(marked.title.clone()),
            )
            .into_any_element(),
        );
    }
    rows
}

/// The width at which a screen of `ratio` fits the inspector.
fn fitted_width(ratio: f32) -> gpui::Pixels {
    px((INSPECTOR_WIDTH - 32.).min(420. * ratio))
}

/// `0:04.6`: a moment of the replay, to the tenth of a second.
fn timecode(at: Duration) -> String {
    let tenths = at.as_millis() / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

fn marker_tone(marker: Marker) -> StatusTone {
    match marker {
        Marker::Flow => StatusTone::Neutral,
        Marker::Step => StatusTone::Pass,
        Marker::Warning => StatusTone::Attention,
        Marker::Failure => StatusTone::Fail,
    }
}

fn step_status(step: &ReplayStep) -> (&'static str, StatusTone) {
    match step.result.as_ref().map(|r| r.status) {
        None => ("Stopped", StatusTone::Fail),
        Some(StepStatus::Passed) => ("Passed", StatusTone::Pass),
        Some(StepStatus::Failed) => ("Failed", StatusTone::Fail),
        Some(StepStatus::Skipped) => ("Skipped", StatusTone::Neutral),
    }
}

/// What the list says an event is: its title, and what follows it on the right.
fn event_title(event: &ReplayEvent, replay: &ReplayModel) -> (String, Option<String>) {
    let name = |flow: &crampet_primitives::FlowId| {
        replay
            .run()
            .name(flow)
            .map_or_else(|| flow.to_string(), str::to_owned)
    };
    match &event.kind {
        ReplayEventKind::FlowStarted { flow_id } => (format!("Started {}", name(flow_id)), None),
        ReplayEventKind::Step(step) => (
            step.intent.clone(),
            Some(match &step.result {
                Some(result) => format!(
                    "{} · {}",
                    step_title(&step.path),
                    brief_ms(result.duration_ms)
                ),
                None => format!("{} · stopped", step_title(&step.path)),
            }),
        ),
        ReplayEventKind::FlowFinished { result } => (
            match (result.status, &result.stopped_at) {
                (RunResultStatus::Passed, _) => format!("{} passed", name(&result.flow_id)),
                (RunResultStatus::Flaky, _) => format!("{} was flaky", name(&result.flow_id)),
                (_, Some(path)) => {
                    format!("{} failed at {}", name(&result.flow_id), step_title(path))
                }
                _ => format!("{} failed", name(&result.flow_id)),
            },
            Some(brief_ms(result.duration_ms)),
        ),
        ReplayEventKind::Log { level, message } => (
            message.clone(),
            Some(
                if *level == LogLevel::Error {
                    "error"
                } else {
                    "warning"
                }
                .to_owned(),
            ),
        ),
        ReplayEventKind::Ended { state, .. } => (
            match state {
                SessionState::Completed => "Session completed",
                SessionState::Cancelled => "Session cancelled",
                SessionState::Abandoned => "Session abandoned",
                _ => "Session ended with an error",
            }
            .to_owned(),
            None,
        ),
    }
}

/// Play and pause, the time, the scrubber and the speed.
fn transport(replay: &ReplayModel, theme: Theme, cx: &mut Context<ProjectWindow>) -> Div {
    let duration = replay.timeline().duration();
    let share = |at: Duration| {
        if duration.is_zero() {
            0.
        } else {
            #[expect(clippy::cast_possible_truncation, reason = "a share of the timeline")]
            let share = (at.as_secs_f64() / duration.as_secs_f64()) as f32;
            share
        }
    };
    let marks = replay
        .timeline()
        .events()
        .iter()
        .map(|event| {
            let marker = event.marker();
            ScrubberMark {
                at: share(event.at),
                tone: marker_tone(marker),
                is_major: !matches!(event.kind, ReplayEventKind::Step(_)),
            }
        })
        .collect();
    let speed = replay.speed();
    let view = cx.entity().downgrade();
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .min_h(Height::BAR)
        .px(Space::LG)
        .py(Space::XS)
        .border_b(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .child(
            Button::new(
                "replay-play",
                if replay.is_playing() { "Pause" } else { "Play" },
            )
            .kind(ButtonKind::Ghost)
            .icon(if replay.is_playing() {
                Icon::PauseFilled
            } else {
                Icon::PlayFilled
            })
            .icon_only()
            .help("Play or pause (Space); J, K and L slow down, pause and speed up")
            .on_click(cx.listener(|window, _, _, cx| {
                window.replay_intent(ReplayModel::toggle_playing, cx);
            })),
        )
        .child(
            div()
                .flex_none()
                .code_style(TextStyle::Caption)
                .text_color(theme.ink_subtle())
                .child(format!(
                    "{} / {}",
                    timecode(replay.position()),
                    timecode(duration)
                )),
        )
        .child(div().flex_1().min_w_0().child(
            Scrubber::new("replay-scrubber", share(replay.position()), marks).on_seek(
                move |fraction, _, cx| {
                    let at = duration.mul_f32(fraction);
                    let _ = view.update(cx, |window, cx| {
                        window.replay_intent(|replay| replay.seek(at), cx);
                    });
                },
            ),
        ))
        .child(
            div()
                .flex_none()
                .code_style(TextStyle::Caption)
                .text_color(if (speed - 1.).abs() < f64::EPSILON {
                    theme.ink_subtle()
                } else {
                    theme.ink()
                })
                .child(format!("{speed}×")),
        )
        .child(KeyHint::new("← →"))
}

/// The replay's pictures as GPUI images, by file.
type Images = HashMap<PathBuf, Arc<Image>>;

/// `frame`'s image, made from its JPEG the first time it draws: GPUI hashes an image's bytes
/// each time one is made, which 20 redraws a second can't afford.
fn image(images: &mut Images, frame: &SessionFrame, jpeg: &[u8]) -> Arc<Image> {
    images
        .entry(frame.file.clone())
        .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Jpeg, jpeg.to_vec())))
        .clone()
}

/// The screen at the playhead: the track's picture in the glass, or the step's snapshot drawn.
fn screen(replay: &ReplayModel, images: &mut Images, theme: Theme) -> Div {
    let column = div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(Space::SM)
        .w(px(SCREEN_WIDTH));
    let caption = |text: String| {
        div()
            .text_style(TextStyle::Caption)
            .text_color(theme.ink_subtle())
            .text_center()
            .child(text)
    };
    if replay.timeline().has_frames() {
        let Some((frame, jpeg)) = replay.frame() else {
            return column;
        };
        #[expect(clippy::cast_precision_loss, reason = "a picture's pixels")]
        let pixels = size(frame.width as f32, frame.height as f32);
        let picture = match jpeg.map(|jpeg| image(images, frame, jpeg)) {
            Some(image) => DeviceFrame::of(image, pixels, px(SCREEN_WIDTH)).into_any_element(),
            None => div()
                .w(px(SCREEN_WIDTH))
                .h(px(SCREEN_WIDTH / aspect_ratio(Some(pixels))))
                .rounded(Radius::PANEL)
                .bg(theme.raised())
                .child(Spinner::filling())
                .into_any_element(),
        };
        let mut column = column.child(picture);
        if let Some(failure) = &replay.frames_failure {
            column = column.child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.fail())
                    .child(failure.clone()),
            );
        }
        return column;
    }
    let step = replay.current_step().and_then(ReplayEvent::step);
    match step.and_then(|step| Some((step, replay.snapshot(&step.flow_id, &step.path)?))) {
        Some((step, snapshot)) => {
            column
                .child(wireframe(snapshot, px(SCREEN_WIDTH)))
                .child(caption(format!(
                    "No frame track: {}'s snapshot",
                    step_title(&step.path)
                )))
        }
        None => column.child(
            div()
                .w(px(SCREEN_WIDTH))
                .h(px(SCREEN_WIDTH / aspect_ratio(None)))
                .flex()
                .flex_col()
                .justify_center()
                .p(Space::LG)
                .rounded(Radius::PANEL)
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline_strong())
                .child(caption(
                    "No frame track: each step's snapshot shows here as the playhead reaches it."
                        .to_owned(),
                )),
        ),
    }
}

/// The run's events in order; the one at the playhead raised, a click seeks to one.
fn event_list(
    replay: &ReplayModel,
    images: &mut Images,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Panel {
    let cursor = replay.cursor();
    let mut panel = Panel::new().flush();
    for (index, event) in replay.timeline().events().iter().enumerate() {
        if index > 0 {
            panel = panel.child(HairlineDivider);
        }
        let (title, detail) = event_title(event, replay);
        let thumbnail = replay.timeline().thumbnail(event).and_then(|frame| {
            #[expect(clippy::cast_precision_loss, reason = "a picture's pixels")]
            let pixels = size(frame.width as f32, frame.height as f32);
            let image = image(images, frame, replay.picture(frame)?);
            Some(DeviceFrame::of(image, pixels, px(THUMBNAIL_WIDTH)))
        });
        let selected = cursor == Some(index);
        panel = panel.child(
            div()
                .id(("replay-event", index))
                .flex()
                .items_center()
                .gap(Space::SM)
                .min_h(Height::ROW)
                .px(Space::MD)
                .py(Space::XS)
                .cursor_pointer()
                .when(selected, |row| row.bg(theme.raised()))
                .hover(|row| row.bg(theme.raised()))
                .on_click(cx.listener(move |window, _, _, cx| {
                    window.replay_intent(|replay| replay.select(index), cx);
                }))
                .child(
                    div()
                        .flex_none()
                        .w(px(48.))
                        .code_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .child(timecode(event.at)),
                )
                .child(StatusDot::new(
                    ("replay-dot", index),
                    marker_tone(event.marker()),
                ))
                .children(thumbnail)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(if event.step().is_some() {
                            theme.ink()
                        } else {
                            theme.ink_muted()
                        })
                        .child(SharedString::from(title)),
                )
                .children(detail.map(|detail| {
                    div()
                        .flex_none()
                        .code_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .child(detail)
                })),
        );
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timecode_is_minutes_seconds_and_tenths() {
        // When / Then durations read as a player's
        assert_eq!(timecode(Duration::ZERO), "0:00.0");
        assert_eq!(timecode(Duration::from_millis(4646)), "0:04.6");
        assert_eq!(timecode(Duration::from_millis(83_250)), "1:23.2");
    }
}
