//! `XcodeTests.swift` and `XcodebuildProjectReaderTests.swift`.

use std::path::{Path, PathBuf};

use crampet_primitives::error::Code;
use crampet_projects::config::Container;
use crampet_projects::{XcodeApp, XcodeProjectReader};

use super::{Xcode, XcodebuildProjectReader};
use crate::test_support::{FakeProcessRunner, Reply};

/// Xcode 27.0 (27A266a) at its default location.
pub(crate) fn xcode_27() -> Xcode {
    Xcode::new(
        "/Applications/Xcode.app/Contents/Developer",
        "27.0",
        "27A266a",
    )
}

// Xcode

#[test]
fn parses_xcodebuild_version() {
    let (version, build) = Xcode::parse_version("Xcode 27.0\nBuild version 27A266a\n").unwrap();
    assert_eq!(version, "27.0");
    assert_eq!(build, "27A266a");
    assert_eq!(
        Xcode::parse_version("xcodebuild: error: tool 'xcodebuild' requires Xcode"),
        None
    );
}

#[tokio::test]
async fn current_asks_xcode_select_and_xcodebuild() {
    let runner = FakeProcessRunner::replying(|command| {
        if command
            .executable
            .file_name()
            .is_some_and(|n| n == "xcode-select")
        {
            Reply::stdout("/Applications/Xcode.app/Contents/Developer\n")
        } else {
            Reply::stdout("Xcode 27.0\nBuild version 27A266a\n")
        }
    });
    let xcode = Xcode::current(&runner).await.unwrap();

    assert_eq!(
        xcode.developer_directory,
        Path::new("/Applications/Xcode.app/Contents/Developer")
    );
    assert_eq!(xcode.version, "27.0");
    assert_eq!(xcode.build_version, "27A266a");
    assert_eq!(
        runner.xcrun_arguments(),
        [vec!["-p"], vec!["xcodebuild", "-version"]]
    );
}

#[tokio::test]
async fn missing_xcode_is_toolchain_missing() {
    let runner = FakeProcessRunner::replying(|_| {
        Reply::failure(
            2,
            "xcode-select: error: unable to get active developer directory",
        )
    });
    let error = Xcode::current(&runner).await.unwrap_err();
    assert_eq!(error.code, Code::ToolchainMissing);
    assert!(error.hint.is_some());
}

#[test]
fn xcode_27_and_later_are_supported() {
    let xcode = |version: &str| Xcode::new("/x", version, "B");
    xcode("27.0").check_supported().unwrap();
    xcode("28.1.2").check_supported().unwrap();
    let error = xcode("26.4").check_supported().unwrap_err();
    assert_eq!(error.code, Code::ToolchainMissing);
    assert_eq!(
        error.message,
        "Xcode 26.4 (B) is too old: Crampet needs Xcode 27 or later"
    );
    assert!(xcode("beta").check_supported().is_err());
}

#[test]
fn device_viewer_prefers_device_hub() {
    let xcode = xcode_27();
    let device_hub = PathBuf::from("/Applications/Xcode.app/Contents/Applications/DeviceHub.app");
    let simulator =
        PathBuf::from("/Applications/Xcode.app/Contents/Developer/Applications/Simulator.app");
    assert_eq!(xcode.device_viewer_app(|_| true), Some(device_hub));
    assert_eq!(
        xcode.device_viewer_app(|path| path == simulator),
        Some(simulator.clone())
    );
    assert_eq!(xcode.device_viewer_app(|_| false), None);
}

// XcodebuildProjectReader

fn root() -> PathBuf {
    PathBuf::from("/repo/")
}

#[tokio::test]
async fn schemes_of_a_project() {
    let runner = FakeProcessRunner::replying(|_| {
        Reply::stdout(
            r#"{ "project" : { "configurations" : ["Debug", "Release"], "name" : "App",
  "schemes" : ["App", "App Staging"], "targets" : ["App", "AppTests"] } }"#,
        )
    });
    let schemes = XcodebuildProjectReader::new(runner.clone())
        .schemes(&Container::Project("ios/App.xcodeproj".into()), &root())
        .await
        .unwrap();

    assert_eq!(schemes, ["App", "App Staging"]);
    assert_eq!(
        runner.xcrun_arguments(),
        [vec![
            "xcodebuild",
            "-list",
            "-json",
            "-project",
            "/repo/ios/App.xcodeproj"
        ]]
    );
}

