//! `LiveDeviceMirror.swift` and `DeviceFocusView.swift`: a session's device live (D62). It streams
//! only while it is on screen, so hiding the inspector or leaving the session stops the capture,
//! and not while another mirror shows the device.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Pixels, Task, div, px, size};

use std::sync::Arc;

use crampet_design_system::Icon;
use crampet_design_system::TypeStyled;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, DeviceMirror, DeviceMirrorStatus, InspectorSection,
    MirrorFrame, Space, TextStyle,
};
use crampet_primitives::SessionId;
use crampet_workspace::device::{DeviceMirrorModel, DeviceStreaming, MirrorPhase};

use super::ProjectWindow;
use crate::runtime::{self, drive};
use crampet_design_system::sheet;

/// Readable at the inspector's width (spike #134).
pub const INSPECTOR_SCALE: f64 = 0.33;
/// Sharp at the focus view's size where the inspector's 0.33 isn't (spike #134).
pub const FOCUS_SCALE: f64 = 0.5;
/// The inspector's column, less its padding.
const INSPECTOR_MIRROR_WIDTH: f32 = super::INSPECTOR_WIDTH - 32.;
/// The mirror is as tall as its screen: a phone in a narrow column would be taller than the
/// window.
const MAX_HEIGHT: f32 = 560.;

/// A mirror's model and the stream it runs.
pub struct Mirror {
    session: SessionId,
    streams: bool,
    pub model: DeviceMirrorModel,
    task: Task<()>,
}

impl std::fmt::Debug for Mirror {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mirror")
            .field("session", &self.session)
            .field("streams", &self.streams)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Mirror {
    /// Starts, keeps or stops the stream of the mirror in `slot` for `target` (a session, and
    /// whether it streams): `.task(id: StreamKey(session:, isStreaming:))`. The same session
    /// keeps its last frame. While `preloading`, it runs until the first frame, for the gallery.
    #[allow(clippy::too_many_arguments)]
    pub fn sync<V: 'static>(
        view: &mut V,
        slot: fn(&mut V) -> &mut Option<Mirror>,
        model: fn(&mut V) -> Option<&mut DeviceMirrorModel>,
        target: Option<(SessionId, bool)>,
        scale: f64,
        devices: &Arc<dyn DeviceStreaming>,
        preloading: bool,
        cx: &mut Context<V>,
    ) {
        let current = slot(view);
        let Some((session, streams)) = target else {
            if let Some(mirror) = current.take() {
                mirror.model.stopper().stop();
            }
            return;
        };
        if current
            .as_ref()
            .is_some_and(|m| m.session == session && m.streams == streams)
        {
            return;
        }
        let mut mirror = match current.take() {
            Some(mirror) if mirror.session == session => {
                // Stopped by the viewer: its last frame stays, and the old stream ends.
                mirror.model.stopper().stop();
                Mirror {
                    streams,
                    task: Task::ready(()),
                    ..mirror
                }
            }
            other => {
                if let Some(other) = other {
                    other.model.stopper().stop();
                }
                Mirror {
                    session,
                    streams,
                    model: DeviceMirrorModel::new(Arc::clone(devices)),
                    task: Task::ready(()),
                }
            }
        };
        let step = streams.then(|| mirror.model.begin_mirror(&session, scale).lens(model));
        *slot(view) = Some(mirror);
        let Some(step) = step else {
            return;
        };
        if preloading {
            // The stream goes on as long as the device does: the gallery shows its first frame.
            runtime::block_until(step, view, cx, move |view: &mut V| {
                slot(view).as_ref().is_none_or(|m| m.model.jpeg().is_some())
            });
            return;
        }
        let task = drive(step, cx);
        if let Some(mirror) = slot(view) {
            mirror.task = task;
        }
    }

    /// What the design system's mirror shows: the newest frame under a LIVE badge, or a still.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "points on a screen, far inside f32"
    )]
    pub fn view(&self, is_session_over: bool, width: Pixels) -> DeviceMirror {
        let model = &self.model;
        let status = if is_session_over {
            DeviceMirrorStatus::Ended
        } else {
            match model.phase() {
                MirrorPhase::Waiting => DeviceMirrorStatus::Waiting,
                MirrorPhase::Live => DeviceMirrorStatus::Live(model.frames_per_second()),
                MirrorPhase::Stopped => DeviceMirrorStatus::Stopped,
                MirrorPhase::Ended => DeviceMirrorStatus::Ended,
                MirrorPhase::Unavailable(error) => {
                    DeviceMirrorStatus::Unavailable(error.message.clone().into())
                }
            }
        };
        let pixel_size = model
            .pixel_size()
            .map(|s| size(s.width as f32, s.height as f32));
        let frame = model
            .jpeg()
            .zip(pixel_size)
            .map(|(jpeg, pixel_size)| MirrorFrame {
                jpeg: jpeg.to_vec(),
                pixel_size,
            });
        let mirror = DeviceMirror::new(frame, status, width);
        match pixel_size {
            Some(pixel_size) => mirror.pixel_size(pixel_size),
            None => mirror,
        }
    }
}

impl ProjectWindow {
    /// The inspector's Device section, with a way to enlarge it.
    pub(super) fn device_section(&self, session: SessionId, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let is_over = self.is_session_over(session);
        let enlarge = Button::new("enlarge", "Enlarge")
            .kind(ButtonKind::Ghost)
            .icon(Icon::Maximize2)
            .icon_only()
            .on_click(cx.listener(|window, _, _, cx| {
                window.is_focus_presented = true;
                cx.notify();
            }));
        let mirror = self.mirror.as_ref().map(|mirror| {
            mirror
                .view(is_over, px(INSPECTOR_MIRROR_WIDTH))
                .accessory(enlarge)
        });
        InspectorSection::new("Device")
            .child(
                div()
                    .max_h(px(MAX_HEIGHT))
                    .overflow_hidden()
                    .text_color(theme.ink_muted())
                    .children(mirror),
            )
            .into_any_element()
    }

    /// The device larger (D62): a sheet over the window, so the run goes on behind it. Closing it
    /// ends only this stream.
    pub(super) fn focus_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_focus_presented {
            return None;
        }
        let theme = cx.theme();
        let crampet_workspace::window::Route::Session(session) = self.model.route() else {
            return None;
        };
        let is_over = self.is_session_over(session);
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::MD)
            .w(px(420.))
            .p(Space::LG)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_style(TextStyle::Headline)
                            .child("Device"),
                    )
                    .child(
                        Button::new("focus-done", "Done")
                            .kind(ButtonKind::Secondary)
                            .on_click(cx.listener(|window, _, _, cx| {
                                window.is_focus_presented = false;
                                cx.notify();
                            })),
                    ),
            )
            .children(
                self.focus_mirror
                    .as_ref()
                    .map(|mirror| mirror.view(is_over, px(388.))),
            );
        Some(sheet("device-focus", content, theme))
    }
}
