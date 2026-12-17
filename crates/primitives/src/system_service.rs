//! The parts of the OS a device can go without.

use serde::{Deserialize, Serialize};

use crate::keyword::keywords;

/// A group of the OS's background services that apps rarely need and a project can turn off on its
/// simulator, for a faster start and less memory (D84). Which processes each one is belongs to the
/// platform's adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SystemService {
    Widgets,
    Siri,
    Spotlight,
    Icloud,
    Push,
    Store,
    Contacts,
    Web,
    ScreenTime,
    Health,
    Photos,
    Maps,
    Messages,
    Nearby,
    Diagnostics,
    Management,
    Other,
}

keywords!(SystemService {
    Widgets => "widgets",
    Siri => "siri",
    Spotlight => "spotlight",
    Icloud => "icloud",
    Push => "push",
    Store => "store",
    Contacts => "contacts",
    Web => "web",
    ScreenTime => "screenTime",
    Health => "health",
    Photos => "photos",
    Maps => "maps",
    Messages => "messages",
    Nearby => "nearby",
    Diagnostics => "diagnostics",
    Management => "management",
    Other => "other",
});

impl SystemService {
    pub fn title(self) -> &'static str {
        match self {
            Self::Widgets => "Widgets and wallpaper",
            Self::Siri => "Siri and Apple Intelligence",
            Self::Spotlight => "Spotlight",
            Self::Icloud => "iCloud and Apple Account",
            Self::Push => "Push notifications",
            Self::Store => "App Store and Apple Pay",
            Self::Contacts => "Contacts, Calendar and Mail",
            Self::Web => "Universal links and Safari sync",
            Self::ScreenTime => "Screen Time and Family Sharing",
            Self::Health => "Health, Home and Fitness",
            Self::Photos => "Photos",
            Self::Maps => "Maps, News, Weather and games",
            Self::Messages => "Messages and FaceTime",
            Self::Nearby => "AirDrop, CarPlay and Apple Watch",
            Self::Diagnostics => "Analytics and DeviceCheck",
            Self::Management => "Device management",
            Self::Other => "App Intents, App Clips and the rest",
        }
    }

    /// What an app under test loses without it.
    pub fn needed_for(self) -> &'static str {
        match self {
            Self::Widgets => "Widgets and Live Activities",
            Self::Siri => "Siri, speech features and on-device models",
            Self::Spotlight => "Search results, and Recents in the file picker",
            Self::Icloud => "CloudKit, iCloud Keychain and Sign in with Apple",
            Self::Push => "Registering for remote notifications",
            Self::Store => "In-app purchases, StoreKit tests and Apple Pay",
            Self::Contacts => "The contacts, calendar and reminders pickers and data",
            Self::Web => "Universal links, web push and Safari's history",
            Self::ScreenTime => "The Screen Time and Family Controls APIs",
            Self::Health => "HealthKit and HomeKit",
            Self::Photos => "The photo picker and the photo library",
            Self::Maps => "Map snapshots, weather data and game controllers",
            Self::Messages => "CallKit, iMessage and FaceTime",
            Self::Nearby => "AirDrop, Handoff, CarPlay and Watch connectivity",
            Self::Diagnostics => "DeviceCheck and App Attest",
            Self::Management => "Configuration profiles and managed devices",
            Self::Other => "Shortcuts, App Clips and downloaded system assets",
        }
    }
}
