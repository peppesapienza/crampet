//! `/v1/screen/frame`. A capture costs ~100 ms whatever `scale` is (spike
//! #134): `scale` and `quality` only save encoding and bandwidth.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{DriverError, DriverErrorCode, DriverRawBody};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "FrameFields")]
pub struct FramePayload {
    /// Of the screen's pixels, in (0, 1].
    pub scale: f64,
    /// In [0, 1].
    pub quality: f64,
    pub capture: FrameCapture,
}

impl Default for FramePayload {
    fn default() -> Self {
        Self {
            scale: 0.5,
            quality: 0.6,
            capture: FrameCapture::OffMain,
        }
    }
}

#[derive(Deserialize)]
struct FrameFields {
    scale: f64,
    quality: f64,
    capture: FrameCapture,
}

impl TryFrom<FrameFields> for FramePayload {
    type Error = &'static str;

    /// Refuses a `scale` or `quality` out of range, so the driver answers `INVALID_ARGS`.
    fn try_from(fields: FrameFields) -> Result<Self, Self::Error> {
        let FrameFields {
            scale,
            quality,
            capture,
        } = fields;
        if scale > 0.0 && scale <= 1.0 && (0.0..=1.0).contains(&quality) {
            Ok(Self {
                scale,
                quality,
                capture,
            })
        } else {
            Err("scale must be in (0, 1] and quality in [0, 1]")
        }
    }
}

/// Where the driver takes the screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameCapture {
    /// Off the main thread, through the Objective-C runtime: costs the commands nothing.
    OffMain,
    /// The fallback, should a new Xcode break `offMain`: on the main actor, at most 2 fps.
    MainActor,
}

impl FrameCapture {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OffMain => "offMain",
            Self::MainActor => "mainActor",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "offMain" => Some(Self::OffMain),
            "mainActor" => Some(Self::MainActor),
            _ => None,
        }
    }
}

/// One JPEG of the screen, with its size and capture time in `X-Crampet-Frame-*` headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenFrame {
    pub jpeg: Vec<u8>,
    /// In pixels, after scaling.
    pub width: i64,
    pub height: i64,
    pub capture: FrameCapture,
    /// The simulator shares the host's clock.
    pub captured_at: SystemTime,
    /// How long the screenshot took, before scaling and encoding.
    pub capture_ms: i64,
}

/// Header names, lower-case.
pub mod header {
    pub const WIDTH: &str = "x-crampet-frame-width";
    pub const HEIGHT: &str = "x-crampet-frame-height";
    pub const CAPTURE: &str = "x-crampet-frame-capture";
    /// Milliseconds since 1970.
    pub const CAPTURED_AT: &str = "x-crampet-frame-captured-at";
    pub const CAPTURE_MS: &str = "x-crampet-frame-capture-ms";
}

impl DriverRawBody for ScreenFrame {
    const CONTENT_TYPE: &'static str = "image/jpeg";

    fn body(&self) -> &[u8] {
        &self.jpeg
    }

    fn headers(&self) -> BTreeMap<String, String> {
        let since_epoch = self
            .captured_at
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "milliseconds since 1970 fit an i64"
        )]
        let captured_at = (since_epoch.as_secs_f64() * 1000.0).round() as i64;
        [
            (header::WIDTH, self.width.to_string()),
            (header::HEIGHT, self.height.to_string()),
            (header::CAPTURE, self.capture.as_str().to_owned()),
            (header::CAPTURED_AT, captured_at.to_string()),
            (header::CAPTURE_MS, self.capture_ms.to_string()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
    }

    fn from_raw(
        body: Vec<u8>,
        header: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, DriverError> {
        fn value<T>(
            header: &impl Fn(&str) -> Option<String>,
            name: &str,
            parse: impl Fn(&str) -> Option<T>,
        ) -> Result<T, DriverError> {
            header(name).as_deref().and_then(parse).ok_or_else(|| {
                DriverError::new(
                    DriverErrorCode::ProtocolMismatch,
                    format!("A frame without a valid {name} header"),
                )
            })
        }
        if body.is_empty() {
            return Err(DriverError::new(
                DriverErrorCode::ProtocolMismatch,
                "A frame without a body",
            ));
        }
        Ok(Self {
            width: value(&header, header::WIDTH, |v| v.parse().ok())?,
            height: value(&header, header::HEIGHT, |v| v.parse().ok())?,
            capture: value(&header, header::CAPTURE, FrameCapture::parse)?,
            captured_at: value(&header, header::CAPTURED_AT, parse_millis)?,
            capture_ms: value(&header, header::CAPTURE_MS, |v| v.parse().ok())?,
            jpeg: body,
        })
    }
}

/// Swift reads the header as a `Double`; whole milliseconds are kept exact.
fn parse_millis(raw: &str) -> Option<SystemTime> {
    if let Ok(millis) = raw.parse::<u64>() {
        return UNIX_EPOCH.checked_add(Duration::from_millis(millis));
    }
    let millis: f64 = raw
        .parse()
        .ok()
        .filter(|m: &f64| m.is_finite() && *m >= 0.0)?;
    UNIX_EPOCH.checked_add(Duration::from_secs_f64(millis / 1000.0))
}
