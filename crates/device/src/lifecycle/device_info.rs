use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use crampet_primitives::SystemService;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::DeviceLocale;

/// Identifies one device for the adapter that owns it (a simulator UDID on iOS, an adb serial on
/// Android). Opaque to everything above the adapter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for DeviceId {
    fn from(raw: &str) -> Self {
        Self::new(raw)
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceState {
    Shutdown,
    Booting,
    Booted,
    ShuttingDown,
    Unknown,
}

/// A dotted OS version (`27`, `27.0`, `26.5.1`). Missing components compare as zero, for
/// equality and hashing too. Encoded as its string.
#[derive(Debug, Clone)]
pub struct OsVersion {
    pub components: Vec<u64>,
}

impl OsVersion {
    pub fn new(components: Vec<u64>) -> Self {
        Self { components }
    }

    /// Parses `27.0`; `None` for anything that isn't dot-separated non-negative integers.
    pub fn parse(description: &str) -> Option<Self> {
        description
            .split('.')
            // Swift's `Int(_:)` takes a sign: `+1` is 1, and `-0` is 0.
            .map(|part| part.parse::<i64>().ok().and_then(|n| u64::try_from(n).ok()))
            .collect::<Option<Vec<u64>>>()
            .map(Self::new)
    }

    /// Whether this (a device's) version satisfies a requested one, which only constrains the
    /// components it names: `27.1` satisfies `27`; `27` and `27.0.1` satisfy `27.0`; `27.1`
    /// doesn't.
    pub fn matches(&self, requested: &OsVersion) -> bool {
        requested
            .components
            .iter()
            .enumerate()
            .all(|(index, value)| self.component(index) == *value)
    }

    fn component(&self, index: usize) -> u64 {
        self.components.get(index).copied().unwrap_or(0)
    }
}

impl FromStr for OsVersion {
    type Err = String;

    fn from_str(description: &str) -> Result<Self, Self::Err> {
        Self::parse(description).ok_or_else(|| format!("Not an OS version: {description}"))
    }
}

impl fmt::Display for OsVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.components.iter().map(u64::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

impl Ord for OsVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        let count = self.components.len().max(other.components.len());
        (0..count)
            .map(|index| self.component(index).cmp(&other.component(index)))
            .find(|ordering| ordering.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for OsVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for OsVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for OsVersion {}

impl Hash for OsVersion {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let end = self
            .components
            .iter()
            .rposition(|&c| c != 0)
            .map_or(0, |last| last + 1);
        self.components[..end].hash(state);
    }
}

impl Serialize for OsVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for OsVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: DeviceId,
    /// The device's own name, e.g. `iPhone 17` or `Crampet iPhone 17 (iOS 27)`.
    pub name: String,
    /// The hardware it simulates, as the platform names it: `iPhone 17`. What a spec matches.
    pub model: String,
    /// OS family of the runtime, e.g. `iOS`.
    pub os_name: String,
    pub os_version: OsVersion,
    pub state: DeviceState,
    /// `false` when the device exists but can't be used (e.g. its runtime is missing).
    pub is_available: bool,
}

impl DeviceInfo {
    /// An available device whose model is its name; set `model` and `is_available` otherwise.
    pub fn new(
        id: DeviceId,
        name: impl Into<String>,
        os_name: impl Into<String>,
        os_version: OsVersion,
        state: DeviceState,
    ) -> Self {
        let name = name.into();
        Self {
            id,
            model: name.clone(),
            name,
            os_name: os_name.into(),
            os_version,
            state,
            is_available: true,
        }
    }
}

/// Which device a session wants: an explicit id, or a model with an optional OS version.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<DeviceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<OsVersion>,
    /// The language and region the device must run in; booting sets it when it differs (D29).
    pub locale: DeviceLocale,
    /// The services a device of `model` goes without (D84): when there are any, it's one the
    /// lifecycle created for that, never the user's. An `id`'s device stays as it is.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub services_off: BTreeSet<SystemService>,
}

impl DeviceSpec {
    /// A model name (`iPhone 17`), optionally pinned to an OS version (`27` or `27.0`).
    pub fn model(model: impl Into<String>, os_version: Option<OsVersion>) -> Self {
        Self {
            id: None,
            model: Some(model.into()),
            os_version,
            locale: DeviceLocale::standard(),
            services_off: BTreeSet::new(),
        }
    }

    pub fn id(id: DeviceId) -> Self {
        Self {
            id: Some(id),
            model: None,
            os_version: None,
            locale: DeviceLocale::standard(),
            services_off: BTreeSet::new(),
        }
    }

    #[must_use]
    pub fn with_locale(mut self, locale: DeviceLocale) -> Self {
        self.locale = locale;
        self
    }

    #[must_use]
    pub fn without_services(mut self, off: BTreeSet<SystemService>) -> Self {
        self.services_off = off;
        self
    }

    /// Picks the device to use, or `None` when none matches: an explicit id must match exactly;
    /// otherwise the available devices of this model (and OS version, if given), preferring one
    /// already booted, then the newest OS, then the smallest id so the choice is stable.
    pub fn select<'a>(&self, devices: &'a [DeviceInfo]) -> Option<&'a DeviceInfo> {
        if let Some(id) = &self.id {
            return devices
                .iter()
                .find(|device| device.id == *id && device.is_available);
        }
        devices
            .iter()
            .filter(|device| {
                device.is_available
                    && Some(&device.model) == self.model.as_ref()
                    && self
                        .os_version
                        .as_ref()
                        .is_none_or(|requested| device.os_version.matches(requested))
            })
            .min_by(|lhs, rhs| {
                let booted = |device: &DeviceInfo| device.state == DeviceState::Booted;
                booted(rhs)
                    .cmp(&booted(lhs))
                    .then_with(|| rhs.os_version.cmp(&lhs.os_version))
                    .then_with(|| lhs.id.0.cmp(&rhs.id.0))
            })
    }
}

/// For messages: `id <udid>`, `"iPhone 17"` or `"iPhone 17" on OS 26`.
impl fmt::Display for DeviceSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(id) = &self.id {
            return write!(f, "id {id}");
        }
        write!(f, "\"{}\"", self.model.as_deref().unwrap_or(""))?;
        if let Some(os_version) = &self.os_version {
            write!(f, " on OS {os_version}")?;
        }
        Ok(())
    }
}
