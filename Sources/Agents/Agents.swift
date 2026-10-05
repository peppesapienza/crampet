// Agents adapter (module CrampetAgents): runs agents on the Claude Code CLI. The only module that
// spawns `claude` or talks to an LLM.
// - ClaudeCode/: `ClaudeCodeCLI` runs one `claude -p` per turn (ADR-0007; `--bare` unless it's
//   the user's Claude login, ADR-0012). It's set up with a `.Configuration` (executable, Crampet's
//   own CLAUDE_CONFIG_DIR, credentials), runs a `.Turn` (prompt, system prompt, model, MCP tools,
//   output schema) and reports `ClaudeCodeEvent`s (stream-json, decoded in
//   `ClaudeCodeEvent+Decoding`) ending in a `ClaudeCodeResult`, or a `.LoginStatus`. Shared
//   values: `ClaudeModel`, `JSONValue`.
// - Roles/: `AgentRole`, each role's default model and system prompt (`Prompts/`).
// Later: `AgentBackend` and the role implementations of the Authoring and Healing ports.
// Depends on CrampetPrimitives, CrampetProcesses, CrampetFlows, CrampetDevice, CrampetAuthoring and
// CrampetHealing. See docs/06-agents.md.
