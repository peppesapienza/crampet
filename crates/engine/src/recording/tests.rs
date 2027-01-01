use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceFrame, ScreenFrames};
use crampet_device_test_support::{PictureDriver, ui_driver};
use crampet_persistence::{SessionFolder, TrackedFrame};
use crampet_primitives::Size;
use tokio::time::sleep;

use super::{Pace, Recorder};

struct Recorded {
    driver: Arc<PictureDriver>,
    folder: SessionFolder,
    recorder: Recorder,
}

fn track_folder() -> SessionFolder {
    let folder = SessionFolder::new(
        std::env::temp_dir().join(format!("crampet-frames-{}", uuid::Uuid::new_v4())),
    );
    std::fs::create_dir_all(folder.artifacts()).unwrap();
    folder
}

fn record() -> Recorded {
    record_at(Pace::Steps)
}

fn record_at(pace: Pace) -> Recorded {
    let driver = Arc::new(PictureDriver::default());
    driver.show(b"home");
    let folder = track_folder();
    let frames = ScreenFrames::of(
        ui_driver(&driver),
        ScreenFrames::DEFAULT_RATE,
        Recorder::SCALE,
    )
    .unwrap();
    let recorder = Recorder::start(frames, folder.frame_track(), pace);
    Recorded {
        driver,
        folder,
        recorder,
    }
}

impl Recorded {
    /// The index's lines, by `at`, as (picture, its bytes, seq).
    fn lines(&self) -> Vec<(String, Vec<u8>, Option<u64>)> {
        self.folder
            .frames()
            .unwrap()
            .into_iter()
            .map(|TrackedFrame { file, seq, .. }| {
                let bytes = std::fs::read(self.folder.artifacts().join(&file)).unwrap();
                (file, bytes, seq)
            })
            .collect()
    }
}

fn line(file: &str, bytes: &[u8], seq: Option<u64>) -> (String, Vec<u8>, Option<u64>) {
    (file.to_owned(), bytes.to_vec(), seq)
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_doesnt_change_is_written_once() {
    // Given a recording
    let recorded = record();

    // When the screen changes once
    sleep(Duration::from_secs(12)).await;
    recorded.driver.show(b"settings");
    sleep(Duration::from_secs(12)).await;

    // Then each screen is written once, however often it was captured
    assert!(recorded.driver.captures() >= 4);
    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/2.jpg", b"settings", None),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_steps_start_keeps_the_screen_from_before_it_acts() {
    // Given a screen already captured
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    // When the step acts at once: a capture made for its start would already show the result
    recorded.driver.show(b"tapped");
    recorded.recorder.mark_start(3);
    sleep(Duration::from_millis(10)).await;
    recorded.recorder.mark_result(4);
    sleep(Duration::from_millis(10)).await;

    // Then the start has the old picture, the result the new
    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/1.jpg", b"home", Some(3)),
            line("run~frames/2.jpg", b"tapped", Some(4)),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_start_before_any_frame_captures_one() {
    // Given a recording with no frame yet
    let recorded = record();

    // When a step's start is marked
    recorded.recorder.mark_start(7);
    sleep(Duration::from_millis(10)).await;

    // Then a frame is captured for it
    assert_eq!(
        recorded.lines(),
        [line("run~frames/1.jpg", b"home", Some(7))]
    );
}

#[tokio::test(start_paused = true)]
async fn a_screen_nobody_marks_is_captured_once_in_a_while() {
    let recorded = record();

    sleep(Duration::from_secs(21)).await;

    // The first, then one every 5 s.
    assert_eq!(recorded.driver.captures(), 5);
}

#[tokio::test(start_paused = true)]
async fn a_continuous_recording_captures_four_times_a_second() {
    let recorded = record_at(Pace::Continuous);

    sleep(Duration::from_millis(1990)).await;

    assert_eq!(recorded.driver.captures(), 8);
}

#[tokio::test(start_paused = true)]
async fn a_change_between_two_steps_is_kept_only_by_a_continuous_recording() {
    for (pace, pictures) in [(Pace::Steps, 1), (Pace::Continuous, 2)] {
        let recorded = record_at(pace);
        sleep(Duration::from_millis(10)).await;

        recorded.driver.show(b"spinner");
        sleep(Duration::from_secs(1)).await;
        recorded.driver.show(b"home");
        sleep(Duration::from_secs(1)).await;

        let mut files: Vec<_> = recorded
            .lines()
            .into_iter()
            .map(|(file, ..)| file)
            .collect();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), pictures, "{pace:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_continuous_start_right_after_a_result_doesnt_wait_for_the_results_capture() {
    let recorded = record_at(Pace::Continuous);
    sleep(Duration::from_millis(10)).await;

    // When both are marked back to back
    recorded.driver.show(b"settings");
    recorded.recorder.mark_result(8);
    recorded.recorder.mark_start(9);
    sleep(Duration::from_millis(10)).await;

    // Then each mark has the right picture
    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/1.jpg", b"home", Some(9)),
            line("run~frames/2.jpg", b"settings", Some(8)),
        ]
    );
}

