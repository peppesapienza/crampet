//! `ProjectConfig+Contexts.swift`: `crampet.yaml`'s sections, mapped to the types of the contexts
//! that use them. Projects keeps them as plain settings so it doesn't depend on those contexts
//! (docs/03-domain-model.md, Projects).

use crampet_device::{DeviceId, DeviceLocale, DeviceSpec, Interruption, OsVersion};
use crampet_execution::{Configuration, Screenshots};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::ProjectConfig;
use crampet_projects::config::{self, Device};

/// The runner's inputs from the project's config: the default timeout (D14), the project's
/// interruptions (D15) and when to take screenshots (D26).
pub(crate) fn runner_configuration(config: &ProjectConfig) -> Configuration {
    Configuration {
        default_timeout: config.defaults.timeout,
        interruptions: config
            .interruptions
            .iter()
            .map(|interruption| Interruption {
                title: interruption.title.clone(),
                buttons: interruption.buttons.clone(),
                press: interruption.press.clone(),
            })
            .collect(),
        screenshots: match config.evidence.screenshots {
            config::Screenshots::Divergence => Screenshots::Divergence,
            config::Screenshots::EveryStep => Screenshots::EveryStep,
        },
    }
}

/// The iOS device the config pins, in the config's locale (D29); `None` when it names no model.
/// `CONFIG_INVALID` when the locale or the OS version isn't one.
pub(crate) fn pinned_ios(device: &Device) -> Result<Option<DeviceSpec>, CrampetError> {
    let Some(ios) = &device.ios else {
        return Ok(None);
    };
    let locale = config_locale(device)?;
    let os_version = ios
        .os
        .as_deref()
        .map(|os| {
            OsVersion::parse(os).ok_or_else(|| {
                CrampetError::new(
                    Code::ConfigInvalid,
                    format!("crampet.yaml: `{os}` isn't an OS version"),
                )
                .with_hint("Set device.ios.os to a version such as 27 or 27.0")
            })
        })
        .transpose()?;
    Ok(Some(
        DeviceSpec::model(ios.model.clone(), os_version).with_locale(locale),
    ))
}

/// The locale the config pins devices to (D29). `CONFIG_INVALID` when it isn't one.
pub(crate) fn config_locale(device: &Device) -> Result<DeviceLocale, CrampetError> {
    DeviceLocale::new(&device.locale).ok_or_else(|| {
        CrampetError::new(
            Code::ConfigInvalid,
            format!("crampet.yaml: `{}` isn't a locale", device.locale),
        )
        .with_hint("Set device.locale to a locale identifier such as en_US or de_DE")
    })
}

/// The device a use case that boots one runs on: the simulator `id` if given, else the model
/// `crampet.yaml` pins, in `locale` or the config's (D29). `CONFIG_INVALID` when the config pins
/// no model and no simulator is named, or when its locale or runtime isn't one.
pub(crate) fn device_spec(
    id: Option<&DeviceId>,
    locale: Option<&DeviceLocale>,
    config: &Device,
) -> Result<DeviceSpec, CrampetError> {
    let locale = match locale {
        Some(locale) => locale.clone(),
        None => config_locale(config)?,
    };
    if let Some(id) = id {
        return Ok(DeviceSpec::id(id.clone()).with_locale(locale));
    }
    match pinned_ios(config)? {
        Some(pinned) if pinned.model.is_some() => {
            let model = pinned.model.unwrap_or_default();
            Ok(DeviceSpec::model(model, pinned.os_version).with_locale(locale))
        }
        _ => Err(CrampetError::new(
            Code::ConfigInvalid,
            "crampet.yaml names no iOS simulator to run on",
        )
        .with_hint("Set device.ios.model, such as iPhone 17")),
    }
}
