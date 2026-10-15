// Persistence adapter (module CrampetPersistence): GRDB-backed repositories for the Flows, Execution and
// Healing ports, a checkout's `.crampet` folder (`ProjectFolder`), the artifact store and NDJSON event logs.
// Flow files and event logs stay the source of truth.
// Depends on CrampetPrimitives, CrampetFlows, CrampetDevice, CrampetExecution, CrampetHealing, CrampetProjects
// and GRDB. `crampet.sqlite` (`IndexStore`) is a rebuildable index (D37). See docs/02-architecture.md §5.
