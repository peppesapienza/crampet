// Primitives (module CrampetPrimitives): the few value types every context agrees on — typed IDs,
// `CrampetError`, `Platform`, `ArtifactRef`, `Cost`, geometry (`Point`, `Size`, `Rect`), and the UI
// vocabulary Device and Flows share (`Role`, `Permission`: snapshots and the lifecycle speak it,
// selectors and preconditions name it; D18). Value types only, no behaviour beyond what the value
// itself means; anything more belongs to a context.
// Depends on nothing. See docs/03-domain-model.md.
