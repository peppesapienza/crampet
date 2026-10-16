// Persistence adapter (module CrampetPersistence): GRDB-backed repositories, a checkout's `.crampet`
// folder (`ProjectFolder`), the artifact store and NDJSON event logs. Flow files and event logs stay
// the source of truth; `crampet.sqlite` (`IndexStore`) is a rebuildable index (D37). See
// docs/02-architecture.md §5.
