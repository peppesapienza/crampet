// Agents adapter (module CrampetAgents): runs agents on the Claude Code CLI. The only module that
// spawns `claude` or talks to an LLM.
// - ClaudeCode/: `ClaudeCodeCLI` runs one `claude -p` per turn and reports `ClaudeCodeEvent`s
//   (ADR-0007, ADR-0012).
// - Roles/: `AgentRole`, each role's default model and system prompt (`Prompts/`).
// See docs/06-agents.md.
