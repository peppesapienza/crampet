//! `APIKeyStore.swift`'s ports. The Keychain stores aren't ported: they need a Keychain crate
//! ADR-0018 doesn't list (an owner call, reported with #299).

use crampet_primitives::CrampetError;

/// Where the app keeps the Anthropic API key agents authenticate with when the agent variables
/// have no `ANTHROPIC_API_KEY` (ADR-0012). Faked in tests.
pub trait ApiKeyStore: Send + Sync {
    /// The saved key, or `None`. `STORAGE_FAILED` when the store can't be read.
    fn key(&self) -> Result<Option<String>, CrampetError>;
    /// Replaces the saved key. `STORAGE_FAILED` when the store can't be written.
    fn save(&self, key: &str) -> Result<(), CrampetError>;
    /// Forgets the saved key; a store that has none is fine.
    fn remove(&self) -> Result<(), CrampetError>;
}

/// Where the values of agent variables set as secrets are kept (ADR-0017), by variable name.
/// Faked in tests.
pub trait AgentSecretStore: Send + Sync {
    fn value(&self, name: &str) -> Result<Option<String>, CrampetError>;
    fn save(&self, value: &str, name: &str) -> Result<(), CrampetError>;
    /// A name with no value is fine.
    fn remove(&self, name: &str) -> Result<(), CrampetError>;
}
