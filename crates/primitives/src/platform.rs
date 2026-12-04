use serde::{Deserialize, Serialize};

use crate::keyword::keywords;

/// A platform apps under test run on. v1 runs iOS only; the others exist so formats and ports name
/// them from the start (ADR-0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Ios,
    Android,
    Web,
}

keywords!(Platform { Ios => "ios", Android => "android", Web => "web" });
