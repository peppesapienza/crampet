// Agents adapter (module CrampetAgents): runs agents on the Claude Code CLI. The only module that
// spawns `claude` or talks to an LLM.
// - ClaudeCode/: `ClaudeCodeCLI` runs one `claude -p` per turn and reports `ClaudeCodeEvent`s
//   (ADR-0007, ADR-0012).
// - AgentBackend: what a role runs a turn on (`ClaudeCodeCLI`; tests use a fake).
// - Roles/: `AgentRole`, each role's default model, system prompt and output schema (`Prompts/`),
//   and the role implementations (`PlannerAgent`, `OperatorAgent`, `SynthesisReviewerAgent`).
// See docs/06-agents.md.
