use crampet_device::ElementRef;
use crampet_device::trace::Kind;
use crampet_primitives::CrampetError;
use serde::Deserialize;

use super::device::{DeviceTools, describe, ref_schema};
use super::tool::{AgentTool, ToolOutput};

#[derive(Deserialize)]
struct FillSecret {
    r#ref: String,
    name: String,
}

impl DeviceTools {
    /// `fill_secret`: the value is resolved here, in the tool layer, and typed like `fill`'s
    /// text. It is never in the arguments, a result or an error the agent sees (boundary 7): the
    /// session redacts it through `scope`, where it is added before the device is touched so a
    /// driver error that quotes what was typed is covered too.
    pub(crate) fn fill_secret_tool(&self) -> Result<Option<AgentTool>, CrampetError> {
        let Some(secrets) = self.secrets().cloned() else {
            return Ok(None);
        };
        self.tool(
            "fill_secret",
            "Replaces the text of a text field (by ref from the most recent screen) with the \
             secret `name` (a name from the project's secrets, such as `PASSWORD`); you never \
             see its value. It focuses the field itself. Returns the screen once it settles.",
            &ref_schema(
                r#","name":{"type":"string","pattern":"^[A-Za-z_][A-Za-z0-9_]*$"}"#,
                Some("name"),
            ),
            move |tools, arguments: FillSecret| {
                let secrets = secrets.clone();
                async move {
                    let r#ref = ElementRef::from_raw(arguments.r#ref);
                    let value = secrets.secret(&arguments.name).await?;
                    tools.scope().add(value.clone(), &arguments.name);
                    let kind = Kind::FillSecret {
                        name: arguments.name.clone(),
                    };
                    let report = tools
                        .traced_on(
                            kind,
                            Some(r#ref.clone()),
                            tools.session().fill(&r#ref, &value),
                        )
                        .await?;
                    Ok(ToolOutput::text(format!(
                        "Filled {ref} with ${{secrets.{}}}. {}",
                        arguments.name,
                        describe(&report)
                    )))
                }
            },
        )
        .map(Some)
    }
}
