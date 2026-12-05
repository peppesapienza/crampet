use serde::{Deserialize, Serialize};

/// How a device should look and behave before a run or a flow, so screenshots and recordings are
/// stable. `None` leaves a setting as it is; each takes effect at once. Locale isn't here: on iOS
/// it needs a reboot, so it's `DeviceSpec::locale`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_bar: Option<StatusBar>,
    /// Whether to switch off the OS's own prompts that no journey asks for and that the platform
    /// lets Crampet prevent (D28): on iOS, password `AutoFill`, whose "Save Password?" sheet
    /// follows a sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prevents_system_prompts: Option<bool>,
}

impl DeviceSettings {
    /// Light appearance and a clean status bar.
    pub fn standard() -> Self {
        Self {
            appearance: Some(Appearance::Light),
            status_bar: Some(StatusBar::clean()),
            prevents_system_prompts: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    Light,
    Dark,
}

/// Fixed status-bar values (iOS `simctl status_bar`, Android demo mode).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusBar {
    /// Shown as is, e.g. `9:41`.
    pub time: String,
    /// 0–100.
    pub battery_level: i64,
    pub battery_state: BatteryState,
    /// 0–3.
    pub wifi_bars: i64,
    /// 0–4.
    pub cellular_bars: i64,
}

impl StatusBar {
    /// 9:41, full battery, full Wi-Fi and cellular bars.
    pub fn clean() -> Self {
        Self {
            time: "9:41".to_owned(),
            battery_level: 100,
            battery_state: BatteryState::Charged,
            wifi_bars: 3,
            cellular_bars: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatteryState {
    Charging,
    Charged,
    Discharging,
}
