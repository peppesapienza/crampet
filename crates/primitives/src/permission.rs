//! A platform permission and its state.

use serde::{Deserialize, Serialize};

use crate::keyword::keywords;

/// A platform permission an app can be granted or denied before a run, so no permission prompt
/// interrupts a flow. Not every platform can set every one: unsupported ones fail with
/// `UNSUPPORTED` (the prompt is then handled in the flow, like any system alert).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    Calendar,
    Camera,
    Contacts,
    /// While the app is in use.
    Location,
    LocationAlways,
    MediaLibrary,
    Microphone,
    Motion,
    Notifications,
    /// Full access to the photo library.
    Photos,
    /// Adding photos only.
    PhotosAddOnly,
    Reminders,
    Siri,
}

keywords!(Permission {
    Calendar => "calendar",
    Camera => "camera",
    Contacts => "contacts",
    Location => "location",
    LocationAlways => "locationAlways",
    MediaLibrary => "mediaLibrary",
    Microphone => "microphone",
    Motion => "motion",
    Notifications => "notifications",
    Photos => "photos",
    PhotosAddOnly => "photosAddOnly",
    Reminders => "reminders",
    Siri => "siri",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Granted,
    Denied,
    /// Never asked: the app prompts on next use.
    NotDetermined,
}

keywords!(State { Granted => "granted", Denied => "denied", NotDetermined => "notDetermined" });
