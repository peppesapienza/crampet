//! Flows, results and repairs the tests share.

#![allow(dead_code, reason = "each test binary uses its own part")]

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crampet_device::{AppState, CrashReport};
use crampet_execution::{Divergence, RunResult, RunResultStatus, StepPath};
use crampet_flows::{Flow, FlowPatch};
use crampet_healing::{HealPatch, Repair};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};

pub const APP: &str = "com.example.shop";

/// A flow that taps `s1`, `s2`, `s3` and `s4`.
pub fn flow(id: &str) -> Flow {
    let steps = [1, 2, 3, 4].map(|n| {
        format!(
            "  - id: s{n}\n    intent: Tap button {n}\n    tapOn:\n      \
             selector: {{ id: \"button.{n}\" }}\n"
        )
    });
    let steps = steps.concat();
    let yaml = format!("crampet: 0\nid: {id}\nname: Shop\nintent: Shop\nsteps:\n{steps}");
    Flow::parse(&yaml, None).unwrap()
}

/// A repair of `base` that renames the button `step` taps.
pub fn rename(base: &Flow, step: &str) -> Repair {
    let json = format!(
        r#"[{{"op":"replace","path":"/steps/{{id={step}}}/tapOn/selector","value":{{"id":"new.{step}"}}}}]"#
    );
    repair(base, &json)
}

/// A repair of `base` that inserts a tap, `id`, before `step`.
pub fn insert(base: &Flow, id: &str, step: &str) -> Repair {
    let json = format!(
        r#"[{{"op":"add","path":"/steps/{{id={step}}}","value":{{"id":"{id}","intent":"Go on","tapOn":{{"selector":{{"id":"next"}}}}}}}}]"#
    );
    repair(base, &json)
}

pub fn repair(base: &Flow, operations: &str) -> Repair {
    let patch: FlowPatch = serde_json::from_str(operations).unwrap();
    Repair {
        patch: HealPatch::new(patch, base, HealPatch::DEFAULT_MAX_OPERATIONS).unwrap(),
        reason: "The button was renamed".to_owned(),
    }
}

pub fn passed(flow: &str) -> RunResult {
    RunResult {
        flow_id: FlowId::new(flow),
        status: RunResultStatus::Passed,
        duration: Duration::from_secs(1),
        steps: Vec::new(),
        divergence: None,
    }
}

/// `flow` failed at `step` of `owner`; `path` is `s1` or, in a called flow, `s1/s2`.
pub fn failed_in(flow: &str, owner: &str, path: &str) -> RunResult {
    RunResult {
        status: RunResultStatus::Failed,
        divergence: Some(Divergence {
            path: StepPath::from_raw(path),
            flow_id: FlowId::new(owner),
            intent: "Tap the button".to_owned(),
            error: CrampetError::new(Code::TargetNotFound, format!("Nothing at {path}")),
            snapshot: None,
            screenshot: None,
            app_state: Some(AppState::Foreground),
            crash: None,
        }),
        ..passed(flow)
    }
}

pub fn failed(flow: &str, path: &str) -> RunResult {
    failed_in(flow, flow, path)
}

pub fn errored(flow: &str) -> RunResult {
    RunResult {
        status: RunResultStatus::Error,
        ..failed(flow, "")
    }
}

/// `result` with a crash report of `app`.
pub fn crashed(mut result: RunResult, app: &str) -> RunResult {
    let divergence = result.divergence.as_mut().unwrap();
    divergence.app_state = Some(AppState::NotRunning);
    divergence.crash = Some(CrashReport {
        file: PathBuf::from("crash.ips"),
        app_id: app.to_owned(),
        date: SystemTime::UNIX_EPOCH,
        exception: None,
        reason: None,
        frames: Vec::new(),
    });
    result
}
