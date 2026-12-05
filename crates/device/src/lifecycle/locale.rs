use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

/// The language and region a device runs in, as a locale identifier (`en_US`, `pt_BR`). Every
/// run pins it (default `en_US`, D29), so screen text, and with it selectors and interruption
/// titles, doesn't depend on the host's settings. On iOS a change takes a reboot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct DeviceLocale(String);

impl DeviceLocale {
    /// `None` unless `raw` is a language code (two or three lowercase letters), optionally
    /// followed by `_` and a script or region (`zh_Hans_CN`, `es_419`). `-` is read as `_`, so
    /// `de-DE` is `de_DE`.
    pub fn new(raw: &str) -> Option<Self> {
        let identifier = raw.replace('-', "_");
        let mut parts = identifier.split('_');
        let language = parts.next()?;
        let valid = (2..=3).contains(&language.chars().count())
            && language.chars().all(|c| c.is_ascii_lowercase())
            && parts
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()));
        valid.then_some(Self(identifier))
    }

    /// US English: Crampet's default.
    pub fn standard() -> Self {
        Self("en_US".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The language as a BCP 47 tag, for the device's language list: `en-US`.
    pub fn language_tag(&self) -> String {
        self.0.replace('_', "-")
    }
}

impl Default for DeviceLocale {
    fn default() -> Self {
        Self::standard()
    }
}

impl fmt::Display for DeviceLocale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for DeviceLocale {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::new(&raw)
            .ok_or_else(|| serde::de::Error::custom(format!("not a locale identifier: {raw}")))
    }
}
