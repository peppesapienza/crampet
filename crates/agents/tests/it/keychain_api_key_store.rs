//! The real Keychain, under a service of its own that each test
//! removes. Behind `CRAMPET_E2E=1` as the simulator suites are: a CI runner may have no unlocked
//! login Keychain, and a write then fails or waits for a prompt.
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-agents --test it keychain --run-ignored all

use crampet_agents::{ApiKeyStore, KeychainApiKeyStore};

fn enabled() -> bool {
    std::env::var("CRAMPET_E2E").as_deref() == Ok("1")
}

fn store() -> KeychainApiKeyStore {
    KeychainApiKeyStore::new(format!(
        "dev.crampet.tests.{}",
        uuid::Uuid::new_v4().to_string().to_uppercase()
    ))
}

/// Removes the test's item even when an assertion fails.
struct Removing(KeychainApiKeyStore);

impl Drop for Removing {
    fn drop(&mut self) {
        let _ = self.0.remove();
    }
}

#[test]
#[ignore = "needs the login Keychain: CRAMPET_E2E=1"]
fn a_key_is_saved_replaced_and_removed() {
    if !enabled() {
        return;
    }
    // Given a store with no key
    let store = Removing(store());
    assert_eq!(store.0.key().unwrap(), None);

    // When / Then a key is saved, replaced and removed, reading back each time
    store.0.save("sk-ant-first").unwrap();
    assert_eq!(store.0.key().unwrap().as_deref(), Some("sk-ant-first"));
    store.0.save("sk-ant-second").unwrap();
    assert_eq!(store.0.key().unwrap().as_deref(), Some("sk-ant-second"));
    store.0.remove().unwrap();
    assert_eq!(store.0.key().unwrap(), None);
}

#[test]
#[ignore = "needs the login Keychain: CRAMPET_E2E=1"]
fn removing_nothing_is_fine() {
    if !enabled() {
        return;
    }
    // Given a store with no key
    let store = store();

    // When / Then removing it succeeds
    store.remove().unwrap();
}
