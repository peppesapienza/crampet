//! `FrameReplay.swift`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::DeviceFrame;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId, Size};

use super::{DeviceFrames, DeviceStreaming};

/// Serves recorded JPEG frames as `Engine::screen_frames` would (D61), for previews and tests:
/// the files of a folder in name order, once or round and round, each `1 / rate` seconds after
/// the last. Any session id is served the same frames.
#[derive(Debug, Clone)]
pub struct FrameReplay {
    folder: PathBuf,
    rate: f64,
    loops: bool,
}

impl FrameReplay {
    /// `folder` holds the frames as `*.jpg`; `rate` is frames a second; `loops` goes back to
    /// the first frame after the last, else the stream ends.
    pub fn new(folder: impl Into<PathBuf>, rate: f64, loops: bool) -> Self {
        Self {
            folder: folder.into(),
            rate,
            loops,
        }
    }

    /// The frames at `packages/ui/Fixtures/sessions/<name>/frames/`, found from this checkout's
    /// sources.
    #[cfg(debug_assertions)]
    pub fn fixture(name: &str, rate: f64, loops: bool) -> Self {
        Self::new(
            crate::sessions::SessionReplay::fixture_folder(name).join("frames"),
            rate,
            loops,
        )
    }

    fn recorded(&self) -> Result<Vec<DeviceFrame>, CrampetError> {
        let unreadable = |e: std::io::Error| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't read {}: {e}", self.folder.display()),
            )
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.folder)
            .map_err(unreadable)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.extension().is_some_and(|e| e == "jpg"))
            .collect();
        files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        files.iter().map(|file| frame(file)).collect()
    }
}

fn frame(file: &Path) -> Result<DeviceFrame, CrampetError> {
    let name = file
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    let not_jpeg =
        || CrampetError::new(Code::StorageFailed, format!("{name} isn't a readable JPEG"));
    let jpeg = std::fs::read(file).map_err(|_| not_jpeg())?;
    let size = jpeg_size(&jpeg).ok_or_else(not_jpeg)?;
    Ok(DeviceFrame {
        jpeg,
        size,
        captured_at: SystemTime::now(),
    })
}

/// A JPEG's pixel size, from its first start-of-frame segment: Swift asks `ImageIO`, and the
/// workspace has no image crate.
fn jpeg_size(jpeg: &[u8]) -> Option<Size> {
    if jpeg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    loop {
        // Markers may be padded with any number of 0xFF.
        while *jpeg.get(at)? == 0xFF && *jpeg.get(at + 1)? == 0xFF {
            at += 1;
        }
        if *jpeg.get(at)? != 0xFF {
            return None;
        }
        let marker = *jpeg.get(at + 1)?;
        at += 2;
        // Standalone markers carry no length.
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        let length = usize::from(u16::from_be_bytes([*jpeg.get(at)?, *jpeg.get(at + 1)?]));
        // SOF0–SOF15, less DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            let height = u16::from_be_bytes([*jpeg.get(at + 3)?, *jpeg.get(at + 4)?]);
            let width = u16::from_be_bytes([*jpeg.get(at + 5)?, *jpeg.get(at + 6)?]);
            return Some(Size {
                width: f64::from(width),
                height: f64::from(height),
            });
        }
        at += length;
    }
}

#[async_trait]
impl DeviceStreaming for FrameReplay {
    async fn frames(
        &self,
        _session: &SessionId,
        _scale: f64,
    ) -> Result<DeviceFrames, CrampetError> {
        let recorded = self.recorded()?;
        let (sender, frames) = DeviceFrames::channel();
        if recorded.is_empty() {
            return Ok(frames);
        }
        let period = Duration::from_secs_f64(1.0 / self.rate);
        let loops = self.loops;
        // Pacing outlives this call: the caller reads the stream, and dropping it ends the task
        // at its next frame.
        tokio::spawn(async move {
            loop {
                for frame in &recorded {
                    tokio::time::sleep(period).await;
                    let now = DeviceFrame {
                        captured_at: SystemTime::now(),
                        ..frame.clone()
                    };
                    if sender.send(Ok(now)).is_err() {
                        return;
                    }
                }
                if !loops {
                    return;
                }
            }
        });
        Ok(frames)
    }
}
