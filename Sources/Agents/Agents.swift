// Agents adapter (module CrampetAgents): runs agents on the Claude Code CLI. The only module that
// spawns `claude` or talks to an LLM.
// - ClaudeCode/: `ClaudeCodeBackend` (one `claude --bare -p` per turn, ADR-0007), `ClaudeCodeTurn`
//   (prompt, system prompt, model, MCP tools, output schema), `ClaudeCodeEvent` (stream-json) and
//   `ClaudeCodeConfiguration` (executable, Crampet's own CLAUDE_CONFIG_DIR, credentials).
// Later: `AgentBackend`, prompts, and the role implementations of the Authoring and Healing ports.
// Depends on CrampetPrimitives, CrampetProcesses, CrampetFlows, CrampetDevice, CrampetAuthoring and
// CrampetHealing. See docs/06-agents.md.
