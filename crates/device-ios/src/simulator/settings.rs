//! Appearance, status bar, system prompts, permissions and locale: `simctl ui`, `simctl
//! status_bar`, `simctl privacy`, and the device's defaults through `simctl spawn`.

use std::time::Duration;

use crampet_device::{
    Appearance, BatteryState, DeviceId, DeviceLocale, DeviceSettings, DeviceState, StatusBar,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Permission, permission};
use crampet_processes::ProcessOutput;

use super::{Call, SimctlLifecycle};

impl SimctlLifecycle {
    pub(super) async fn apply(
        &self,
        id: &DeviceId,
        settings: &DeviceSettings,
    ) -> Result<(), CrampetError> {
        if let Some(appearance) = settings.appearance {
            let value = match appearance {
                Appearance::Light => "light",
                Appearance::Dark => "dark",
            };
            self.simctl(&["ui", id.as_str(), "appearance", value])
                .await?;
        }
        if let Some(status_bar) = &settings.status_bar {
            let flags = simctl_arguments(status_bar);
            let mut arguments = vec!["status_bar", id.as_str(), "override"];
            arguments.extend(flags.iter().map(String::as_str));
            self.simctl(&arguments).await?;
        }
        // Two `simctl spawn` calls of ~0.35 s each, in different preference domains: side by side
        // (#360).
        let prompts = async {
            let Some(prevents) = settings.prevents_system_prompts else {
                return Ok(());
            };
            // Password AutoFill off: no "Save Password?" sheet after a sign-in. It takes effect at
            // once, both ways (measured on iOS 27, 2026-10-12); Appium's `autoFillPasswords` does
            // the same.
            let value = if prevents { "NO" } else { "YES" };
            self.defaults(
                &[
                    "write",
                    "com.apple.WebUI",
                    "AutoFillPasswords",
                    "-bool",
                    value,
                ],
                id,
                true,
            )
            .await
            .map(drop)
        };
        // Unconditional, not tied to a setting: it isn't a preference of the flow but a condition
        // of the driver. XCUITest types like a hardware keyboard, and with automatic minimization
        // on iOS parks the software keyboard below the screen for good (`KEYBOARD_NOT_READY`, D53;
        // `auth.otp` failed on iOS 27.2, 2026-12-11, with it at 1). Writing it off takes effect at
        // once on a booted device, without a reboot: all six fixture flows passed after it (#327).
        // iOS writes 1 back at XCUITest's first keystroke after a boot, so it's set on every
        // prepare, not once per device.
        let keyboard = self.defaults(
            &[
                "write",
                "com.apple.keyboard.preferences",
                "AutomaticMinimizationEnabled",
                "-bool",
                "NO",
            ],
            id,
            true,
        );
        let (prompts, keyboard) = tokio::join!(prompts, keyboard);
        prompts?;
        keyboard?;
        Ok(())
    }

    /// Makes the booted device run in `locale`: a no-op when it already does, otherwise sets the
    /// language and region in the device's global defaults (so the OS's own prompts follow them
    /// too) and reboots, as iOS reads them at boot only (~8 s on an iPhone 17, measured
    /// 2026-10-12).
    pub(super) async fn pin(
        &self,
        locale: &DeviceLocale,
        id: &DeviceId,
    ) -> Result<(), CrampetError> {
        if self.locale(id).await?.as_ref() == Some(locale) {
            return Ok(());
        }
        let tag = locale.language_tag();
        self.defaults(&["write", "-g", "AppleLanguages", "-array", &tag], id, true)
            .await?;
        self.defaults(
            &["write", "-g", "AppleLocale", "-string", locale.as_str()],
            id,
            true,
        )
        .await?;
        self.reboot(id).await
    }

    async fn reboot(&self, id: &DeviceId) -> Result<(), CrampetError> {
        self.shut_down_fully(id).await?;
        self.simctl(&["boot", id.as_str()]).await?;
        self.bootstatus(id).await
    }

