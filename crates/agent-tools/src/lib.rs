//! The agent tools adapter (#300): the MCP endpoint agents act on a device through
//! (docs/06-agents.md §2, docs/08-interfaces.md §2).
//!
//! - `hosting`: `AgentToolServer`, one MCP server per tool session with its own path and bearer
//!   token (ADR-0011), on rmcp's stateless JSON transport over crampet-http; `SecretScope`, which
//!   redacts every result of a session; `ToolBudget`; `TraceRecorder`.
//! - `tools`: `AgentTool` and `ToolOutput`; the device tools, their guards and trace recording;
//!   the Healer's `propose_patch` and `report_unreachable`.
//!
//! Each tool's name, description, JSON schema and result text are the Swift build's, character
//! for character (13 §2).

mod base64;
mod hosting;
mod tools;

pub use hosting::budget::{Limit, ToolBudget};
pub use hosting::recorder::{ScreenLeft, TraceRecorder};
pub use hosting::scope::SecretScope;
pub use hosting::server::{AgentToolServer, ToolEndpoint};
pub use tools::dangerous::DangerousLabels;
pub use tools::device::{DeviceTools, DeviceToolsOptions, TurnEnd};
pub use tools::heal::PatchCheck;
pub use tools::relauncher::{AppRelauncher, LifecycleRelauncher};
pub use tools::tool::{AgentTool, ToolImage, ToolOutput};
