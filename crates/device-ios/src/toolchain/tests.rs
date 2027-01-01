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
fn xcodebuilds_version_text_gives_the_version_and_build() {
    // Given what `xcodebuild -version` prints, and an error instead
    let output = "Xcode 27.0\nBuild version 27A266a\n";
    let failure = "xcodebuild: error: tool 'xcodebuild' requires Xcode";

    // When both are parsed
    let parsed = Xcode::parse_version(output);
    let not_parsed = Xcode::parse_version(failure);

    // Then only the first gives a version
    assert_eq!(parsed, Some(("27.0".to_owned(), "27A266a".to_owned())));
    assert_eq!(not_parsed, None);
}

#[tokio::test]
async fn the_current_xcode_is_the_one_xcode_select_names() {
    // Given an Xcode 27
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

    // When the current Xcode is asked for
    let xcode = Xcode::current(&runner).await.unwrap();

    // Then `xcode-select` and `xcodebuild` were asked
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
async fn no_developer_directory_is_toolchain_missing() {
    // Given an `xcode-select` with none
    let runner = FakeProcessRunner::replying(|_| {
        Reply::failure(
            2,
            "xcode-select: error: unable to get active developer directory",
        )
    });

    // When the current Xcode is asked for
    let error = Xcode::current(&runner).await.unwrap_err();

    // Then the error says what to do
    assert_eq!(error.code, Code::ToolchainMissing);
    assert!(error.hint.is_some());
}

#[test]
fn xcode_27_and_later_are_supported() {
    // Given versions either side of 27, and one that isn't a number
    for (version, supported) in [
        ("27.0", true),
        ("28.1.2", true),
        ("26.4", false),
        ("beta", false),
    ] {
        // When it's checked
        let checked = Xcode::new("/x", version, "B").check_supported();

        // Then only 27 and later pass
        assert_eq!(checked.is_ok(), supported, "{version}");
        if let Err(error) = checked {
            assert_eq!(error.code, Code::ToolchainMissing, "{version}");
            let message =
                format!("Xcode {version} (B) is too old: Crampet needs Xcode 27 or later");
            assert_eq!(error.message, message);
        }
    }
}

#[test]
fn the_device_viewer_is_device_hub_else_simulator() {
    // Given the two apps an Xcode may have
    let xcode = xcode_27();
    let device_hub = PathBuf::from("/Applications/Xcode.app/Contents/Applications/DeviceHub.app");
    let simulator =
        PathBuf::from("/Applications/Xcode.app/Contents/Developer/Applications/Simulator.app");

    // When / Then Device Hub is preferred, then Simulator, else none
    assert_eq!(xcode.device_viewer_app(|_| true), Some(device_hub));
    assert_eq!(
        xcode.device_viewer_app(|path| path == simulator),
        Some(simulator)
    );
    assert_eq!(xcode.device_viewer_app(|_| false), None);
}

// XcodebuildProjectReader

fn root() -> PathBuf {
    PathBuf::from("/repo/")
}

#[tokio::test]
async fn the_schemes_of_a_project_or_workspace_are_listed() {
    // Given each kind of container and what `-list` prints for it
    for (container, printed, flag, path) in [
        (
            Container::Project("ios/App.xcodeproj".into()),
            r#"{ "project" : { "configurations" : ["Debug"], "name" : "App",
                 "schemes" : ["App", "Pods-App"], "targets" : ["App"] } }"#,
            "-project",
            "/repo/ios/App.xcodeproj",
        ),
        (
            Container::Workspace("App.xcworkspace".into()),
            r#"{ "workspace" : { "name" : "App", "schemes" : ["App", "Pods-App"] } }"#,
            "-workspace",
            "/repo/App.xcworkspace",
        ),
    ] {
        let runner = FakeProcessRunner::replying(move |_| Reply::stdout(printed));

        // When the schemes are read
        let schemes = XcodebuildProjectReader::new(runner.clone())
            .schemes(&container, &root())
            .await
            .unwrap();

        // Then they're xcodebuild's
        assert_eq!(schemes, ["App", "Pods-App"], "{flag}");
        assert_eq!(
            runner.xcrun_arguments(),
            [vec!["xcodebuild", "-list", "-json", flag, path]]
        );
    }
}

#[tokio::test]
async fn the_apps_of_a_scheme_are_its_ios_applications() {
    // Given build settings of apps and other products
    let runner = FakeProcessRunner::replying(|_| Reply::stdout(BUILD_SETTINGS));

    // When the scheme's apps are read
    let apps = XcodebuildProjectReader::new(runner.clone())
        .apps("App", &Container::Project("App.xcodeproj".into()), &root())
        .await
        .unwrap();

    // Then only the iOS app with a bundle id is one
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
    // Given an `xcodebuild` that prints prose
    let runner =
        FakeProcessRunner::replying(|_| Reply::stdout("Information about project \"App\":"));

    // When the schemes are read
    let error = XcodebuildProjectReader::new(runner)
        .schemes(&Container::Project("App.xcodeproj".into()), &root())
        .await
        .unwrap_err();

    // Then the error names the project
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(error.message.contains("App.xcodeproj"));
}

#[tokio::test]
async fn an_xcodebuild_failure_is_toolchain_missing_only_without_xcode() {
    // Given the command line tools alone, and a project that isn't there
    for (name, exit, stderr, code) in [
        (
            "command line tools",
            1,
            "xcode-select: error: tool 'xcodebuild' requires Xcode, but active developer \
             directory '/Library/Developer/CommandLineTools' is a command line tools instance",
            Code::ToolchainMissing,
        ),
        (
            "no such project",
            66,
            "xcodebuild: error: 'App.xcodeproj' does not exist.",
            Code::ProcessFailed,
        ),
    ] {
        let runner = FakeProcessRunner::replying(move |_| Reply::failure(exit, stderr));

        // When the schemes are read
        let error = XcodebuildProjectReader::new(runner)
            .schemes(&Container::Project("App.xcodeproj".into()), &root())
            .await
            .unwrap_err();

        // Then the code tells them apart, with a hint for the missing Xcode
        assert_eq!(error.code, code, "{name}");
        let hinted = code == Code::ToolchainMissing;
        assert!(!hinted || error.hint.is_some(), "{name}");
    }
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
