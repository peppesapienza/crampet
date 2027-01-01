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
    // Given a step that drifted to its second fallback
    let flow = flow(&step("s1", ""));

    // When it's promoted
    let repair = promotion(&flow, &drifted(&["s1"])).unwrap();

    // Then the two swap places
    assert!(repair.patch.patched.yaml().contains(
        "      selector: { role: button, label: \"s1\" }\n      \
         fallbacks: [{ id: \"s1.other\" }, { id: \"s1.old\" }]\n"
    ));
}

#[test]
fn a_locked_step_is_left_out_of_the_others_repair() {
    // Given a locked and an unlocked step, both drifted
    let flow = flow(&(step("s1", "    locked: true\n") + &step("s2", "")));

    // When they're promoted
    let repair = promotion(&flow, &drifted(&["s1", "s2"])).unwrap();

    // Then only the unlocked one changes
    assert_eq!(repair.patch.patched.steps[0], flow.steps[0]);
    assert_ne!(repair.patch.patched.steps[1], flow.steps[1]);
    assert_eq!(repair.patch.patch.operations.len(), 1);
}

#[test]
fn there_is_no_repair_when_no_drifted_step_can_be_promoted() {
    for (name, extra, fallback) in [
        ("the step is locked", "    locked: true\n", 1),
        ("the step no longer has that fallback", "", 2),
    ] {
        // Given such a step
        let flow = flow(&step("s1", extra));

        // When it's promoted
        let repair = promotion(&flow, &[(StepId("s1".to_owned()), fallback)]);

        // Then there's nothing to propose
        assert!(repair.is_none(), "{name}");
    }
}

#[test]
fn a_repair_holds_as_many_steps_as_a_patch_may_have() {
    // Given six drifted steps
    let ids = ["s1", "s2", "s3", "s4", "s5", "s6"];
    let flow = flow(&ids.map(|id| step(id, "")).concat());

    // When they're promoted
    let repair = promotion(&flow, &drifted(&ids)).unwrap();

    // Then five change, and the sixth waits for the next run
    assert_eq!(repair.patch.patch.operations.len(), 5);
    assert_eq!(repair.patch.patched.steps[5], flow.steps[5]);
}
