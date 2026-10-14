// YAML (module CrampetYAML, shared): strict reading and canonical writing of Crampet's own YAML files, the flow
// file and `crampet.yaml` (D17). Errors are located by file, line and column; the writer's scalars read back
// unchanged. The only module that imports Yams (ADR-0013); imported by the contexts whose published language is
// one of these files (Flows, Projects). Depends on CrampetPrimitives and Yams.
