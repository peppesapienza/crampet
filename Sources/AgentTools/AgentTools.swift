// Agent tools adapter (module CrampetAgentTools): the MCP endpoint agents use to act on a device.
// - Hosting/: `AgentToolServer`, one MCP server per tool session at http://127.0.0.1:<port>/mcp/<id>
//   with its own bearer token, on CrampetHTTP and the SDK's stateless HTTP transport (ADR-0011).
// - Tools/: `AgentTool` (name, JSON Schema, code) and `ToolOutput`. The device tools
//   (observe/tap/fill/fill_secret/…), guards and trace recording are built on these in M2.
// Depends on CrampetPrimitives, CrampetDevice, CrampetProjects, CrampetHTTP and the MCP Swift SDK.
// See docs/06-agents.md §2 and docs/08-interfaces.md §2.
