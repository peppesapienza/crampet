//! A heal session's tools: what they offer, and how a turn ends through them.

use crate::support;

use std::sync::Arc;
use std::time::Duration;

use crampet_agent_tools::{
    AgentToolServer, DangerousLabels, PatchCheck, ToolBudget, ToolOutput, TurnEnd,
};
use crampet_device_test_support::Element;
use crampet_flows::{Flow, FlowPatch};
use crampet_healing::HealPatch;
use crampet_primitives::Role;
use crampet_projects::config::Budget;
use serde_json::{Value, json};
use support::{Client, NavigationDriver, TracedOptions, TracedTools, ref_of};

/// The fixture's card screen after a rename.
fn card() -> Vec<Element> {
    vec![
        Element::new(Role::Button, "Button")
            .identifier("suc.create")
            .label("Generate card"),
        Element::new(Role::Button, "Button").label("Delete"),
    ]
}

fn traced(dangerous_labels: DangerousLabels) -> TracedTools {
    TracedTools::with(
        &Arc::new(NavigationDriver::new(vec![card()])),
        TracedOptions {
            dangerous_labels,
            ..TracedOptions::default()
        },
    )
}

const FLOW: &str = r#"crampet: 0
id: pay.card
name: Generate a card
intent: Generate a single-use card
steps:
  - id: s1
    intent: Generate a card
    tapOn:
      selector: { id: "suc.generate" }
  - id: s2
    intent: The card shows its number
    assertVisible:
      selector: { id: "suc.cardNumber" }
  - id: s3
    intent: Close the card screen
    tapOn:
      selector: { id: "suc.done" }
    locked: true
"#;

/// The check a host makes: the rules of a repair, on the flow being healed.
fn check() -> PatchCheck {
    let flow = Flow::parse(FLOW, None).unwrap();
    Arc::new(move |operations: &Value| {
        let patch: FlowPatch =
            serde_json::from_value(operations.clone()).map_err(|error| error.to_string())?;
        HealPatch::new(patch, &flow, HealPatch::DEFAULT_MAX_OPERATIONS)
            .map(|_| ())
            .map_err(|violation| violation.to_string())
    })
}

async fn call(traced: &TracedTools, name: &str, arguments: Value) -> ToolOutput {
    let tools = traced.tools.heal_tools(check()).unwrap();
    let tool = tools.iter().find(|tool| tool.name == name).unwrap();
    tool.call_text(&arguments.to_string()).await.unwrap()
}

fn replace() -> Value {
    json!([{"op": "replace", "path": "/steps/{id=s1}/tapOn/selector", "value": {"id": "suc.create"}}])
}

#[test]
fn offers_the_device_tools_and_the_two_ends_but_none_of_authorings() {
    // Given a session's tools
    let traced = traced(DangerousLabels::default());

    // When the heal tools are listed
    let names: Vec<String> = traced
        .tools
        .heal_tools(check())
        .unwrap()
        .into_iter()
        .map(|tool| tool.name)
        .collect();

    // Then authoring's ways to ask or finish aren't among them
    assert_eq!(
        names,
        [
            "observe",
            "tap",
            "fill",
            "hide_keyboard",
            "screenshot",
            "long_press",
            "scroll",
            "swipe",
            "back",
            "handle_alert",
            "wait_for",
            "propose_patch",
            "report_unreachable",
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spent_budget_points_at_the_ends_a_heal_has() {
    // Given a heal session with its budget spent
    let traced = traced(DangerousLabels::default());
    let spent = ToolBudget::new(Budget {
        max_turns: 0,
        max_usd: 1.0,
        max_time: Duration::from_secs(60),
    });
    let server = AgentToolServer::default();
    let endpoint = server
        .open_session(
            traced.tools.heal_tools(check()).unwrap(),
            traced.tools.scope().clone(),
            Some(Arc::new(spent)),
        )
        .await
        .unwrap();
    let client = Client::connected(&endpoint).await;

    // When the agent calls a device tool
    let refused = client.call_tool("observe", json!({})).await;

    // Then it's told to call one of the tools a heal ends with
    assert!(refused.is_error());
    assert!(
        refused
            .text()
            .contains("Call `propose_patch` or `report_unreachable`, then end your turn"),
        "{}",
        refused.text()
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_patch_ends_the_turn() {
    // Given a session's tools
    let traced = traced(DangerousLabels::default());

    // When a patch the rules allow is proposed
    let output = call(
        &traced,
        "propose_patch",
        json!({"operations": replace(), "reason": "The button was renamed"}),
    )
    .await;

    // Then the turn ends with it
    assert!(!output.is_error, "{}", output.text);
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(TurnEnd::Proposed {
            operations: replace(),
            reason: "The button was renamed".to_owned(),
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_patch_that_breaks_a_rule_says_why_and_the_turn_goes_on() {
    // Given a flow with an assertion and a locked step
    let traced = traced(DangerousLabels::default());
    let retargeted = |path| json!([{"op": "replace", "path": path, "value": {"id": "other"}}]);

    for (operations, refusal) in [
        (
            retargeted("/steps/{id=s2}/assertVisible/selector"),
            "Step `s2` is locked or an assertion",
        ),
        (
            retargeted("/steps/{id=s3}/tapOn/selector"),
            "Step `s3` is locked or an assertion",
        ),
        // A step of another flow isn't one of this one's.
        (
            retargeted("/steps/{id=s9}/tapOn/selector"),
            "No step has the id s9",
        ),
    ] {
        // When a patch breaks a rule
        let output = call(
            &traced,
            "propose_patch",
            json!({"operations": operations, "reason": "Changed"}),
        )
        .await;

        // Then the agent is told which
        assert!(output.is_error);
        assert!(output.text.contains(refusal), "{}", output.text);
    }
    // And the turn goes on
    assert_eq!(traced.tools.take_turn_end(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_intent_ends_the_turn_and_is_in_the_trace() {
    // Given a session's tools
    let traced = traced(DangerousLabels::default());

    // When the intent is reported unreachable
    call(
        &traced,
        "report_unreachable",
        json!({"tried": "The button does nothing"}),
    )
    .await;

    // Then the turn ends, and the trace holds it
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(TurnEnd::Unreachable {
            tried: "The button does nothing".to_owned()
        })
    );
    assert_eq!(traced.recorder.trace().entries().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dangerous_label_cant_be_confirmed() {
    // Given a screen with a dangerous button
    let traced = traced(DangerousLabels::new(["Delete"]));
    let tools = traced.tools.heal_tools(check()).unwrap();
    let screen = traced.screen().await;
    let tap = tools.iter().find(|tool| tool.name == "tap").unwrap();

    // When it's tapped
    let output = tap
        .call_text(&json!({"ref": ref_of(&screen, "Delete")}).to_string())
        .await
        .unwrap();

    // Then it's refused, with no way to ask
    assert!(output.is_error);
    assert!(
        output.text.contains("nobody can confirm"),
        "{}",
        output.text
    );
    assert!(!output.text.contains("ask_user"));
}
