//! The bytes on the wire (docs/08-interfaces.md §1): `crampet_primitives::json`'s, with slashes
//! escaped, as `contracts/driver/` records them for both sides.

use crampet_primitives::json::{self, Slashes};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// `value` as a request's or response's body.
pub fn encode(value: &impl Serialize) -> Result<Vec<u8>, serde_json::Error> {
    json::to_string(value, Slashes::Escaped).map(String::into_bytes)
}

/// `T` from a body; unknown keys are ignored.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(bytes)
}