#[tokio::test]
async fn schemes_of_a_workspace() {
    let runner = FakeProcessRunner::replying(|_| {
        Reply::stdout(r#"{ "workspace" : { "name" : "App", "schemes" : ["App", "Pods-App"] } }"#)
    });
    let schemes = XcodebuildProjectReader::new(runner.clone())
        .schemes(&Container::Workspace("App.xcworkspace".into()), &root())
        .await
        .unwrap();

    assert_eq!(schemes, ["App", "Pods-App"]);
    let arguments = &runner.xcrun_arguments()[0];
    assert_eq!(
        arguments[arguments.len() - 2..],
        ["-workspace", "/repo/App.xcworkspace"]
    );
}

#[tokio::test]
async fn apps_are_the_schemes_ios_applications() {
    let runner = FakeProcessRunner::replying(|_| Reply::stdout(BUILD_SETTINGS));
    let apps = XcodebuildProjectReader::new(runner.clone())
        .apps("App", &Container::Project("App.xcodeproj".into()), &root())
        .await
        .unwrap();

    assert_eq!(
        apps,
        [XcodeApp {
            target: "App".into(),
            bundle_id: "com.example.app".into(),
            configuration: "Debug".into()
        }]
    );
    assert_eq!(
        runner.xcrun_arguments(),
        [vec![
            "xcodebuild",
            "-showBuildSettings",
            "-json",
            "-sdk",
            "iphonesimulator",
            "-skipPackageUpdates",
            "-scheme",
            "App",
            "-project",
            "/repo/App.xcodeproj",
        ]]
    );
}

#[tokio::test]
async fn unexpected_output_is_process_failed() {
    let runner =
        FakeProcessRunner::replying(|_| Reply::stdout("Information about project \"App\":"));
    let error = XcodebuildProjectReader::new(runner)
        .schemes(&Container::Project("App.xcodeproj".into()), &root())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(error.message.contains("App.xcodeproj"));
}

#[tokio::test]
async fn missing_xcode_is_toolchain_missing_for_the_reader() {
    let runner = FakeProcessRunner::replying(|_| {
        Reply::failure(
            1,
            "xcode-select: error: tool 'xcodebuild' requires Xcode, but active developer \
             directory '/Library/Developer/CommandLineTools' is a command line tools instance",
        )
    });
    let error = XcodebuildProjectReader::new(runner)
        .apps("App", &Container::Project("App.xcodeproj".into()), &root())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::ToolchainMissing);
    assert!(error.hint.is_some());
}

#[tokio::test]
async fn other_failures_stay_process_failed() {
    let runner = FakeProcessRunner::replying(|_| {
        Reply::failure(66, "xcodebuild: error: 'App.xcodeproj' does not exist.")
    });
    let error = XcodebuildProjectReader::new(runner)
        .schemes(&Container::Project("App.xcodeproj".into()), &root())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
}

/// The app, its tests, a framework, a widget, a macOS-only app and an app without a bundle id.
const BUILD_SETTINGS: &str = r#"[
  { "action" : "build", "target" : "App", "buildSettings" : {
      "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.app",
      "PRODUCT_TYPE" : "com.apple.product-type.application",
      "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator", "WRAPPER_EXTENSION" : "app" } },
  { "action" : "build", "target" : "AppUITests", "buildSettings" : {
      "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.app.uitests",
      "PRODUCT_TYPE" : "com.apple.product-type.bundle.ui-testing",
      "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } },
  { "action" : "build", "target" : "Kit", "buildSettings" : {
      "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.kit",
      "PRODUCT_TYPE" : "com.apple.product-type.framework",
      "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } },
  { "action" : "build", "target" : "Widget", "buildSettings" : {
      "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.app.widget",
      "PRODUCT_TYPE" : "com.apple.product-type.app-extension",
      "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } },
  { "action" : "build", "target" : "MacApp", "buildSettings" : {
      "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.mac",
      "PRODUCT_TYPE" : "com.apple.product-type.application", "SUPPORTED_PLATFORMS" : "macosx" } },
  { "action" : "build", "target" : "Unnamed", "buildSettings" : {
      "CONFIGURATION" : "Debug", "PRODUCT_TYPE" : "com.apple.product-type.application",
      "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } }
]"#;
