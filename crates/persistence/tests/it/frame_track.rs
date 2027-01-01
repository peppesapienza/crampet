//! The frame track an E2E run recorded (`fixtures/recordings/sessions/frame-track`), which the
//! replay view is built over.

use std::collections::HashSet;
use std::path::Path;

use crampet_persistence::SessionFolder;

#[test]
fn the_recorded_track_has_a_picture_for_every_steps_start_and_end() {
    // Given a recorded session and its steps' starts and ends
    let folder = SessionFolder::new(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/recordings/sessions/frame-track"),
    );
    let log = std::fs::read_to_string(folder.events()).unwrap();
    let boundaries: HashSet<u64> = log
        .lines()
        .filter(|line| line.contains(r#""runStepStarted""#) || line.contains(r#""runStepResult""#))
        .map(|line| {
            serde_json::from_str::<serde_json::Value>(line).unwrap()["seq"]
                .as_u64()
                .unwrap()
        })
        .collect();

    // When its frames are read
    let frames = folder.frames().unwrap();

    // Then each boundary is marked, by a picture on disk
    assert!(!boundaries.is_empty());
    let marked: HashSet<u64> = frames.iter().filter_map(|frame| frame.seq).collect();
    assert_eq!(marked, boundaries);
    assert!(
        frames
            .iter()
            .all(|frame| frame.file.starts_with("run~frames/"))
    );
    assert!(
        frames
            .iter()
            .all(|frame| folder.artifacts().join(&frame.file).is_file())
    );
}
