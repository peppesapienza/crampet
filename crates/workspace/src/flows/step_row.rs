//! `StepRow.swift`.

use crampet_flows::Step;
use crampet_flows::{Action, AlertResponse, AppLaunch, Grade, Mode, StepId};
use crampet_primitives::Keyword;

/// One step as the structured view shows it: its intent, action, selector and grade.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StepRow {
    pub id: StepId,
    pub intent: String,
    /// The action's key in a flow file, e.g. `tapOn`.
    pub action: String,
    /// What the action carries besides a selector: typed text, an expected value, a called flow.
    pub detail: Option<String>,
    /// As a flow file writes it.
    pub selector: Option<String>,
    pub fallbacks: Vec<String>,
    pub grade: Option<Grade>,
    pub is_locked: bool,
    pub is_optional: bool,
    pub note: Option<String>,
}

impl StepRow {
    pub fn new(step: &Step) -> Self {
        Self {
            id: step.id.clone(),
            intent: step.intent.clone(),
            action: step.action.kind().as_str().to_owned(),
            detail: detail(&step.action),
            selector: step.action.selector().map(ToString::to_string),
            fallbacks: step
                .action
                .target()
                .map_or_default(|t| t.fallbacks.iter().map(ToString::to_string).collect()),
            grade: step.grade(),
            is_locked: step.is_locked,
            is_optional: step.is_optional,
            note: step.note.clone(),
        }
    }
}

fn detail(action: &Action) -> Option<String> {
    match action {
        Action::LaunchApp(launch) => summary(launch),
        Action::InputText(input) => Some(if input.mode == Mode::default() {
            format!("\"{}\"", input.text)
        } else {
            format!("\"{}\" ({})", input.text, input.mode.as_str())
        }),
        Action::ScrollUntilVisible(scroll) => Some(format!(
            "{}, at most {} times",
            scroll.direction.as_str(),
            scroll.max_scrolls
        )),
        Action::WaitFor(wait) => Some(wait.state.as_str().to_owned()),
        Action::AssertText(assertion) => Some(assertion.expected.to_string()),
        Action::HandleAlert(response) => Some(match response {
            AlertResponse::Accept => "accept".to_owned(),
            AlertResponse::Dismiss => "dismiss".to_owned(),
            AlertResponse::Tap(button) => format!("tap \"{button}\""),
        }),
        Action::RunFlow(call) => {
            // `vars` is a `BTreeMap`, so sorted by name.
            let parts = std::iter::once(call.reference.to_string()).chain(
                call.vars
                    .iter()
                    .map(|(key, value)| format!("{key}={value}")),
            );
            Some(parts.collect::<Vec<_>>().join(" "))
        }
        Action::TapOn(_)
        | Action::HideKeyboard
        | Action::AssertVisible(_)
        | Action::AssertNotVisible(_) => None,
    }
}

fn summary(launch: &AppLaunch) -> Option<String> {
    let arguments = (!launch.arguments.is_empty()).then(|| {
        launch
            .arguments
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    });
    let parts: Vec<String> = [
        launch.clear_state.then(|| "clear state".to_owned()),
        arguments,
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}
