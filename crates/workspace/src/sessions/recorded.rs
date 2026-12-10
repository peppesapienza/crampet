//! `RecordedSessionModel.swift`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crampet_primitives::SessionId;

use super::{Pacing, SessionReplay};
use crate::runs::RunModel;
use crate::step::Step;

/// A session folder opened from disk, its run replayed as it was recorded: Debug ▸ Open Session
/// Log… (#39), for a log Engine doesn't list, such as a copied one.
#[derive(Debug)]
pub struct RecordedSessionModel {
    /// The session folder, which holds the `events.ndjson`.
    pub folder: PathBuf,
    pub run: RunModel,
    session: SessionId,
}

impl RecordedSessionModel {
    /// `location` is a session folder, or a file in one (its `events.ndjson`).
    pub fn new(location: &Path) -> Self {
        let folder = if location.is_file() {
            location.parent().unwrap_or(location).to_path_buf()
        } else {
            location.to_path_buf()
        };
        let session = SessionId::new();
        let replay = SessionReplay::folder(
            folder.clone(),
            session,
            Pacing::Recorded {
                max_gap: Duration::from_millis(150),
            },
        );
        Self {
            folder,
            run: RunModel::new(Arc::new(replay)),
            session,
        }
    }

    pub fn name(&self) -> String {
        self.folder
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned())
    }

    pub async fn replay(&mut self) {
        self.begin_replay().run(self).await;
    }

    pub fn begin_replay(&mut self) -> Step<Self> {
        let session = self.session;
        self.run
            .begin_follow(&session)
            .lens(|model: &mut Self| Some(&mut model.run))
    }
}
