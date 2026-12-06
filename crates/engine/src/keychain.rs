//! What stands in for the Keychain stores (`KeychainAPIKeyStore`, `KeychainAgentSecretStore`)
//! until this build has them: they need a Keychain crate ADR-0018 doesn't list, an owner call
//! (#299, #301). Agents then sign in with the agent variables or the Claude login.

use async_trait::async_trait;
use std::collections::BTreeMap;

use crampet_agents::{AgentSecretStore, ApiKeyStore, LoginShellReading};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// Reads nothing and refuses to save. Reading says so, so Settings and `crampet auth status`
/// report it as a Keychain that can't be read (a key the Swift build saved isn't seen); removing
/// succeeds, as this build never stored anything there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnportedKeychain;

fn unported() -> CrampetError {
    CrampetError::new(
        Code::StorageFailed,
        "The Rust build can't use the Keychain yet",
    )
    .with_hint("Set the variable for this command instead, or use the Swift crampet to keep it")
}

impl ApiKeyStore for UnportedKeychain {
    fn key(&self) -> Result<Option<String>, CrampetError> {
        Err(unported())
    }

    fn save(&self, _key: &str) -> Result<(), CrampetError> {
        Err(unported())
    }

    fn remove(&self) -> Result<(), CrampetError> {
        Ok(())
    }
}

impl AgentSecretStore for UnportedKeychain {
    fn value(&self, _name: &str) -> Result<Option<String>, CrampetError> {
        Err(unported())
    }

    fn save(&self, _value: &str, _name: &str) -> Result<(), CrampetError> {
        Err(unported())
    }

    fn remove(&self, _name: &str) -> Result<(), CrampetError> {
        Ok(())
    }
}

/// A login shell that exports nothing: what adapters start from until given the real one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoLoginShell;

#[async_trait]
impl LoginShellReading for NoLoginShell {
    async fn agent_variables(&self, _refresh: bool) -> BTreeMap<String, String> {
        BTreeMap::new()
    }
}
