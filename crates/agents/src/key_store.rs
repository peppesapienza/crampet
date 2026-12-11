//! `APIKeyStore.swift`: the ports, and the stores on the OS's credential store through `keyring`
//! (ADR-0018): generic passwords in the login Keychain on macOS, the same items the Swift build
//! reads and writes, so either build sees what the other saved (#303). Credential Manager on
//! Windows, the Secret Service on Linux (D78).

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// What this OS calls the credential store, as a message names it (D82).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyStoreName {
    /// As in "saved in …".
    pub name: &'static str,
    /// As in "unlock …", when it can't be read.
    pub locked: &'static str,
}

impl KeyStoreName {
    pub const MACOS: Self = Self {
        name: "the Keychain",
        locked: "the login Keychain",
    };
    pub const LINUX: Self = Self {
        name: "the keyring",
        locked: "the keyring",
    };
    pub const WINDOWS: Self = Self {
        name: "Credential Manager",
        locked: "Credential Manager",
    };
    pub const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MACOS
    } else if cfg!(target_os = "windows") {
        Self::WINDOWS
    } else {
        Self::LINUX
    };
}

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

/// The key as a generic password in the user's login Keychain. The app that saved it reads it back
/// without a prompt; another program (the CLI) is asked by macOS first.
#[derive(Debug, Clone)]
pub struct KeychainApiKeyStore {
    keychain: KeychainPasswords,
}

impl KeychainApiKeyStore {
    pub const DEFAULT_SERVICE: &'static str = "dev.crampet.anthropic-api-key";

    /// `service` is the Keychain item's, which tests change to keep out of the user's.
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            keychain: KeychainPasswords {
                service: service.into(),
                what: "the API key",
                variable: Some("ANTHROPIC_API_KEY"),
                hint: format!(
                    "Unlock {}, or set ANTHROPIC_API_KEY instead",
                    KeyStoreName::CURRENT.locked
                ),
            },
        }
    }
}

impl Default for KeychainApiKeyStore {
    fn default() -> Self {
        Self::new(Self::DEFAULT_SERVICE)
    }
}

impl ApiKeyStore for KeychainApiKeyStore {
    fn key(&self) -> Result<Option<String>, CrampetError> {
        self.keychain.value("default")
    }

    fn save(&self, key: &str) -> Result<(), CrampetError> {
        self.keychain.save(key, "default")
    }

    fn remove(&self) -> Result<(), CrampetError> {
        self.keychain.remove("default")
    }
}

/// Each secret as a generic password in the login Keychain, its account the variable's name.
#[derive(Debug, Clone)]
pub struct KeychainAgentSecretStore {
    keychain: KeychainPasswords,
}

impl KeychainAgentSecretStore {
    pub const DEFAULT_SERVICE: &'static str = "dev.crampet.agent-variable";

    /// `service` is the Keychain items', which tests change to keep out of the user's.
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            keychain: KeychainPasswords {
                service: service.into(),
                what: "an agent variable",
                variable: None,
                hint: format!("Unlock {}, then try again", KeyStoreName::CURRENT.locked),
            },
        }
    }
}

impl Default for KeychainAgentSecretStore {
    fn default() -> Self {
        Self::new(Self::DEFAULT_SERVICE)
    }
}

impl AgentSecretStore for KeychainAgentSecretStore {
    fn value(&self, name: &str) -> Result<Option<String>, CrampetError> {
        self.keychain.value(name)
    }

    fn save(&self, value: &str, name: &str) -> Result<(), CrampetError> {
        self.keychain.save(value, name)
    }

    fn remove(&self, name: &str) -> Result<(), CrampetError> {
        self.keychain.remove(name)
    }
}

/// Generic passwords under one service, one per account, their values UTF-8.
#[derive(Debug, Clone)]
struct KeychainPasswords {
    service: String,
    /// "the API key", for error messages.
    what: &'static str,
    /// The env var that does without the store; `None` when it's the account's own name.
    variable: Option<&'static str>,
    hint: String,
}

impl KeychainPasswords {
    fn entry(&self, account: &str, action: &str) -> Result<keyring::Entry, CrampetError> {
        keyring::Entry::new(&self.service, account)
            .map_err(|error| self.failure(action, account, &error))
    }

    fn value(&self, account: &str) -> Result<Option<String>, CrampetError> {
        off_runtime(|| match self.entry(account, "read")?.get_password() {
            Ok(value) => Ok(Some(value)),
            // Swift's `String(data:encoding: .utf8)` gives `nil` for a value that isn't UTF-8.
            Err(keyring::Error::NoEntry | keyring::Error::BadEncoding(_)) => Ok(None),
            Err(error) => Err(self.failure("read", account, &error)),
        })
    }

    /// Replaces the item's value, or adds the item.
    fn save(&self, value: &str, account: &str) -> Result<(), CrampetError> {
        off_runtime(|| {
            self.entry(account, "save")?
                .set_password(value)
                .map_err(|error| self.failure("save", account, &error))
        })
    }

    fn remove(&self, account: &str) -> Result<(), CrampetError> {
        off_runtime(
            || match self.entry(account, "remove")?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => Err(self.failure("remove", account, &error)),
            },
        )
    }

    fn failure(&self, action: &str, account: &str, error: &keyring::Error) -> CrampetError {
        // A headless Linux machine has no Secret Service to unlock: the env var, which is read
        // first anyway (D39), is the way (D78).
        let hint = if cfg!(target_os = "linux") {
            let variable = self.variable.unwrap_or(account);
            format!(
                "Set {variable} in the environment instead: a headless machine or CI has no \
                 Secret Service to keep it"
            )
        } else {
            self.hint.clone()
        };
        CrampetError::new(
            Code::StorageFailed,
            format!(
                "Can't {action} {} in {}: {error}",
                self.what,
                KeyStoreName::CURRENT.name
            ),
        )
        .with_hint(hint)
    }
}

/// Runs a call into the credential store. On Linux it gets a thread of its own: zbus blocks on a
/// tokio runtime of its own, which panics on a thread that's already in one, as Engine's are.
fn off_runtime<T: Send>(call: impl FnOnce() -> T + Send) -> T {
    if !cfg!(target_os = "linux") {
        return call();
    }
    std::thread::scope(|scope| scope.spawn(call).join())
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_names_its_own_credential_store() {
        let named = |store: KeyStoreName| (store.name, store.locked);
        assert_eq!(
            named(KeyStoreName::MACOS),
            ("the Keychain", "the login Keychain")
        );
        assert_eq!(named(KeyStoreName::LINUX), ("the keyring", "the keyring"));
        assert_eq!(
            named(KeyStoreName::WINDOWS),
            ("Credential Manager", "Credential Manager")
        );
    }
}
