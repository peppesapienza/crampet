use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};

use crampet_primitives::SecretRedaction;

/// The secrets a driver has been given to type, as hashes under a key of its own: enough to see
/// that the next session hides them too, without keeping them between sessions (ADR-0020).
#[derive(Clone)]
pub(crate) struct SeenSecrets {
    key: RandomState,
    hashes: HashSet<u64>,
}

impl SeenSecrets {
    pub(crate) fn of(redaction: &SecretRedaction) -> Self {
        let key = RandomState::new();
        let hashes = hashes(&key, redaction);
        Self { key, hashes }
    }

    /// Whether `redaction` hides every one of them.
    pub(crate) fn are_all_in(&self, redaction: &SecretRedaction) -> bool {
        self.hashes.is_subset(&hashes(&self.key, redaction))
    }
}

fn hashes(key: &RandomState, redaction: &SecretRedaction) -> HashSet<u64> {
    redaction
        .exposed()
        .map(|(value, _)| key.hash_one(value))
        .collect()
}