    /// Waits until the device has really shut down: `simctl shutdown` can return while it's still
    /// shutting down, and a `boot` then fails (exit status 405, seen once in five reboots on
    /// 2026-10-12).
    pub(super) async fn shut_down_fully(&self, id: &DeviceId) -> Result<(), CrampetError> {
        use crampet_device::DeviceLifecycle;
        self.shutdown(id).await?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let devices = self.list_devices(false).await?;
            if devices.iter().find(|d| &d.id == id).map(|d| d.state) == Some(DeviceState::Shutdown)
            {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(CrampetError::new(
                    Code::DeviceUnavailable,
                    format!("{id} didn't shut down within 30 seconds"),
                ));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// The locale the booted device runs in; `None` when it has none set or its first language
    /// isn't its region's (`en-AU` with `en_US`).
    pub(super) async fn locale(&self, id: &DeviceId) -> Result<Option<DeviceLocale>, CrampetError> {
        // Side by side: each `simctl spawn` costs ~0.35 s, on the way to every driver start (#360).
        let (region, languages) = tokio::join!(
            self.defaults(&["read", "-g", "AppleLocale"], id, false),
            self.defaults(&["read", "-g", "AppleLanguages"], id, false)
        );
        let (region, languages) = (region?, languages?);
        if !region.succeeded() || !languages.succeeded() {
            return Ok(None);
        }
        let Some(locale) = DeviceLocale::new(region.stdout_text().trim()) else {
            return Ok(None);
        };
        let first = first_property_list_item(&languages.stdout_text());
        Ok((first.as_deref() == Some(locale.language_tag().as_str())).then_some(locale))
    }

    /// `defaults` inside the device.
    async fn defaults(
        &self,
        arguments: &[&str],
        id: &DeviceId,
        check: bool,
    ) -> Result<ProcessOutput, CrampetError> {
        let mut all = vec!["spawn", id.as_str(), "defaults"];
        all.extend_from_slice(arguments);
        let call = Call {
            unchecked: !check,
            ..Call::default()
        };
        self.simctl_with(&all, call).await
    }

    /// `simctl privacy` can't set camera or notifications: those prompts are handled in the flow.
    pub(super) async fn set_privacy(
        &self,
        permission: Permission,
        state: permission::State,
        app_id: &str,
        id: &DeviceId,
    ) -> Result<(), CrampetError> {
        let Some(service) = simctl_service(permission) else {
            return Err(CrampetError::new(
                Code::Unsupported,
                format!(
                    "iOS simulators can't set the {} permission",
                    permission.as_str()
                ),
            )
            .with_hint("Let the app ask, and accept or dismiss the system prompt in the flow"));
        };
        let action = match state {
            permission::State::Granted => "grant",
            permission::State::Denied => "revoke",
            permission::State::NotDetermined => "reset",
        };
        self.simctl(&["privacy", id.as_str(), action, service, app_id])
            .await
            .map(drop)
    }
}

/// The first item of an old-style (`OpenStep`) property-list array, as `defaults read` prints it:
/// `en-AU` from `(\n    "en-AU"\n)`.
fn first_property_list_item(text: &str) -> Option<String> {
    let open = text.find('(')?;
    let item: String = text[open + 1..]
        .chars()
        .take_while(|&c| c != ',' && c != ')')
        .collect();
    let unquoted = item.trim().trim_matches('"');
    (!unquoted.is_empty()).then(|| unquoted.to_owned())
}

/// `simctl status_bar override` flags.
fn simctl_arguments(status_bar: &StatusBar) -> Vec<String> {
    let battery_state = match status_bar.battery_state {
        BatteryState::Charging => "charging",
        BatteryState::Charged => "charged",
        BatteryState::Discharging => "discharging",
    };
    [
        "--time",
        &status_bar.time,
        "--batteryLevel",
        &status_bar.battery_level.to_string(),
        "--batteryState",
        battery_state,
        "--wifiMode",
        "active",
        "--wifiBars",
        &status_bar.wifi_bars.to_string(),
        "--cellularMode",
        "active",
        "--cellularBars",
        &status_bar.cellular_bars.to_string(),
        "--dataNetwork",
        "wifi",
    ]
    .iter()
    .map(|&s| s.to_owned())
    .collect()
}

/// The `simctl privacy` service; `None` when simctl has none.
fn simctl_service(permission: Permission) -> Option<&'static str> {
    Some(match permission {
        Permission::Calendar => "calendar",
        Permission::Contacts => "contacts",
        Permission::Location => "location",
        Permission::LocationAlways => "location-always",
        Permission::MediaLibrary => "media-library",
        Permission::Microphone => "microphone",
        Permission::Motion => "motion",
        Permission::Photos => "photos",
        Permission::PhotosAddOnly => "photos-add",
        Permission::Reminders => "reminders",
        Permission::Siri => "siri",
        Permission::Camera | Permission::Notifications => return None,
    })
}
