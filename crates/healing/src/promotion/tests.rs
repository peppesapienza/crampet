use crampet_flows::{Flow, StepId};

use super::promotion;

fn flow(steps: &str) -> Flow {
    Flow::parse(
        &format!("crampet: 0\nid: a.open\nname: Open\nintent: Open\nsteps:\n{steps}"),
        None,
    )
    .unwrap()
}

fn step(id: &str, extra: &str) -> String {
    format!(
        "  - id: {id}\n    intent: Tap\n    tapOn:\n      selector: {{ id: \"{id}.old\" }}\n      \
         fallbacks: [{{ id: \"{id}.other\" }}, {{ role: button, label: \"{id}\" }}]\n{extra}"
    )
}

fn drifted(ids: &[&str]) -> Vec<(StepId, usize)> {
    ids.iter().map(|id| (StepId((*id).to_owned()), 1)).collect()
}

#[test]
fn the_fallback_becomes_the_selector_and_the_selector_the_last_fallback() {
    let flow = flow(&step("s1", ""));

    let repair = promotion(&flow, &drifted(&["s1"])).unwrap();

    assert!(repair.patch.patched.yaml().contains(
        "      selector: { role: button, label: \"s1\" }\n      \
         fallbacks: [{ id: \"s1.other\" }, { id: \"s1.old\" }]\n"
    ));
}

#[test]
fn a_locked_step_is_left_out_of_the_others_repair() {
    let flow = flow(&(step("s1", "    locked: true\n") + &step("s2", "")));

    let repair = promotion(&flow, &drifted(&["s1", "s2"])).unwrap();

    assert_eq!(repair.patch.patched.steps[0], flow.steps[0]);
    assert_ne!(repair.patch.patched.steps[1], flow.steps[1]);
    assert_eq!(repair.patch.patch.operations.len(), 1);
}

#[test]
fn there_is_no_repair_when_every_drifted_step_is_locked() {
    let flow = flow(&step("s1", "    locked: true\n"));

    assert!(promotion(&flow, &drifted(&["s1"])).is_none());
}

#[test]
fn a_repair_holds_as_many_steps_as_a_patch_may_have() {
    let ids = ["s1", "s2", "s3", "s4", "s5", "s6"];
    let flow = flow(&ids.map(|id| step(id, "")).concat());

    let repair = promotion(&flow, &drifted(&ids)).unwrap();

    assert_eq!(repair.patch.patch.operations.len(), 5);
    assert_eq!(repair.patch.patched.steps[5], flow.steps[5]);
}

#[test]
fn a_fallback_the_step_no_longer_has_is_no_repair() {
    let flow = flow(&step("s1", ""));

    assert!(promotion(&flow, &[(StepId("s1".to_owned()), 2)]).is_none());
}
