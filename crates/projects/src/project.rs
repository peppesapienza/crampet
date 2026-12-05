use std::path::PathBuf;

use crampet_primitives::ProjectId;

use crate::ProjectConfig;

/// A Crampet project: a folder holding `.crampet/crampet.yaml` (docs/03-domain-model.md,
/// Projects). Opening one is cheap (D45): it reads the config and nothing else. What the folder
/// holds, which takes `xcodebuild` to tell, is `ProjectInspector`'s separate answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub root: PathBuf,
    /// `.crampet/crampet.yaml`, as it was when the project was opened.
    pub config: ProjectConfig,
}

impl Project {
    pub fn new(root: PathBuf, config: ProjectConfig) -> Self {
        Self { root, config }
    }

    /// `crampet.yaml`'s `project.id`: the same on every clone, machine and CI runner (D36).
    pub fn id(&self) -> &ProjectId {
        &self.config.id
    }
}
