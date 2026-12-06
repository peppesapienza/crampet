//! The agent stores adapters start from (`Adapters::ios`, `Adapters::none`), as Swift's fake
//! adapters' defaults: a key store in memory and a login shell exporting nothing, so an engine
//! made without `with_agent_stores` never touches the user's Keychain. `Adapters::live` gives the
//! real ones.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use crampet_agents::{AgentSecretStore, ApiKeyStore, LoginShellReading};
use crampet_primitives::CrampetError;

/// The API key and the secret variables in memory, gone with the engine.
#[derive(Debug, Default)]
pub(crate) struct MemoryKeyStore {
    key: Mutex<Option<String>>,
    secrets: Mutex<HashMap<String, String>>,
}

impl ApiKeyStore for MemoryKeyStore {
    fn key(&self) -> Result<Option<String>, CrampetError> {
        Ok(self
            .key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn save(&self, key: &str) -> Result<(), CrampetError> {
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = Some(key.to_owned());
        Ok(())
    }

    fn remove(&self) -> Result<(), CrampetError> {
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = None;
        Ok(())
    }
}

impl AgentSecretStore for MemoryKeyStore {
    fn value(&self, name: &str) -> Result<Option<String>, CrampetError> {
        Ok(self
            .secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned())
    }

    fn save(&self, value: &str, name: &str) -> Result<(), CrampetError> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), CrampetError> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name);
        Ok(())
    }
}

/// A login shell that exports nothing.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoLoginShell;

#[async_trait]
impl LoginShellReading for NoLoginShell {
    async fn agent_variables(&self, _refresh: bool) -> BTreeMap<String, String> {
        BTreeMap::new()
    }
}
