//! Ported from `Tests/DeviceTests/OSVersionTests.swift`.

use std::collections::HashSet;

use crampet_device::OsVersion;

fn v(raw: &str) -> OsVersion {
    OsVersion::parse(raw).expect(raw)
}

#[test]
fn parses_and_prints() {
    assert_eq!(v("27.0").components, [27, 0]);
    assert_eq!(v("26.5.1").to_string(), "26.5.1");
    assert_eq!(
        v("27"),
        OsVersion::new(vec![27, 0]),
        "missing components are zero"
    );
    for invalid in ["", "27.", "iOS 27", "27.x", "-1"] {
        assert_eq!(OsVersion::parse(invalid), None, "{invalid}");
    }
}

#[test]
fn orders_numerically() {
    let mut versions: Vec<OsVersion> = ["26.5", "27.0", "18.1", "9.3", "27.0.1"]
        .into_iter()
        .filter_map(OsVersion::parse)
        .collect();
    versions.sort();
    let sorted: Vec<String> = versions.iter().map(ToString::to_string).collect();
    assert_eq!(sorted, ["9.3", "18.1", "26.5", "27.0", "27.0.1"]);
    assert_eq!(HashSet::from([v("27"), v("27.0")]).len(), 1);
}

#[test]
fn matches_only_the_requested_components() {
    let (v27_1, v27, v27_0_1) = (v("27.1"), v("27"), v("27.0.1"));
    assert!(v27_1.matches(&v27));
    assert!(v27.matches(&v("27.0")));
    assert!(v27_0_1.matches(&v("27.0")));
    assert!(!v27_1.matches(&v("27.0")));
    assert!(!v27.matches(&v("26")));
}

#[test]
fn codes_as_a_string() {
    let json = serde_json::to_string(&v("27.0")).unwrap();
    assert_eq!(json, r#""27.0""#);
    assert_eq!(serde_json::from_str::<OsVersion>(&json).unwrap(), v("27.0"));
}