/// The runner logs a result and the next step's start back to back.
#[tokio::test(start_paused = true)]
async fn a_start_right_after_a_result_names_the_results_picture() {
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    recorded.driver.show(b"settings");
    recorded.recorder.mark_result(8);
    recorded.recorder.mark_start(9);
    sleep(Duration::from_millis(10)).await;

    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/2.jpg", b"settings", Some(8)),
            line("run~frames/2.jpg", b"settings", Some(9)),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_results_mark_outlives_a_failed_capture() {
    // Given a driver whose next captures fail
    let recorded = record();
    sleep(Duration::from_millis(10)).await;
    recorded.driver.fail(2);

    // When a result is marked
    recorded.recorder.mark_result(5);
    sleep(Duration::from_secs(1)).await;

    // Then a later capture carries its mark
    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/1.jpg", b"home", Some(5)),
        ]
    );
}

/// A driver being started again can't take the result's picture before the next step acts.
#[tokio::test(start_paused = true)]
async fn a_start_after_a_results_failed_capture_keeps_the_picture_there_was() {
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    recorded.driver.fail(1);
    recorded.recorder.mark_result(5);
    sleep(Duration::from_millis(10)).await;
    // The step acts at once, as in `a_steps_start_keeps_the_screen_from_before_it_acts`.
    recorded.driver.show(b"tapped");
    recorded.recorder.mark_start(6);
    sleep(Duration::from_millis(10)).await;

    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/1.jpg", b"home", Some(6)),
            line("run~frames/2.jpg", b"tapped", Some(5)),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_result_waiting_while_the_driver_is_replaced_gets_the_new_ones_screen() {
    let driver = Arc::new(PictureDriver::default());
    driver.show(b"home");
    let folder = track_folder();
    let replacement = Arc::new(PictureDriver::default());
    replacement.show(b"relaunched");
    let current = Arc::new(Mutex::new(ui_driver(&driver)));
    let read = Arc::clone(&current);
    let frames = ScreenFrames::new(ScreenFrames::DEFAULT_RATE, Recorder::SCALE, move || {
        let driver = read.lock().unwrap().clone();
        async move { Ok(Some(driver)) }
    })
    .unwrap();
    let recorder = Recorder::start(frames, folder.frame_track(), Pace::Steps);
    sleep(Duration::from_millis(10)).await;

    driver.fail(usize::MAX);
    recorder.mark_result(5);
    sleep(Duration::from_secs(1)).await;
    *current.lock().unwrap() = ui_driver(&replacement);
    sleep(Duration::from_secs(1)).await;

    assert_eq!(recorder.stop().await.unwrap(), 0);
    let track = folder.frames().unwrap();
    let result = track.iter().find(|frame| frame.seq == Some(5)).unwrap();
    let picture = std::fs::read(folder.artifacts().join(&result.file)).unwrap();
    assert_eq!(picture, b"relaunched");
}

#[tokio::test(start_paused = true)]
async fn a_mirrors_captures_are_recorded_instead_of_more() {
    // Given a recording
    let recorded = record();
    sleep(Duration::from_millis(10)).await;
    let captured = recorded.driver.captures();

    // When a mirror hands it frames
    for _ in 0..20 {
        recorded.recorder.tap(&DeviceFrame {
            jpeg: b"mirrored".to_vec(),
            size: Size::new(196.0, 426.0),
            captured_at: SystemTime::now(),
        });
        sleep(Duration::from_millis(125)).await;
    }

    // Then it captures none of its own
    assert_eq!(recorded.driver.captures(), captured);
    let pictures: Vec<_> = recorded
        .lines()
        .into_iter()
        .map(|(_, bytes, _)| bytes)
        .collect();
    assert_eq!(pictures, [b"home".to_vec(), b"mirrored".to_vec()]);
}

#[tokio::test(start_paused = true)]
async fn stopping_keeps_what_is_marked_and_a_last_frame() {
    // Given a mark that has no frame yet
    let recorded = record();
    sleep(Duration::from_millis(10)).await;
    recorded.driver.show(b"settings");
    recorded.recorder.mark_result(3);
    let folder = recorded.folder.clone();

    // When the recording stops
    let lost = recorded.recorder.stop().await.unwrap();

    // Then no mark is lost and both frames are written
    assert_eq!(lost, 0);

    let seqs: Vec<_> = folder
        .frames()
        .unwrap()
        .iter()
        .map(|frame| frame.seq)
        .collect();
    assert_eq!(seqs, [None, Some(3)]);
}

#[tokio::test(start_paused = true)]
async fn stopping_counts_the_marks_left_without_a_frame() {
    // Given marks a driver that only fails can't picture
    let recorded = record();
    sleep(Duration::from_millis(10)).await;
    recorded.driver.fail(usize::MAX);
    recorded.recorder.mark_result(3);
    recorded.recorder.mark_result(4);

    // When / then both marks are counted as lost
    assert_eq!(recorded.recorder.stop().await.unwrap(), 2);
}
