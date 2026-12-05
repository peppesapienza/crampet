//! Ported from `Tests/DeviceTests/DeviceSpecTests.swift` (`DeviceSpecTests` and
//! `DeviceLocaleTests`).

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

fn selected(spec: &DeviceSpec, devices: &[DeviceInfo]) -> Option<DeviceId> {
    spec.select(devices).map(|device| device.id.clone())
}

#[allow(clippy::unnecessary_wraps)] // compared with `select`'s result
fn id(raw: &str) -> Option<DeviceId> {
    Some(DeviceId::new(raw))
}

#[test]
fn prefers_a_booted_device_over_a_newer_runtime() {
    let devices = [
        iphone("A", "27.0", DeviceState::Shutdown),
        iphone("B", "26.5", DeviceState::Booted),
    ];
    assert_eq!(
        selected(&DeviceSpec::model("iPhone 17", None), &devices),
        id("B")
    );
}

#[test]
fn otherwise_picks_the_newest_runtime() {
    let devices = [
        iphone("A", "26.5", DeviceState::Shutdown),
        iphone("B", "27.0", DeviceState::Shutdown),
        device("C", "iPhone 17 Pro", "27.1", DeviceState::Booted, true),
    ];
    assert_eq!(
        selected(&DeviceSpec::model("iPhone 17", None), &devices),
        id("B")
    );
}

#[test]
fn honours_the_os_version() {
    let devices = [
        iphone("A", "26.5", DeviceState::Shutdown),
        iphone("B", "27.0", DeviceState::Booted),
    ];
    let spec = DeviceSpec::model("iPhone 17", Some(os("26")));
    assert_eq!(selected(&spec, &devices), id("A"));
    assert_eq!(
        selected(&DeviceSpec::model("iPhone 17", Some(os("25"))), &devices),
        None
    );
}

#[test]
fn matches_the_model_whatever_the_devices_name() {
    let created = DeviceInfo {
        model: "iPhone 18".to_owned(),
        ..DeviceInfo::new(
            DeviceId::new("C"),
            "Crampet iPhone 18 (iOS 27.0)",
            "iOS",
            OsVersion::new(vec![27, 0]),
            DeviceState::Shutdown,
        )
    };
    let devices = [created.clone()];
    assert_eq!(
        selected(&DeviceSpec::model("iPhone 18", None), &devices),
        id("C")
    );
    assert_eq!(
        selected(&DeviceSpec::model(created.name, None), &devices),
        None
    );
}

#[test]
fn skips_unavailable_devices() {
    let devices = [
        device("A", "iPhone 17", "28.0", DeviceState::Booted, false),
        iphone("B", "27.0", DeviceState::Shutdown),
    ];
    assert_eq!(
        selected(&DeviceSpec::model("iPhone 17", None), &devices),
        id("B")
    );
    assert_eq!(
        selected(&DeviceSpec::id(DeviceId::new("A")), &devices),
        None
    );
}

#[test]
fn explicit_id_wins() {
    let devices = [
        iphone("A", "27.0", DeviceState::Booted),
        iphone("B", "27.0", DeviceState::Shutdown),
    ];
    assert_eq!(
        selected(&DeviceSpec::id(DeviceId::new("B")), &devices),
        id("B")
    );
    assert_eq!(
        selected(&DeviceSpec::id(DeviceId::new("Z")), &devices),
        None
    );
}

#[test]
fn ties_go_to_the_smallest_id_for_a_stable_choice() {
    let devices = [
        iphone("B", "27.0", DeviceState::Shutdown),
        iphone("A", "27.0", DeviceState::Shutdown),
    ];
    assert_eq!(
        selected(&DeviceSpec::model("iPhone 17", None), &devices),
        id("A")
    );
}

#[test]
fn describes_itself_for_messages() {
    assert_eq!(DeviceSpec::id(DeviceId::new("ABC")).to_string(), "id ABC");
    assert_eq!(
        DeviceSpec::model("iPhone 17", None).to_string(),
        r#""iPhone 17""#
    );
    assert_eq!(
        DeviceSpec::model("iPhone 17", Some(os("26"))).to_string(),
        r#""iPhone 17" on OS 26"#
    );
}

/// `DeviceLocaleTests.readsLanguageAndRegionIdentifiers`.
#[test]
fn reads_language_and_region_identifiers() {
    assert_eq!(DeviceLocale::new("en_US").unwrap().language_tag(), "en-US");
    assert_eq!(DeviceLocale::new("de-DE").unwrap().as_str(), "de_DE");
    assert_eq!(
        DeviceLocale::new("zh_Hans_CN").unwrap().language_tag(),
        "zh-Hans-CN"
    );
    assert!(DeviceLocale::new("es_419").is_some());
    assert!(DeviceLocale::new("it").is_some());
    for invalid in ["", "EN_us", "english", "en_", "_US", "en US"] {
        assert_eq!(DeviceLocale::new(invalid), None, "{invalid}");
    }
}
