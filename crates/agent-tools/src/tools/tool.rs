use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use rmcp::model::{CallToolResult, ContentBlock, Tool};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tracing::debug;

type Call = Arc<
    dyn Fn(Map<String, Value>) -> Pin<Box<dyn Future<Output = ToolOutput> + Send>> + Send + Sync,
>;

/// A tool an agent can call: a `snake_case` name, a description, a JSON Schema for its arguments
/// and the code that runs it.
#[derive(Clone)]
pub struct AgentTool {
    pub name: String,
    pub description: String,
    /// Ends the agent's turn (`finish`, `ask_user`): still served once the budget is spent, so
    /// the agent can wrap up.
    pub ends_turn: bool,
    input_schema: Arc<Map<String, Value>>,
    call: Call,
}

impl fmt::Debug for AgentTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentTool")
            .field("name", &self.name)
            .field("ends_turn", &self.ends_turn)
            .finish_non_exhaustive()
    }
}

impl AgentTool {
    /// - `input_schema`: JSON Schema of the arguments object, as JSON text. Use
    ///   `"additionalProperties": false` so the model gets told about typos.
    /// - `run` gets the arguments decoded as `A`. An error it returns becomes an error result the
    ///   agent sees, not a protocol error.
    ///
    /// Fails with `INVALID_ARGS` when `input_schema` isn't a JSON object.
    pub fn new<A, F, Fut>(
        name: &str,
        description: &str,
        input_schema: &str,
        run: F,
    ) -> Result<Self, CrampetError>
    where
        A: DeserializeOwned + Send + 'static,
        F: Fn(A) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ToolOutput, CrampetError>> + Send + 'static,
    {
        let mut schema = serde_json::from_str::<Value>(input_schema).unwrap_or_default();
        // Sorted once here, as `.sortedKeys` prints it: the maps keep insertion order (GPUI turns
        // on `preserve_order`).
        schema.sort_all_objects();
        let Value::Object(schema) = schema else {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("The input schema of `{name}` isn't a JSON object"),
            ));
        };
        let run = Arc::new(run);
        let tool = name.to_owned();
        let call: Call = Arc::new(move |values| {
            let run = run.clone();
            let tool = tool.clone();
            Box::pin(async move {
                let arguments = match serde_json::from_value::<A>(Value::Object(values)) {
                    Ok(arguments) => arguments,
                    // Swift prints its `DecodingError` here; serde's words differ (#300).
                    Err(error) => {
                        debug!(tool = %tool, code = %Code::InvalidArguments, "tool arguments refused");
                        return ToolOutput::error(format!("Invalid arguments for {tool}: {error}"));
                    }
                };
                match run(arguments).await {
                    Ok(output) => output,
                    Err(error) => {
                        debug!(tool = %tool, code = %error.code, "tool failed");
                        ToolOutput::error(error.to_string())
                    }
                }
            })
        });
        Ok(Self {
            name: name.to_owned(),
            description: description.to_owned(),
            ends_turn: false,
            input_schema: Arc::new(schema),
            call,
        })
    }

    /// Calling it ends the agent's turn.
    #[must_use]
    pub fn ending_turn(mut self) -> Self {
        self.ends_turn = true;
        self
    }

    /// The arguments' JSON Schema, as pretty-printed JSON text with sorted keys, as Foundation's
    /// `JSONEncoder` prints it (`"key" : value`).
    pub fn input_schema_text(&self) -> String {
        let mut text = Vec::new();
        let mut serializer =
            serde_json::Serializer::with_formatter(&mut text, FoundationPretty::default());
        if serde::Serialize::serialize(&*self.input_schema, &mut serializer).is_err() {
            return "{}".to_owned();
        }
        String::from_utf8(text).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Calls the tool with `arguments`, a JSON object as text (empty means `{}`), the way an MCP
    /// client's call does, for hosts that aren't one (`crampet device`).
    ///
    /// Fails with `INVALID_ARGS` when `arguments` isn't a JSON object. Everything else, a tool's
    /// refusals included, comes back as the output.
    pub async fn call_text(&self, text: &str) -> Result<ToolOutput, CrampetError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(self.call(Map::new()).await);
        }
        let Ok(Value::Object(arguments)) = serde_json::from_str::<Value>(trimmed) else {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("The arguments of `{}` aren't a JSON object", self.name),
            )
            .with_hint(r#"Write them as {"ref":"e3"}, or leave them out"#));
        };
        Ok(self.call(arguments).await)
    }

    /// Calls the tool with arguments already parsed, as the MCP endpoint does.
    pub async fn call(&self, arguments: Map<String, Value>) -> ToolOutput {
        (self.call)(arguments).await
    }

    pub(crate) fn definition(&self) -> Tool {
        Tool::new(
            self.name.clone(),
            self.description.clone(),
            self.input_schema.clone(),
        )
    }
}

