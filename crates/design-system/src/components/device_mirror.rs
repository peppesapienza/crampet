//! `DeviceMirror.swift`: the device live (D62), the newest frame in a [`DeviceFrame`] under a LIVE
//! badge, or a still stand-in for the screen while there is none. View-only: the model that
//! streams the frames is Workspace's; this takes plain values.

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, Pixels, SharedString, Size, Window, div, px};

use crate::components::device_frame::{self, DeviceFrame};
use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};
use crate::{ActiveTheme, StatusBadge, StatusDot, StatusTone, Tooltip};

/// What the mirror shows about its stream.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceMirrorStatus {
    /// Before the first frame: the session is building or booting.
    Waiting,
    /// Frames are arriving, at this many a second once it's known.
    Live(Option<f64>),
    /// Streaming stopped by the viewer; the last frame stays.
    Stopped,
    /// The session ended with its device.
    Ended,
    Unavailable(SharedString),
}

impl DeviceMirrorStatus {
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Live(_))
    }

    /// What a still screen says about itself.
    pub fn caption(&self) -> Option<&'static str> {
        match self {
            Self::Waiting => Some("Waiting for device"),
            Self::Live(_) => None,
            Self::Stopped => Some("Paused"),
            Self::Ended => Some("Session ended"),
            Self::Unavailable(_) => Some("No live device"),
        }
    }

    /// The LIVE badge's help.
    pub fn frame_rate_help(&self) -> Option<String> {
        match self {
            Self::Live(Some(rate)) => Some(format!("{rate:.1} frames a second")),
            Self::Live(None) => Some("Measuring the frame rate".into()),
            _ => None,
        }
    }
}

const STATUS_ROW_HEIGHT: Pixels = px(20.);
/// A frame that isn't live recedes.
const STILL_OPACITY: f32 = 0.55;

/// A frame: its JPEG and its size in pixels.
#[derive(Debug, Clone)]
pub struct MirrorFrame {
    pub jpeg: Vec<u8>,
    pub pixel_size: Size<f32>,
}

#[derive(IntoElement)]
pub struct DeviceMirror {
    frame: Option<MirrorFrame>,
    /// The screen's size while there's no frame, for the placeholder's shape.
    pixel_size: Option<Size<f32>>,
    status: DeviceMirrorStatus,
    width: Pixels,
    accessory: Option<AnyElement>,
}

impl std::fmt::Debug for DeviceMirror {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceMirror")
            .field("status", &self.status)
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

impl DeviceMirror {
    /// `width` is the screen's: see [`DeviceFrame`].
    pub fn new(frame: Option<MirrorFrame>, status: DeviceMirrorStatus, width: Pixels) -> Self {
        Self {
            pixel_size: frame.as_ref().map(|frame| frame.pixel_size),
            frame,
            status,
            width,
            accessory: None,
        }
    }

    #[must_use]
    pub fn pixel_size(mut self, pixel_size: Size<f32>) -> Self {
        self.pixel_size = Some(pixel_size);
        self
    }

    /// On the status row's trailing edge, e.g. a button to enlarge.
    #[must_use]
    pub fn accessory(mut self, accessory: impl IntoElement) -> Self {
        self.accessory = Some(accessory.into_any_element());
        self
    }
}

impl RenderOnce for DeviceMirror {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let has_frame = self.frame.is_some();
        // A session that's over won't draw a screen: a line says so, not an empty phone.
        if !has_frame && self.status == DeviceMirrorStatus::Ended {
            return div()
                .w_full()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .children(self.status.caption())
                .into_any_element();
        }
        // Above the screen, not on it: a badge over the picture would cover its status bar.
        let status_row = div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .h(STATUS_ROW_HEIGHT)
            .w(self.width)
            .map(|row| match (&self.status, self.status.caption()) {
                (DeviceMirrorStatus::Live(_), _) => row.child(
                    div()
                        .id("live-badge")
                        .rounded(Radius::BADGE)
                        .bg(theme.sidebar())
                        .when_some(self.status.frame_rate_help(), |badge, help| {
                            badge.tooltip(Tooltip::text(help))
                        })
                        .child(StatusBadge::new("LIVE", StatusTone::Fail)),
                ),
                (_, Some(caption)) if has_frame => row.child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_muted())
                        .child(caption),
                ),
                _ => row,
            })
            .child(div().flex_1())
            .children(self.accessory);
        let screen = match self.frame {
            Some(frame) => div()
                .when(!self.status.is_live(), |screen| {
                    screen.opacity(STILL_OPACITY)
                })
                .child(DeviceFrame::new(frame.jpeg, frame.pixel_size, self.width))
                .into_any_element(),
            None => placeholder(&self.status, self.pixel_size, self.width, cx).into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(Space::SM)
            .child(status_row)
            .child(screen)
            .into_any_element()
    }
}

/// The screen's shape with nothing on it: why there's no picture, in a few words.
fn placeholder(
    status: &DeviceMirrorStatus,
    pixel_size: Option<Size<f32>>,
    width: Pixels,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let ratio = device_frame::aspect_ratio(pixel_size);
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(Space::SM)
        .p(Space::LG)
        .w(width)
        .h(width / ratio)
        .rounded(Radius::SHEET * 2.)
        .bg(theme.raised())
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        // GPUI has no spinner; the running dot's pulse stands in for SwiftUI's small ProgressView.
        .when(*status == DeviceMirrorStatus::Waiting, |placeholder| {
            placeholder.child(StatusDot::new("waiting", StatusTone::Running))
        })
        .children(status.caption().map(|caption| {
            div()
                .text_style(TextStyle::Callout)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.ink_muted())
                .child(caption)
        }))
        .map(|placeholder| match status {
            DeviceMirrorStatus::Unavailable(message) => placeholder.child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_subtle())
                    .text_center()
                    .child(message.clone()),
            ),
            _ => placeholder,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_a_screen_is_still() {
        let captions: Vec<_> = [
            DeviceMirrorStatus::Waiting,
            DeviceMirrorStatus::Live(Some(7.6)),
            DeviceMirrorStatus::Stopped,
            DeviceMirrorStatus::Ended,
            DeviceMirrorStatus::Unavailable("gone".into()),
        ]
        .iter()
        .map(DeviceMirrorStatus::caption)
        .collect();
        assert_eq!(
            captions,
            [
                Some("Waiting for device"),
                None,
                Some("Paused"),
                Some("Session ended"),
                Some("No live device")
            ]
        );
    }

    #[test]
    fn helps_with_the_frame_rate() {
        assert_eq!(
            DeviceMirrorStatus::Live(Some(7.64))
                .frame_rate_help()
                .as_deref(),
            Some("7.6 frames a second")
        );
        assert_eq!(
            DeviceMirrorStatus::Live(None).frame_rate_help().as_deref(),
            Some("Measuring the frame rate")
        );
        assert_eq!(DeviceMirrorStatus::Ended.frame_rate_help(), None);
    }
}
