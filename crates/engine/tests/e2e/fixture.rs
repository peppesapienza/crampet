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

/// The project with its `.crampet` folder, which has the flows, and values for its `local`
/// environment: git ignores that file, so a fresh checkout has none.
pub fn project() -> PathBuf {
    let root = copy(&["SampleApp", "SampleApp.xcodeproj", ".crampet"]);
    std::fs::create_dir_all(root.join(".crampet/env")).unwrap();
    set_password(&root, "any-password");
    root
}

pub fn set_password(root: &Path, password: &str) {
    let values = format!("TEST_USER_EMAIL=qa@example.com\nSECRET_TEST_USER_PASSWORD={password}\n");
    std::fs::write(root.join(".crampet/env/local.env"), values).unwrap();
}
