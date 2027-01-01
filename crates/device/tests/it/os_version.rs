//! `OsVersion`.

use std::collections::HashSet;

use crampet_device::OsVersion;

fn v(raw: &str) -> OsVersion {
    OsVersion::parse(raw).expect(raw)
}

#[test]
fn a_version_reads_and_writes_as_a_string_with_at_least_two_components() {
    // When / Then missing components are zero
    assert_eq!(v("27.0").components, [27, 0]);
    assert_eq!(v("26.5.1").to_string(), "26.5.1");
    assert_eq!(v("27"), OsVersion::new(vec![27, 0]));
    let json = serde_json::to_string(&v("27.0")).unwrap();
    assert_eq!(json, r#""27.0""#);
    assert_eq!(serde_json::from_str::<OsVersion>(&json).unwrap(), v("27.0"));

    // When / Then anything else isn't a version
    for invalid in ["", "27.", "iOS 27", "27.x", "-1"] {
        assert_eq!(OsVersion::parse(invalid), None, "{invalid}");
    }
}

#[test]
fn versions_order_numerically() {
    // Given versions out of order
    let mut versions = ["26.5", "27.0", "18.1", "9.3", "27.0.1"].map(v);

    // When sorting
    versions.sort();

    // Then numbers compare as numbers, and 27 is 27.0
    let sorted = versions.map(|version| version.to_string());
    assert_eq!(sorted, ["9.3", "18.1", "26.5", "27.0", "27.0.1"]);
    assert_eq!(HashSet::from([v("27"), v("27.0")]).len(), 1);
}

#[test]
fn a_version_matches_only_the_components_asked_for() {
    for (version, asked, matches) in [
        ("27.1", "27", true),
        ("27", "27.0", true),
        ("27.0.1", "27.0", true),
        ("27.1", "27.0", false),
        ("27", "26", false),
    ] {
        // When / Then the components left out match anything
        assert_eq!(
            v(version).matches(&v(asked)),
            matches,
            "{version} for {asked}"
        );
    }
}
