// Healing context (module CrampetHealing, core domain): the `HealProposal` aggregate, triage, `HealPolicy`
// and patch invariants (never touch locked or assertion steps). Defines the `Triager`, `Healer` and
// `ProposalRepository` ports. Depends on CrampetPrimitives, CrampetFlows, CrampetDevice and CrampetExecution.
// See docs/07-healing.md.
