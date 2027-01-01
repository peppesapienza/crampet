//! Reading what an evidence file is from its path (D30).

use crampet_execution::{EvidenceFormat, EvidenceKind, EvidenceName, StepPath};
use crampet_primitives::FlowId;

#[test]
fn an_evidence_path_says_which_flow_attempt_step_and_kind_it_is() {
    use EvidenceFormat::{CrashReport, Screenshot, Snapshot};
    use EvidenceKind::{Crash, Divergence, Step};
    for (path, flow, attempt, position, step, kind, format) in [
        (
            "pay.card/001-s1~s3.snapshot.json",
            "pay.card",
            1,
            Some(1),
            Some("s1/s3"),
            Step,
            Snapshot,
        ),
        (
            "pay.card@2/divergence.png",
            "pay.card",
            2,
            None,
            None,
            Divergence,
            Screenshot,
        ),
        (
            "pay.card/crash.ips",
            "pay.card",
            1,
            None,
            None,
            Crash,
            CrashReport,
        ),
        // Swift's `split` drops empty pieces, which these rely on.
        (
            "@2/001-s1.png",
            "2",
            1,
            Some(1),
            Some("s1"),
            Step,
            Screenshot,
        ),
        (
            "pay.card@/001-s1.png",
            "pay.card",
            1,
            Some(1),
            Some("s1"),
            Step,
            Screenshot,
        ),
        (
            "pay.card/001-s1~~s2.png",
            "pay.card",
            1,
            Some(1),
            Some("s1/s2"),
            Step,
            Screenshot,
        ),
    ] {
        // When reading the path
        let name = EvidenceName::new(path).unwrap_or_else(|| panic!("{path}"));

        // Then each part is read
        assert_eq!(
            (
                name.flow_id,
                name.attempt,
                name.position,
                name.step,
                name.kind,
                name.format
            ),
            (
                FlowId::new(flow),
                attempt,
                position,
                step.map(StepPath::from_raw),
                kind,
                format
            ),
            "{path}"
        );
    }
}

#[test]
fn a_path_d30_does_not_name_has_no_name() {
    for path in [
        "driver.log",
        "pay.card/notes.txt",
        "pay.card/s1.png",
        "pay.card/01-s1.png",
        "pay.card/000-s1.png",
        "pay.card@0/001-s1.png",
        "a/b/001-s1.png",
        "/001-s1.png",
        // Where Swift crashes (#278's report).
        "@/001-s1.png",
    ] {
        // When / Then it isn't evidence
        assert_eq!(EvidenceName::new(path), None, "{path}");
    }
}
