// Secrets adapter (module CrampetSecrets): implements the Projects context's `SecretProvider` port
// with `EnvSecretProvider` (`CRAMPET_SECRET_<NAME>`, CI) and `SecretsFile` (the project's
// gitignored `.crampet/secrets.env`), chained by `ProjectSecrets` (D39).
// Depends on CrampetPrimitives and CrampetProjects; Linux-buildable. See docs/02-architecture.md.
