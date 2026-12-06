use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use crampet_primitives::SecretRedaction;

/// The secrets one tool session has resolved, by name (boundary 7). `fill_secret` adds to it,
/// and `AgentToolServer` redacts every result of the session through it, whichever tool returned
/// it. Anything else that records the session (`TraceRecorder`, the authoring event log) must
/// redact through the same scope: clones share it. Printing it shows the names, never the values.
#[derive(Clone, Default)]
pub struct SecretScope {
    values: Arc<Mutex<HashMap<String, String>>>,
}

impl SecretScope {
    /// `known`: secrets to redact from the start, by name. A session that knows which secrets it
    /// may use (an authoring plan's) passes them, so a value the app shows before the agent's
    /// first `fill_secret` is redacted from the trace too.
    pub fn new(known: HashMap<String, String>) -> Self {
        Self {
            values: Arc::new(Mutex::new(known)),
        }
    }

    /// The secrets resolved so far, by name: what `Snapshot::redacting_secrets` takes. A copy, so
    /// read it again for each thing you redact.
    pub fn resolved(&self) -> HashMap<String, String> {
        self.lock().clone()
    }

    pub fn redaction(&self) -> SecretRedaction {
        SecretRedaction::new(self.lock().iter())
    }

    /// Whether `other` is this scope, not a copy of its names.
    pub fn is(&self, other: &SecretScope) -> bool {
        Arc::ptr_eq(&self.values, &other.values)
    }

    /// Only the tool layer resolves a secret, so only it adds one.
    pub(crate) fn add(&self, value: String, name: &str) {
        self.lock().insert(name.to_owned(), value);
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.lock().keys().cloned().collect();
        names.sort();
        names
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Display for SecretScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretScope({})", self.names().join(", "))
    }
}

impl fmt::Debug for SecretScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
