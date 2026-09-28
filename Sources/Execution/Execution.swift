// Execution context (module CrampetExecution, core domain): the `Run` aggregate, results, `Divergence`,
// the deterministic `Runner` and `SelectorMatcher` (selector × snapshot → element). Never calls an LLM.
// Depends on CrampetPrimitives, CrampetFlows and CrampetDevice. See docs/05-device-layer.md §1.1.
