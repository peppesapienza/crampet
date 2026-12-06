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

/// `RunnerConfigurationTests.swift`: the runner's and the device's inputs come from
/// `crampet.yaml`.
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crampet_device::{DeviceLocale, DeviceSpec, Interruption, OsVersion};
    use crampet_execution::{Configuration, Screenshots};
    use crampet_primitives::ProjectId;
    use crampet_primitives::error::Code;
    use crampet_projects::ProjectConfig;
    use crampet_projects::config::{Container, Device, IosDevice, IosTarget, Targets};

    use super::{pinned_ios, runner_configuration};

    fn ios(model: &str, os: Option<&str>) -> IosDevice {
        IosDevice {
            model: model.to_owned(),
            os: os.map(str::to_owned),
        }
    }

    #[test]
    fn runner_inputs_come_from_the_config() {
        let config = ProjectConfig::from_yaml_text(
            r#"crampet: 0
project: { id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301 }
targets:
  ios: { project: App.xcodeproj, scheme: App, bundleId: com.example.app }
defaults: { timeoutMs: 2500 }
interruptions:
  - title: "Enjoying App?"
    buttons: ["Not Now", "Rate"]
    press: "Not Now"
evidence: { screenshots: every-step }
"#,
            None,
        )
        .unwrap();

        let configuration = runner_configuration(&config);

        assert_eq!(configuration.default_timeout, Duration::from_millis(2500));
        assert_eq!(
            configuration.interruptions,
            [Interruption {
                title: "Enjoying App?".to_owned(),
                buttons: Some(vec!["Not Now".to_owned(), "Rate".to_owned()]),
                press: "Not Now".to_owned(),
            }]
        );
        assert_eq!(configuration.screenshots, Screenshots::EveryStep);
    }

    #[test]
    fn default_runner_inputs_match_the_runners() {
        let config = ProjectConfig::new(
            ProjectId::new("3F2504E0-4F89-41D3-9A0C-0305E82C3301"),
            Targets {
                ios: Some(IosTarget::new(
                    Container::Project("App.xcodeproj".to_owned()),
                    "App",
                    "a",
                )),
            },
        )
        .unwrap();

        let configuration = runner_configuration(&config);
        let runners = Configuration::default();

        assert_eq!(configuration.default_timeout, runners.default_timeout);
        assert_eq!(configuration.interruptions, runners.interruptions);
        assert_eq!(configuration.screenshots, runners.screenshots);
    }

    #[test]
    fn device_spec_comes_from_the_config() {
        let spec = pinned_ios(&Device {
            locale: "de_DE".to_owned(),
            ios: Some(ios("iPhone 17", Some("27.0"))),
        })
        .unwrap();

        assert_eq!(
            spec,
            Some(
                DeviceSpec::model("iPhone 17".to_owned(), OsVersion::parse("27.0"))
                    .with_locale(DeviceLocale::new("de_DE").unwrap())
            )
        );
        assert_eq!(pinned_ios(&Device::default()).unwrap(), None);
        assert_eq!(
            pinned_ios(&Device {
                ios: Some(ios("iPhone 17", None)),
                ..Device::default()
            })
            .unwrap()
            .map(|spec| spec.locale),
            Some(DeviceLocale::standard())
        );
    }

    #[test]
    fn refuses_a_device_it_cant_pin() {
        for device in [
            Device {
                locale: "German".to_owned(),
                ios: Some(ios("iPhone 17", None)),
            },
            Device {
                ios: Some(ios("iPhone 17", Some("latest"))),
                ..Device::default()
            },
        ] {
            assert_eq!(
                pinned_ios(&device).unwrap_err().code,
                Code::ConfigInvalid,
                "{device:?}"
            );
        }
    }
}
