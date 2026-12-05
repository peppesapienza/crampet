//! Ported from `EvidenceFileNameTests`.

use crampet_execution::{EvidenceFormat, EvidenceKind, EvidenceName, StepPath};
use crampet_primitives::FlowId;

#[test]
fn reads_a_steps_position_and_path_with_its_calls() {
    let name = EvidenceName::new("pay.card/001-s1~s3.snapshot.json").unwrap();

    assert_eq!(name.flow_id, FlowId::new("pay.card"));
    assert_eq!(name.attempt, 1);
    assert_eq!(name.position, Some(1));
    assert_eq!(name.step, Some(StepPath::from_raw("s1/s3")));
    assert_eq!(name.kind, EvidenceKind::Step);
    assert_eq!(name.format, EvidenceFormat::Snapshot);
}

#[test]
fn reads_where_the_run_stopped_and_a_retrys_folder() {
    let screenshot = EvidenceName::new("pay.card@2/divergence.png").unwrap();
    let crash = EvidenceName::new("pay.card/crash.ips").unwrap();

    assert_eq!(screenshot.attempt, 2);
    assert_eq!(screenshot.kind, EvidenceKind::Divergence);
    assert_eq!(screenshot.format, EvidenceFormat::Screenshot);
    assert!(screenshot.step.is_none() && screenshot.position.is_none());
    assert_eq!(crash.kind, EvidenceKind::Crash);
    assert_eq!(crash.format, EvidenceFormat::CrashReport);
}

#[test]
fn a_path_d30_doesnt_name_has_no_name() {
    for path in [
        "driver.log",
        "pay.card/notes.txt",
        "pay.card/s1.png",
        "pay.card/01-s1.png",
        "pay.card/000-s1.png",
        "pay.card@0/001-s1.png",
        "a/b/001-s1.png",
        "/001-s1.png",
    ] {
        assert_eq!(EvidenceName::new(path), None, "{path}");
    }
}

/// Not in the Swift suite: Swift's `split` drops empty pieces, which these paths rely on, and a
/// folder of only `@`s, where Swift crashes (#278's report), has no name.
#[test]
fn reads_folders_as_swifts_split_does() {
    assert_eq!(
        EvidenceName::new("@2/001-s1.png").unwrap().flow_id,
        FlowId::new("2")
    );
    assert_eq!(
        EvidenceName::new("pay.card@/001-s1.png").unwrap().attempt,
        1
    );
    assert_eq!(EvidenceName::new("@/001-s1.png"), None);
    assert_eq!(
        EvidenceName::new("pay.card/001-s1~~s2.png").unwrap().step,
        Some(StepPath::from_raw("s1/s2"))
    );
}
