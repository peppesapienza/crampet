use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crampet_persistence::ProjectFolder;
use crampet_projects::Project;

/// Tells when a project's flows or its `crampet.yaml` change, for `crampet run --watch`. It looks
/// at the files' times once a second, and only while it's awaited: D45 rejected a dependency that
/// watches files.
#[derive(Debug)]
pub struct ProjectWatch {
    folder: ProjectFolder,
    seen: BTreeMap<PathBuf, (SystemTime, u64)>,
}

impl ProjectWatch {
    const INTERVAL: Duration = Duration::from_secs(1);
    /// Saving several files, or one in pieces, is one change.
    const SETTLE: Duration = Duration::from_millis(100);

    pub fn new(project: &Project) -> Self {
        let mut watch = Self {
            folder: ProjectFolder::new(&project.root),
            seen: BTreeMap::new(),
        };
        watch.mark();
        watch
    }

    /// Takes the files as they are now. Before a run, so a change made while it goes counts.
    pub fn mark(&mut self) {
        if let Some(now) = self.folder.stamps() {
            self.seen = now;
        }
    }

    /// Returns once the files differ from the last `mark` and have settled.
    pub async fn changed(&self) {
        let mut last = None;
        loop {
            let now = self.folder.stamps();
            let is_changed = now.as_ref().is_some_and(|now| *now != self.seen);
            if is_changed && now == last {
                return;
            }
            tokio::time::sleep(if is_changed {
                Self::SETTLE
            } else {
                Self::INTERVAL
            })
            .await;
            last = now;
        }
    }
}
