use std::fmt::Write;

use crampet_primitives::error::Code;

use super::make_driver_products;
use crate::driver::{BuiltWith, DriverProducts};
use crate::test_support::{Temporary, write};

/// Which Xcode built an install's driver, read from bundles laid out in a temporary folder.
fn folder() -> Temporary {
    let folder = Temporary::folder("crampet-driver-products");
    make_driver_products(&folder.0);
    folder
}

fn write_info(folder: &Temporary, info: &[(&str, &str)], bundle: &str) {
    let entries = info
        .iter()
        .fold(String::new(), |mut entries, (key, value)| {
            let _ = write!(entries, "\t<key>{key}</key>\n\t<string>{value}</string>\n");
            entries
        });
    write(
        &folder.0,
        &format!("{bundle}/Info.plist"),
        &format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n{entries}</dict>\n</plist>\n"
        ),
    );
}

/// As a 27A266a build leaves them: the runner app keeps the `XCTRunner` template's build.
#[test]
fn the_test_bundle_says_which_xcode_built_them() {
    // Given products whose runner app and test bundle disagree
    let folder = folder();
    write_info(
        &folder,
        &[("DTXcode", "2700"), ("DTXcodeBuild", "27A252a")],
        DriverProducts::RUNNER,
    );
    write_info(
        &folder,
        &[("DTXcode", "2700"), ("DTXcodeBuild", "27A266a")],
        DriverProducts::TEST_BUNDLE,
    );

    // When they're found and asked
    let products = DriverProducts::find(&folder.0).unwrap();
    let built_with = products.built_with().unwrap();

    // Then the test bundle's Xcode is the answer
    assert_eq!(products.xctestrun, folder.0.join("CrampetDriver.xctestrun"));
    assert_eq!(built_with, BuiltWith::new("27.0", "27A266a"));
}

#[test]
fn products_that_dont_say_their_xcode_build_are_build_failed() {
    // Given a test bundle without its Info.plist, or without the build in it
    for (name, info) in [
        ("no Info.plist", None),
        ("no DTXcodeBuild", Some(&[("DTXcode", "2700")])),
    ] {
        let folder = folder();
        if let Some(info) = info {
            write_info(&folder, info, DriverProducts::TEST_BUNDLE);
        }

        // When they're asked
        let products = DriverProducts::find(&folder.0).unwrap();
        let error = products.built_with().unwrap_err();

        // Then the error names the file
        assert_eq!(error.code, Code::BuildFailed, "{name}");
        let file = "CrampetDriverUITests.xctest/Info.plist";
        assert!(error.message.contains(file), "{name}: {}", error.message);
    }
}

#[test]
fn dt_xcode_is_the_versions_digits() {
    // Given `DTXcode` values, some malformed
    for (digits, version) in [
        ("2700", Some("27.0")),
        ("2710", Some("27.1")),
        ("2641", Some("26.4.1")),
        ("0940", Some("9.4")),
        ("", None),
        ("270", None),
        ("27000", None),
        ("27a0", None),
    ] {
        // When / Then each reads as its version, or none
        assert_eq!(BuiltWith::version(digits).as_deref(), version, "{digits}");
    }
}
