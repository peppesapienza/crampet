//! A copy of the fixture app's project, so nothing a suite writes lands in the repository.

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crampet-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// These files and folders of the fixture, in a new folder.
pub fn copy(items: &[&str]) -> PathBuf {
    let root = folder();
    for item in items {
        let from = repo().join("fixtures/sample-ios-app").join(item);
        let copied = Command::new("cp")
            .arg("-R")
            .arg(from)
            .arg(root.join(item))
            .status();
        assert!(copied.unwrap().success(), "copying {item}");
    }
    root
}

/// The project with its `.crampet` folder, which has the flows.
pub fn project() -> PathBuf {
    copy(&["SampleApp", "SampleApp.xcodeproj", ".crampet"])
}
