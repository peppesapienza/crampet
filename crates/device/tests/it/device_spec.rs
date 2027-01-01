//! `DeviceSpec` and `DeviceLocale`.

use crampet_device::{DeviceId, DeviceInfo, DeviceLocale, DeviceSpec, DeviceState, OsVersion};

fn os(raw: &str) -> OsVersion {
    OsVersion::parse(raw).unwrap()
}

fn device(id: &str, name: &str, version: &str, state: DeviceState, available: bool) -> DeviceInfo {
    DeviceInfo {
        is_available: available,
        ..DeviceInfo::new(DeviceId::new(id), name, "iOS", os(version), state)
    }
}

fn iphone(id: &str, version: &str, state: DeviceState) -> DeviceInfo {
    device(id, "iPhone 17", version, state, true)
}

fn model(version: Option<&str>) -> DeviceSpec {
    DeviceSpec::model("iPhone 17", version.map(os))
}

fn by_id(id: &str) -> DeviceSpec {
    DeviceSpec::id(DeviceId::new(id))
}

#[test]
fn a_spec_selects_one_of_the_available_devices() {
    use DeviceState::{Booted, Shutdown};
    let created = || DeviceInfo {
        model: "iPhone 18".to_owned(),
        ..device("C", "Crampet iPhone 18 (iOS 27.0)", "27.0", Shutdown, true)
    };
    let two = || vec![iphone("A", "26.5", Shutdown), iphone("B", "27.0", Booted)];
    for (name, spec, devices, expected) in [
        (
            "a booted device over a newer runtime",
            model(None),
            vec![iphone("A", "27.0", Shutdown), iphone("B", "26.5", Booted)],
            Some("B"),
        ),
        (
            "else the newest runtime of the model",
            model(None),
            vec![
                iphone("A", "26.5", Shutdown),
                iphone("B", "27.0", Shutdown),
                device("C", "iPhone 17 Pro", "27.1", Booted, true),
            ],
            Some("B"),
        ),
        ("the OS asked for", model(Some("26")), two(), Some("A")),
        ("an OS nothing has", model(Some("25")), two(), None),
        (
            "the model, whatever the device's name",
            DeviceSpec::model("iPhone 18", None),
            vec![created()],
            Some("C"),
        ),
        (
            "a name isn't a model",
            DeviceSpec::model(created().name, None),
            vec![created()],
            None,
        ),
        (
            "not an unavailable one",
            model(None),
            vec![
                device("A", "iPhone 17", "28.0", Booted, false),
                iphone("B", "27.0", Shutdown),
            ],
            Some("B"),
        ),
        (
            "not even by id",
            by_id("A"),
            vec![device("A", "iPhone 17", "28.0", Booted, false)],
            None,
        ),
        ("the id over a booted one", by_id("A"), two(), Some("A")),
        ("an unknown id", by_id("Z"), two(), None),
        (
            "the smallest id on a tie",
            model(None),
            vec![iphone("B", "27.0", Shutdown), iphone("A", "27.0", Shutdown)],
            Some("A"),
        ),
    ] {
        // When selecting
        let selected = spec.select(&devices).map(|device| device.id.clone());

        // Then it picks the one the spec means, if any
        assert_eq!(selected, expected.map(DeviceId::new), "{name}");
    }
}

#[test]
fn a_locale_is_a_language_with_an_optional_script_and_region() {
    for (raw, tag) in [
        ("en_US", "en-US"),
        ("de-DE", "de-DE"),
        ("zh_Hans_CN", "zh-Hans-CN"),
        ("es_419", "es-419"),
        ("it", "it"),
    ] {
        // When / Then it reads
        assert_eq!(DeviceLocale::new(raw).unwrap().language_tag(), tag);
    }
    assert_eq!(DeviceLocale::new("de-DE").unwrap().as_str(), "de_DE");
    for invalid in ["", "EN_us", "english", "en_", "_US", "en US"] {
        // When / Then it doesn't
        assert_eq!(DeviceLocale::new(invalid), None, "{invalid}");
    }
}
