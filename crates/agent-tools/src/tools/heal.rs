//! The two ends of a Healer's turn: `propose_patch` and `report_unreachable`.

use std::sync::Arc;
use std::time::SystemTime;

use crampet_device::trace::Entry;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;
use serde_json::Value;

use super::device::{DeviceTools, TurnEnd};
use super::tool::{AgentTool, ToolOutput};

/// The host's check of a proposed patch, given its JSON Patch operations (an array): why it's
/// refused, in words for the agent. The host owns the rules of a repair, which these tools don't
/// know.
pub type PatchCheck = Arc<dyn Fn(&Value) -> Result<(), String> + Send + Sync>;

#[derive(Deserialize)]
struct ProposePatch {
    operations: Value,
    reason: String,
}

#[derive(Deserialize)]
struct ReportUnreachable {
    tried: String,
}

impl DeviceTools {
    /// `propose_patch`: ends the turn when `check` takes the patch; otherwise the agent is told
    /// why and goes on.
    pub(crate) fn propose_patch_tool(&self, check: PatchCheck) -> Result<AgentTool, CrampetError> {
        self.tool(
            "propose_patch",
            "Proposes the repair: `operations`, a JSON Patch on the flow, and `reason`, one or two \
             sentences on what changed in the app. Call it once the failing step's intent is done \
             and the app is where the next step expects it. A patch that a repair may not make is \
             an error that says why: fix it and call again. Once one is accepted, end your turn.",
            r#"{"type":"object","properties":{"operations":{"type":"array","minItems":1,"items":{"type":"object","properties":{"op":{"type":"string","enum":["add","remove","replace","move","copy","test"]},"path":{"type":"string"},"from":{"type":"string"},"value":{}},"required":["op","path"],"additionalProperties":false}},"reason":{"type":"string","minLength":1}},"required":["operations","reason"],"additionalProperties":false}"#,
            move |tools, arguments: ProposePatch| {
                let check = Arc::clone(&check);
                async move {
                    check(&arguments.operations).map_err(|refusal| {
                        CrampetError::new(
                            Code::InvalidArguments,
                            format!("The patch was refused: {refusal}"),
                        )
                    })?;
                    tools.end(TurnEnd::Proposed {
                        operations: arguments.operations,
                        reason: tools.scope().redaction().redacting(&arguments.reason),
                    });
                    Ok(ToolOutput::text("Proposed. End your turn now."))
                }
            },
        )
        .map(AgentTool::ending_turn)
    }

    /// `report_unreachable`: ends the turn with no repair. Recorded as a note, so the trace a
    /// person reads ends with what the agent saw.
    pub(crate) fn report_unreachable_tool(&self) -> Result<AgentTool, CrampetError> {
        self.tool(
            "report_unreachable",
            "Says the failing step's intent can't be reached: the app looks broken, or what the \
             step needs is gone. `tried` says what you tried and what you saw. A person reads it \
             as a bug report, and nothing is repaired. End your turn right after.",
            r#"{"type":"object","properties":{"tried":{"type":"string","minLength":1}},"required":["tried"],"additionalProperties":false}"#,
            |tools, arguments: ReportUnreachable| async move {
                let tried = tools.scope().redaction().redacting(&arguments.tried);
                if let Some(recorder) = tools.recorder() {
                    recorder.record(Entry::Note {
                        at: SystemTime::now(),
                        text: tried.clone(),
                    });
                }
                tools.end(TurnEnd::Unreachable { tried });
                Ok(ToolOutput::text("Recorded. End your turn now."))
            },
        )
        .map(AgentTool::ending_turn)
    }
}
