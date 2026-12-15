use std::time::SystemTime;

use crampet_device::trace::{Check, Entry, Finish, ProposedAssertion, Target};
use crampet_device::{ElementRef, Snapshot};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use serde::Deserialize;

use super::device::{DeviceTools, REF_PROPERTY, TurnEnd};
use super::tool::{AgentTool, ToolOutput};

#[derive(Deserialize)]
struct MarkStep {
    intent: String,
    assertions: Option<Vec<Assertion>>,
}

#[derive(Deserialize)]
struct AskUser {
    question: String,
}

#[derive(Deserialize)]
struct FinishArguments {
    summary: String,
    assertions: Option<Vec<Assertion>>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum CheckArgument {
    Visible,
    Text,
}

#[derive(Deserialize)]
struct Assertion {
    intent: String,
    r#ref: String,
    check: CheckArgument,
    text: Option<String>,
}

impl Assertion {
    /// This assertion on `screen`, the latest one, already redacted; its words through
    /// `redaction`. Fails with `INVALID_ARGS` when `ref` isn't an app element of `screen`, or a
    /// `text` check has no `text`.
    fn proposed(
        &self,
        screen: Option<&Snapshot>,
        redaction: &SecretRedaction,
    ) -> Result<ProposedAssertion, CrampetError> {
        let r#ref = ElementRef::from_raw(self.r#ref.clone());
        let Some(target) = screen.and_then(|screen| Target::of(&r#ref, screen.clone())) else {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("{ref} isn't on the latest screen"),
            )
            .with_hint(
                "Assert on a ref from the most recent screen, or call observe and finish again",
            ));
        };
        if target.fingerprint.is_system {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("{ref} is on a system surface, which flows can't check"),
            )
            .with_hint("Assert on an element of the app"));
        }
        let check = match (self.check, &self.text) {
            (CheckArgument::Visible, _) => Check::Visible,
            (CheckArgument::Text, Some(text)) => Check::Text {
                equals: redaction.redacting(text),
            },
            (CheckArgument::Text, None) => {
                return Err(CrampetError::new(
                    Code::InvalidArguments,
                    format!("The `text` check of {ref} has no `text`"),
                )
                .with_hint("Pass the text the element shows, exactly, or check `visible`"));
            }
        };
        Ok(ProposedAssertion {
            intent: redaction.redacting(&self.intent),
            check,
            target,
        })
    }

    /// Each of `assertions` on `screen`; the first bad one is the error, so nothing is recorded.
    fn all(
        assertions: Option<&[Self]>,
        screen: Option<&Snapshot>,
        redaction: &SecretRedaction,
    ) -> Result<Vec<ProposedAssertion>, CrampetError> {
        assertions
            .unwrap_or_default()
            .iter()
            .map(|assertion| assertion.proposed(screen, redaction))
            .collect()
    }
}

/// The `assertions` property of `finish` and `mark_step`: one schema for both.
fn assertions_property() -> String {
    format!(
        r#""assertions":{{"type":"array","items":{{"type":"object","properties":{{"intent":{{"type":"string","minLength":1}},"ref":{REF_PROPERTY},"check":{{"type":"string","enum":["visible","text"]}},"text":{{"type":"string"}}}},"required":["intent","ref","check"],"additionalProperties":false}}}}"#
    )
}

impl DeviceTools {
    /// `mark_step`: the actions since the last boundary are the plan step's
    /// (docs/06-agents.md §2). Only with a recorder, which is all it's for.
    pub(crate) fn mark_step_tool(&self) -> Result<Option<AgentTool>, CrampetError> {
        if self.recorder().is_none() {
            return Ok(None);
        }
        self.tool(
            "mark_step",
            "Declares the plan step you were doing done, after its last action: `intent` is that \
             step's, as the plan words it. Call it once per step, before starting the next. If \
             the step checks something, add `assertions` for it, on the screen it ends on: the \
             same as `finish`'s.",
            &format!(
                r#"{{"type":"object","properties":{{"intent":{{"type":"string","minLength":1}},{}}},"required":["intent"],"additionalProperties":false}}"#,
                assertions_property()
            ),
            |tools, arguments: MarkStep| async move {
                let redaction = tools.scope().redaction();
                let assertions = Assertion::all(
                    arguments.assertions.as_deref(),
                    tools.latest().as_ref(),
                    &redaction,
                )?;
                if let Some(recorder) = tools.recorder() {
                    recorder.record(Entry::StepBoundary {
                        at: SystemTime::now(),
                        intent: redaction.redacting(&arguments.intent),
                        assertions,
                    });
                }
                Ok(ToolOutput::text("Marked the step done."))
            },
        )
        .map(Some)
    }

    /// `ask_user`: ends the turn on a question, which the host shows the human; the answer is
    /// the next turn. Recorded as a note, so the trace reads the question before the reply.
    pub(crate) fn ask_user_tool(&self) -> Result<AgentTool, CrampetError> {
        self.tool(
            "ask_user",
            "Asks the user a question you can't answer from the plan or the screen: whether to \
             go ahead with a dangerous action, or which way to go when the app differs from the \
             plan. End your turn right after; the answer comes as the next message.",
            r#"{"type":"object","properties":{"question":{"type":"string","minLength":1}},"required":["question"],"additionalProperties":false}"#,
            |tools, arguments: AskUser| async move {
                let question = tools.scope().redaction().redacting(&arguments.question);
                if let Some(recorder) = tools.recorder() {
                    recorder.record(Entry::Note {
                        at: SystemTime::now(),
                        text: question.clone(),
                    });
                }
                tools.end(TurnEnd::Asked { question });
                Ok(ToolOutput::text("Asked. End your turn now."))
            },
        )
        .map(AgentTool::ending_turn)
    }

    /// `finish`, with the checks the agent proposes ending the flow with, each on an element of
    /// the latest screen (D68). A bad one is an error the agent can fix and call `finish` again
    /// with.
    pub(crate) fn finish_tool(&self) -> Result<AgentTool, CrampetError> {
        self.tool(
            "finish",
            "Ends the task with a one-sentence summary of what you did and what the screen shows \
             now, or of what blocked you. When the task is done, add `assertions`: the checks \
             that prove it, each on an element of the most recent screen by ref, `visible` or \
             `text` (the element's text is exactly `text`), with `intent` saying in words what \
             it checks. End your turn right after.",
            &format!(
                r#"{{"type":"object","properties":{{"summary":{{"type":"string"}},{}}},"required":["summary"],"additionalProperties":false}}"#,
                assertions_property()
            ),
            |tools, arguments: FinishArguments| async move {
                let redaction = tools.scope().redaction();
                let screen = tools.latest();
                let assertions = Assertion::all(
                    arguments.assertions.as_deref(),
                    screen.as_ref(),
                    &redaction,
                )?;
                let summary = redaction.redacting(&arguments.summary);
                let intents = assertions
                    .iter()
                    .map(|assertion| assertion.intent.clone())
                    .collect();
                if let Some(recorder) = tools.recorder() {
                    recorder.record(Entry::Finish(Finish {
                        at: SystemTime::now(),
                        summary: summary.clone(),
                        assertions,
                    }));
                }
                tools.end(TurnEnd::Finished {
                    summary,
                    assertions: intents,
                });
                Ok(ToolOutput::text("Recorded. End your turn now."))
            },
        )
        .map(AgentTool::ending_turn)
    }
}
