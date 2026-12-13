//! `Workspace/Replay`: a finished run session played back from its frame track beside its events,
//! like product session replay (D62, D81, docs/09-macos-app.md, Replay).

mod model;
mod timeline;

use std::collections::HashMap;
use std::path::PathBuf;

use async_trait::async_trait;
use crampet_engine::{Engine, SessionFrame};

use crampet_primitives::{CrampetError, SessionId};

pub use model::{ReplayModel, ReplayPhase, SPEEDS};
pub use timeline::{Marker, ReplayEvent, ReplayEventKind, ReplayStep, ReplayTimeline};

use crate::sessions::unknown_session;

/// What replay needs from Engine: `Engine::frame_track`. Previews and tests use
/// [`RecordedFrameTracks`].
#[async_trait]
pub trait FrameTrackReading: Send + Sync + std::fmt::Debug {
    /// `session`'s frame track by capture time; empty when it recorded none.
    async fn frame_track(&self, session: &SessionId) -> Result<Vec<SessionFrame>, CrampetError>;
}

/// Recorded session folders' frame tracks by session id, read as Engine reads them; a folder
/// with no track gives none. An id it has no folder for is `INVALID_ARGS`, as Engine's is.
#[derive(Debug, Clone, Default)]
pub struct RecordedFrameTracks {
    folders: HashMap<SessionId, PathBuf>,
}

impl RecordedFrameTracks {
    pub fn new(folders: HashMap<SessionId, PathBuf>) -> Self {
        Self { folders }
    }
}

#[async_trait]
impl FrameTrackReading for RecordedFrameTracks {
    async fn frame_track(&self, session: &SessionId) -> Result<Vec<SessionFrame>, CrampetError> {
        let folder = self
            .folders
            .get(session)
            .ok_or_else(|| unknown_session(session))?;
        Engine::recorded_frame_track(folder)
    }
}
