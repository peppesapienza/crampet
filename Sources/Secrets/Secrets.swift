// Secrets adapter (module CrampetSecrets): the values a run reads from outside the repo (D39, D40).
// `EnvironmentFile` is an environment's gitignored `.crampet/env/<name>.env`; `ProjectSecrets`
// implements the Projects context's `SecretProvider` port (`SECRET_<NAME>`, then the file), and
// `ProjectVariables` resolves `${vars.NAME}` (the env var `NAME`, then the file).
// Depends on CrampetPrimitives and CrampetProjects; Linux-buildable. See docs/02-architecture.md.
