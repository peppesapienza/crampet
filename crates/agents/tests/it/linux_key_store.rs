//! D78: the Linux credential store is the Secret Service. Where none answers (headless machines,
//! CI, this repo's Docker run), saving fails and says to use the environment variable. On a
//! desktop that has one, these save under a service of their own and remove it again.
#![cfg(target_os = "linux")]

use crampet_agents::{
    AgentSecretStore, ApiKeyStore, KeychainAgentSecretStore, KeychainApiKeyStore,
};
use crampet_primitives::error::Code;

fn service() -> String {
    format!("dev.crampet.tests.{}", uuid::Uuid::new_v4())
}

// On a tokio runtime, as Engine calls it: zbus would panic if the call stayed on its thread.
#[tokio::test]
async fn saving_the_key_works_or_names_the_environment_variable() {
    // Given a store under a service of its own
    let store = KeychainApiKeyStore::new(service());

    // When the key is saved
    let saved = store.save("sk-ant-test");

    // Then it reads back, or the error names the environment variable
    match saved {
        Ok(()) => {
            assert_eq!(store.key().unwrap().as_deref(), Some("sk-ant-test"));
            store.remove().unwrap();
        }
        Err(error) => {
            assert_eq!(error.code, Code::StorageFailed);
            let hint = error.hint.unwrap_or_default();
            assert!(hint.starts_with("Set ANTHROPIC_API_KEY"), "{hint}");
        }
    }
}

#[tokio::test]
async fn saving_a_secret_variable_works_or_names_it() {
    // Given a store under a service of its own
    let store = KeychainAgentSecretStore::new(service());

    // When a secret variable is saved
    let saved = store.save("token", "ANTHROPIC_AUTH_TOKEN");

    // Then it's removed again, or the error names the variable
    match saved {
        Ok(()) => store.remove("ANTHROPIC_AUTH_TOKEN").unwrap(),
        Err(error) => {
            assert_eq!(error.code, Code::StorageFailed);
            let hint = error.hint.unwrap_or_default();
            assert!(hint.starts_with("Set ANTHROPIC_AUTH_TOKEN"), "{hint}");
        }
    }
}
