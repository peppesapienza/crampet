//! `DriverProductsTests.swift`.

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
    let products = DriverProducts::find(&folder.0).unwrap();
    assert_eq!(products.xctestrun, folder.0.join("CrampetDriver.xctestrun"));
    assert_eq!(
        products.built_with().unwrap(),
        BuiltWith::new("27.0", "27A266a")
    );
}

#[test]
fn without_the_keys_it_fails() {
    let folder = folder();
    write_info(&folder, &[("DTXcode", "2700")], DriverProducts::TEST_BUNDLE);
    let products = DriverProducts::find(&folder.0).unwrap();
    let error = products.built_with().unwrap_err();
    assert_eq!(error.code, Code::BuildFailed);
    assert!(
        error
            .message
            .contains("CrampetDriverUITests.xctest/Info.plist")
    );
}

#[test]
fn without_an_info_plist_it_fails() {
    let folder = folder();
    let products = DriverProducts::find(&folder.0).unwrap();
    assert!(products.built_with().is_err());
}

#[test]
fn dt_xcode_is_the_versions_digits() {
    for (code, version) in [
        ("2700", "27.0"),
        ("2710", "27.1"),
        ("2641", "26.4.1"),
        ("0940", "9.4"),
    ] {
        assert_eq!(BuiltWith::version(code).as_deref(), Some(version), "{code}");
    }
}

#[test]
fn other_dt_xcodes_are_rejected() {
    for code in ["", "270", "27000", "27a0"] {
        assert_eq!(BuiltWith::version(code), None, "{code}");
    }
}