/// An image a tool returns.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ToolImage {
    pub data: Vec<u8>,
    /// e.g. `image/png`.
    pub mime_type: String,
}

impl fmt::Debug for ToolImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolImage")
            .field("bytes", &self.data.len())
            .field("mime_type", &self.mime_type)
            .finish()
    }
}

/// What a tool call returns to the agent: text, optionally an image, and whether it failed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ToolOutput {
    pub text: String,
    pub image: Option<ToolImage>,
    pub is_error: bool,
}

impl ToolOutput {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            image: None,
            is_error: false,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            text: message.into(),
            image: None,
            is_error: true,
        }
    }

    #[must_use]
    pub fn with_image(mut self, data: Vec<u8>, mime_type: impl Into<String>) -> Self {
        self.image = Some(ToolImage {
            data,
            mime_type: mime_type.into(),
        });
        self
    }

    /// With `redaction` applied to the text, which is all it can reach: an image is left as is.
    #[must_use]
    pub(crate) fn redacting(self, redaction: &SecretRedaction) -> Self {
        Self {
            text: redaction.redacting(&self.text),
            ..self
        }
    }

    /// The text, then the image; `isError` left out unless it's true, as Swift's server does.
    pub(crate) fn result(self) -> CallToolResult {
        let mut content = vec![ContentBlock::text(self.text)];
        if let Some(image) = self.image {
            content.push(ContentBlock::image(
                crate::base64::encode(&image.data),
                image.mime_type,
            ));
        }
        let mut result = if self.is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        };
        if !self.is_error {
            result.is_error = None;
        }
        result
    }
}

/// Foundation's `.prettyPrinted`: two-space indents, `" : "` after a key, and an empty object or
/// array as its brackets around an empty line.
#[derive(Default)]
struct FoundationPretty {
    indent: usize,
    has_value: bool,
}

impl FoundationPretty {
    fn newline_and_indent<W: ?Sized + io::Write>(&self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b"\n")?;
        for _ in 0..self.indent {
            writer.write_all(b"  ")?;
        }
        Ok(())
    }

    fn begin<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.indent += 1;
        self.has_value = false;
        writer.write_all(bracket)
    }

    fn end<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.indent -= 1;
        if !self.has_value {
            writer.write_all(b"\n")?;
        }
        self.newline_and_indent(writer)?;
        writer.write_all(bracket)
    }

    fn begin_value<W: ?Sized + io::Write>(&self, writer: &mut W, first: bool) -> io::Result<()> {
        if !first {
            writer.write_all(b",")?;
        }
        self.newline_and_indent(writer)
    }
}

impl serde_json::ser::Formatter for FoundationPretty {
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.begin(writer, b"[")
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.end(writer, b"]")
    }

    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.begin_value(writer, first)
    }

    fn end_array_value<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.begin(writer, b"{")
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.end(writer, b"}")
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.begin_value(writer, first)
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b" : ")
    }

    fn end_object_value<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_the_schema_as_foundation_does() {
        // Given a schema with unsorted keys, empty containers and a slash
        let tool = AgentTool::new::<Map<String, Value>, _, _>(
            "x",
            "",
            r#"{"type":"object","properties":{"b":{},"a":{"x":[],"y":[1,2],"p":"^e/"}}}"#,
            |_| async { Ok(ToolOutput::text("")) },
        )
        .unwrap();

        // When it's printed
        let printed = tool.input_schema_text();

        // Then it's what `JSONEncoder` with `.prettyPrinted, .sortedKeys,
        // .withoutEscapingSlashes` prints
        let expected = "{\n  \"properties\" : {\n    \"a\" : {\n      \"p\" : \"^e/\",\n      \
                        \"x\" : [\n\n      ],\n      \"y\" : [\n        1,\n        2\n      ]\n    \
                        },\n    \"b\" : {\n\n    }\n  },\n  \"type\" : \"object\"\n}";
        assert_eq!(printed, expected);
    }
}
