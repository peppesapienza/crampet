use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceFrame, ScreenFrames};
use crampet_device_test_support::{PictureDriver, ui_driver};
use crampet_persistence::{SessionFolder, TrackedFrame};
use crampet_primitives::Size;
use tokio::time::sleep;

use super::Recorder;

struct Recorded {
    driver: Arc<PictureDriver>,
    folder: SessionFolder,
    recorder: Recorder,
}

fn record() -> Recorded {
    let driver = Arc::new(PictureDriver::default());
    driver.show(b"home");
    let folder = SessionFolder::new(
        std::env::temp_dir().join(format!("crampet-frames-{}", uuid::Uuid::new_v4())),
    );
    std::fs::create_dir_all(folder.artifacts()).unwrap();
    let frames = ScreenFrames::of(ui_driver(&driver), Recorder::RATE, Recorder::SCALE).unwrap();
    let recorder = Recorder::start(frames, folder.frame_track());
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
    let recorded = record();

    sleep(Duration::from_secs(2)).await;
    recorded.driver.show(b"settings");
    sleep(Duration::from_secs(2)).await;

    assert!(recorded.driver.captures() >= 15);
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
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    // The step acts at once: a capture made for its start would already show the result.
    recorded.driver.show(b"tapped");
    recorded.recorder.mark_start(3);
    sleep(Duration::from_millis(10)).await;
    recorded.recorder.mark_result(4);
    sleep(Duration::from_millis(10)).await;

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
    let recorded = record();

    recorded.recorder.mark_start(7);
    sleep(Duration::from_millis(10)).await;

    assert_eq!(
        recorded.lines(),
        [line("run~frames/1.jpg", b"home", Some(7))]
    );
}

/// The runner logs a result and the next step's start back to back.
#[tokio::test(start_paused = true)]
async fn a_start_right_after_a_result_doesnt_wait_for_the_results_capture() {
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
            line("run~frames/1.jpg", b"home", Some(9)),
            line("run~frames/2.jpg", b"settings", Some(8)),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_results_mark_outlives_a_failed_capture() {
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    recorded.driver.fail(2);
    recorded.recorder.mark_result(5);
    sleep(Duration::from_secs(1)).await;

    assert_eq!(
        recorded.lines(),
        [
            line("run~frames/1.jpg", b"home", None),
            line("run~frames/1.jpg", b"home", Some(5)),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_mirrors_captures_are_recorded_instead_of_more() {
    let recorded = record();
    sleep(Duration::from_millis(10)).await;
    let captured = recorded.driver.captures();

    for _ in 0..20 {
        recorded.recorder.tap(&DeviceFrame {
            jpeg: b"mirrored".to_vec(),
            size: Size::new(196.0, 426.0),
            captured_at: SystemTime::now(),
        });
        sleep(Duration::from_millis(125)).await;
    }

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
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    recorded.driver.show(b"settings");
    recorded.recorder.mark_result(3);
    let folder = recorded.folder.clone();
    assert_eq!(recorded.recorder.stop().await.unwrap(), 0);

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
    let recorded = record();
    sleep(Duration::from_millis(10)).await;

    recorded.driver.fail(usize::MAX);
    recorded.recorder.mark_result(3);
    recorded.recorder.mark_result(4);

    assert_eq!(recorded.recorder.stop().await.unwrap(), 2);
}
