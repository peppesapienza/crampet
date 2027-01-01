//! A copy of the fixture built as one of its variants, so no flow, launch argument or path says
//! which: whoever heals it has only the screens to go by.

use std::fs;
use std::path::{Path, PathBuf};

use crate::fixture::repo;

fn fixture() -> PathBuf {
    repo().join("fixtures/sample-ios-app")
}

/// Copies the app and the project's `crampet.yaml` and flows into `to`: not its `env` folder,
/// whose values the caller sets itself.
pub fn copy_fixture(to: &Path) {
    for item in [
        "SampleApp",
        "SampleApp.xcodeproj",
        ".crampet/crampet.yaml",
        ".crampet/flows",
    ] {
        copy(&fixture().join(item), &to.join(item));
    }
}

/// Copies a file, or a folder and everything in it.
pub fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(from, to).unwrap();
    }
}

/// Makes `variant` (`drift-moved-button`) what the copy in `project` runs as without being told.
pub fn build_as(project: &Path, variant: &str) {
    let mut words = variant.split('-');
    let mut case = words.next().unwrap().to_owned();
    for word in words {
        let (first, rest) = word.split_at(1);
        case = case + &first.to_uppercase() + rest;
    }
    rewrite(
        project,
        "SampleApp/LaunchOptions.swift",
        "variant = .baseline\n",
        &format!("variant = .{case}\n"),
    );
    // The crash's message is the variant's name, and a crash report quotes it.
    rewrite(
        project,
        "SampleApp/AboutUIKitView.swift",
        "fatalError(\"bug-crash-settings\")",
        "fatalError()",
    );
}

/// The fixture's `file` with its one `from` replaced, written into the copy: from the original, so
/// a second call isn't stuck on the first's edit.
fn rewrite(project: &Path, file: &str, from: &str, to: &str) {
    let original = fs::read_to_string(fixture().join(file)).unwrap();
    assert_eq!(original.matches(from).count(), 1, "{file}: {from}");
    fs::write(project.join(file), original.replace(from, to)).unwrap();
}
