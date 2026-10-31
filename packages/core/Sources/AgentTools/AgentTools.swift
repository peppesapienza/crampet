// Agent tools adapter (module CrampetAgentTools): the MCP endpoint agents use to act on a device.
// - Hosting/: `AgentToolServer`, one MCP server per tool session with its own bearer token (ADR-0011)
//   and `SecretScope`, which redacts every result of the session.
// - Tools/: `AgentTool` and `ToolOutput`; the device tools, guards and trace recording build on them.
// See docs/06-agents.md §2 and docs/08-interfaces.md §2.
