//! A session's frame track: the device's screen as `artifacts/run~frames/<n>.jpg`, indexed by
//! `index.ndjson` beside them (docs/08-interfaces.md §3.1). It's what replay plays (D81).

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::time::SystemTime;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_primitives::wire::iso8601;
use serde::{Deserialize, Serialize};

use super::SessionFolder;

/// A name no flow id can take, as D71's `walk~screens`, so a flow's evidence never lands in it.
const FOLDER: &str = "run~frames";
const INDEX: &str = "run~frames/index.ndjson";

/// One line of the index: which picture the screen showed from `at` on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedFrame {
    /// When the picture was captured, to the millisecond.
    pub at: SystemTime,
    /// The picture's path in `artifacts/`; several lines name the same one while nothing moves.
    pub file: String,
    pub width: u32,
    pub height: u32,
    /// The number of the log entry this line was taken for: a step's start or end.
    pub seq: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Line {
    at: String,
    file: String,
    width: u32,
    height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seq: Option<u64>,
}

impl TryFrom<Line> for TrackedFrame {
    type Error = ();

    fn try_from(line: Line) -> Result<Self, ()> {
        Ok(TrackedFrame {
            at: iso8601::parse_millis(&line.at).ok_or(())?,
            file: line.file,
            width: line.width,
            height: line.height,
            seq: line.seq,
        })
    }
}

/// The writer of a session's frame track. Nothing is created until a picture is added.
#[derive(Debug)]
pub struct FrameTrack {
    artifacts: PathBuf,
    index: Option<File>,
    pictures: u64,
}

impl FrameTrack {
    /// Whether `path`, in `artifacts/`, belongs to a frame track.
    pub fn holds(path: &str) -> bool {
        path.strip_prefix(FOLDER)
            .is_some_and(|rest| rest.starts_with('/'))
    }

    #[track_caller]
    fn failed(path: &str, error: std::io::Error) -> CrampetError {
        CrampetError::new(
            Code::StorageFailed,
            format!("Couldn't write the frame track's {path}: {error}"),
        )
        .with_source(error)
    }

    /// Writes `jpeg` as the next picture and returns its path in `artifacts/`. Not synced: a
    /// power cut may lose the last frames, as it may the last events. `STORAGE_FAILED` when it
    /// can't be written.
    pub fn add_picture(&mut self, jpeg: &[u8]) -> Result<String, CrampetError> {
        let number = self.pictures + 1;
        let path = format!("{FOLDER}/{number}.jpg");
        fs::create_dir_all(self.artifacts.join(FOLDER))
            .and_then(|()| fs::write(self.artifacts.join(&path), jpeg))
            .map_err(|error| Self::failed(&path, error))?;
        self.pictures = number;
        Ok(path)
    }

    /// Appends `frame` to the index, its picture already written. `STORAGE_FAILED` when it
    /// can't be written.
    pub fn append(&mut self, frame: &TrackedFrame) -> Result<(), CrampetError> {
        let line = Line {
            at: iso8601::format_millis(frame.at),
            file: frame.file.clone(),
            width: frame.width,
            height: frame.height,
            seq: frame.seq,
        };
        let path = self.artifacts.join(INDEX);
        let index = match &mut self.index {
            Some(index) => index,
            None => self
                .index
                .insert(File::create(&path).map_err(|error| Self::failed(INDEX, error))?),
        };
        let mut bytes = serde_json::to_vec(&line)
            .map_err(|error| Self::failed(INDEX, std::io::Error::other(error)))?;
        bytes.push(b'\n');
        // One call a line, so a crash leaves at most a torn last one, which reading skips.
        index
            .write_all(&bytes)
            .map_err(|error| Self::failed(INDEX, error))
    }
}

impl SessionFolder {
    pub fn frame_track(&self) -> FrameTrack {
        FrameTrack {
            artifacts: self.artifacts(),
            index: None,
            pictures: 0,
        }
    }

    /// The frame index, by `at`; empty for a session that recorded none. A line that doesn't
    /// decode (torn by a crash) is skipped. `STORAGE_FAILED` when the index can't be read.
    pub fn frames(&self) -> Result<Vec<TrackedFrame>, CrampetError> {
        let text = match fs::read_to_string(self.artifacts().join(INDEX)) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(CrampetError::new(
                    Code::StorageFailed,
                    format!("Couldn't read the frame track: {error}"),
                ));
            }
        };
        let mut frames: Vec<TrackedFrame> = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Line>(line).ok())
            .filter_map(|line| TrackedFrame::try_from(line).ok())
            .collect();
        // A step's start names a picture already taken, so it can be written after later ones.
        frames.sort_by_key(|frame| frame.at);
        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::FrameTrack;

    #[test]
    fn only_the_tracks_folder_is_the_tracks() {
        // When / Then its files are the track's
        assert!(FrameTrack::holds("run~frames/index.ndjson"));
        assert!(FrameTrack::holds("run~frames/12.jpg"));

        // And a flow's evidence isn't, even for a flow named `frames`
        assert!(!FrameTrack::holds("frames/001-s1.png"));
        assert!(!FrameTrack::holds("frames.ndjson/001-s1.png"));
        assert!(!FrameTrack::holds("driver.log"));
    }
}
