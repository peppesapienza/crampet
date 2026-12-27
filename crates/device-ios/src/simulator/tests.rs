use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crampet_device::{
    Appearance, DeviceClaim, DeviceId, DeviceLifecycle, DeviceLocale, DeviceSettings, DeviceSpec,
    DeviceState, HeldDevices, LogLevel, OsVersion, StatusBar,
};
use crampet_primitives::error::Code;
use crampet_primitives::{Permission, SystemService, permission};
use crampet_processes::{ProcessCommand, RunningProcess};

use super::crashes::IpsReport;
use super::parse_simctl_timestamp;
use super::{Runtime, SimctlLifecycle, device_state, devices_from_simctl_list};
use crate::available;
use crate::test_support::simctl_fixtures::{self, BOOTED_IPHONE_17, IPHONE_17_ON_IOS_26};
use crate::test_support::{FakeProcessRunner, FakeRunningProcess, Reply, SIGINT, Temporary};

fn device() -> DeviceId {
    DeviceId::new("U")
}

const APP_ID: &str = "dev.crampet.fixtures.sampleapp";

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

fn starts_with(command: &ProcessCommand, prefix: &[&str]) -> bool {
    command.arguments.len() >= prefix.len()
        && command.arguments.iter().zip(prefix).all(|(a, b)| a == b)
}

/// What `defaults read` prints for the global locale settings of a device in `locale`; `None` for
/// any other command.
fn locale(command: &ProcessCommand, locale: &str) -> Option<Reply> {
    let last_two = &command.arguments[command.arguments.len().saturating_sub(2)..];
    match last_two {
        [g, key] if g == "-g" && key == "AppleLocale" => Some(Reply::stdout(format!("{locale}\n"))),
        [g, key] if g == "-g" && key == "AppleLanguages" => Some(Reply::stdout(format!(
            "(\n    \"{}\"\n)\n",
            locale.replace('_', "-")
        ))),
        _ => None,
    }
}

/// The commands that read a device's locale.
fn locale_reads(id: &str) -> Vec<Vec<String>> {
    ["AppleLocale", "AppleLanguages"]
        .iter()
        .map(|key| strings(&["simctl", "spawn", id, "defaults", "read", "-g", key]))
        .collect()
}

/// Lists the fixture devices, each running in `en_US`.
fn listing_runner() -> FakeProcessRunner {
    FakeProcessRunner::replying(|command| {
        if starts_with(command, &["simctl", "list"]) {
            Reply::stdout(simctl_fixtures::devices())
        } else {
            locale(command, "en_US").unwrap_or_default()
        }
    })
}

/// Lists the fixture devices and runtimes, creates `NEW`, and runs each device in `en_US`.
fn creating_runner() -> FakeProcessRunner {
    FakeProcessRunner::replying(|command| {
        if starts_with(command, &["simctl", "list", "-j", "runtimes"]) {
            Reply::stdout(simctl_fixtures::runtimes())
        } else if starts_with(command, &["simctl", "list", "-j", "devicetypes"]) {
            Reply::stdout(simctl_fixtures::devices())
        } else if command.arguments.get(1).is_some_and(|a| a == "create") {
            Reply::stdout("NEW\n")
        } else {
            locale(command, "en_US").unwrap_or_default()
        }
    })
}

// Decoding

#[test]
fn decodes_ios_devices_with_their_runtime() {
    let devices = devices_from_simctl_list(simctl_fixtures::devices().as_bytes()).unwrap();
    assert_eq!(devices.len(), 4);
    assert!(devices.iter().all(|d| d.os_name == "iOS"));

    let booted = devices
        .iter()
        .find(|d| d.id == DeviceId::new(BOOTED_IPHONE_17))
        .unwrap();
    assert_eq!(booted.name, "iPhone 17");
    assert_eq!(booted.state, DeviceState::Booted);
    assert!(booted.is_available);
    assert_eq!(booted.os_version, OsVersion::parse("27.0").unwrap());
    assert!(!devices.iter().any(|d| d.name.starts_with("Apple Watch")));
}

#[test]
fn a_devices_model_is_its_device_types_name() {
    // Only the device's name ends its line; the device type's is followed by a comma.
    let json = simctl_fixtures::devices()
        .replace("\"name\": \"iPhone 17 Pro\"\n", "\"name\": \"My phone\"\n");
    let devices = devices_from_simctl_list(json.as_bytes()).unwrap();
    let renamed = devices.iter().find(|d| d.name == "My phone").unwrap();
    assert_eq!(renamed.model, "iPhone 17 Pro");
    // A type the list doesn't name keeps the device's own name as its model.
    let unknown = devices.iter().find(|d| d.name == "iPhone 16").unwrap();
    assert_eq!(unknown.model, "iPhone 16");
}

#[test]
fn maps_simctl_states() {
    assert_eq!(device_state("Booted"), DeviceState::Booted);
    assert_eq!(device_state("Booting"), DeviceState::Booting);
    assert_eq!(device_state("Shutdown"), DeviceState::Shutdown);
    assert_eq!(device_state("Shutting Down"), DeviceState::ShuttingDown);
    assert_eq!(device_state("Creating"), DeviceState::Unknown);
}

#[test]
fn parses_runtime_identifiers() {
    for (identifier, os_name, version) in [
        ("com.apple.CoreSimulator.SimRuntime.iOS-27-0", "iOS", "27.0"),
        ("com.apple.CoreSimulator.SimRuntime.iOS-26-5", "iOS", "26.5"),
        (
            "com.apple.CoreSimulator.SimRuntime.watchOS-11-0",
            "watchOS",
            "11.0",
        ),
        ("com.apple.CoreSimulator.SimRuntime.xrOS-2-0", "xrOS", "2.0"),
    ] {
        let runtime = Runtime::parse(identifier).unwrap();
        assert_eq!(runtime.os_name, os_name);
        assert_eq!(runtime.version, OsVersion::parse(version).unwrap());
    }
}

#[test]
fn rejects_malformed_runtime_identifiers() {
    assert_eq!(
        Runtime::parse("com.apple.CoreSimulator.SimRuntime.iOS"),
        None
    );
    assert_eq!(Runtime::parse("iOS-beta"), None);
}

#[tokio::test]
async fn undecodable_list_is_an_internal_error() {
    let runner = FakeProcessRunner::replying(|_| Reply::stdout("not json"));
    let error = SimctlLifecycle::new(runner).list().await.unwrap_err();
    assert_eq!(error.code, Code::Internal);
}

// Command construction

#[tokio::test]
async fn launch_passes_arguments_and_prefixes_the_environment() {
    let runner = FakeProcessRunner::default();
    SimctlLifecycle::new(runner.clone())
        .launch(
            APP_ID,
            &device(),
            &strings(&["-crampetSkipLogin"]),
            &HashMap::from([("CRAMPET_SEED".to_owned(), "42".to_owned())]),
        )
        .await
        .unwrap();

    let command = &runner.commands()[0];
    assert_eq!(command.executable, Path::new("/usr/bin/xcrun"));
    assert_eq!(
        command.arguments,
        strings(&[
            "simctl",
            "launch",
            "--terminate-running-process",
            "U",
            APP_ID,
            "-crampetSkipLogin",
        ])
    );
    assert_eq!(
        command.environment.iter().collect::<Vec<_>>(),
        [(&"SIMCTL_CHILD_CRAMPET_SEED".to_owned(), &"42".to_owned())]
    );
}

#[tokio::test]
async fn simple_commands() {
    let runner = FakeProcessRunner::default();
    let lifecycle = SimctlLifecycle::new(runner.clone());
    lifecycle
        .install(Path::new("/tmp/My App.app"), &device())
        .await
        .unwrap();
    lifecycle.uninstall("com.example", &device()).await.unwrap();
    lifecycle.terminate("com.example", &device()).await.unwrap();
    lifecycle
        .open_url("sample://pay?amount=5", &device())
        .await
        .unwrap();
    lifecycle.shutdown(&device()).await.unwrap();

    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "install", "U", "/tmp/My App.app"]),
            strings(&["simctl", "uninstall", "U", "com.example"]),
            strings(&["simctl", "terminate", "U", "com.example"]),
            strings(&["simctl", "openurl", "U", "sample://pay?amount=5"]),
            strings(&["simctl", "shutdown", "U"]),
        ]
    );
}

#[tokio::test]
async fn screenshot_goes_through_a_temporary_file() {
    // simctl writes a file even when asked for `-`: the screenshot is read back from one.
    let runner = FakeProcessRunner::new(|command| {
        std::fs::write(command.arguments.last().unwrap(), "PNG").unwrap();
        Ok(Reply::default())
    });
    let png = SimctlLifecycle::new(runner.clone())
        .screenshot(&device())
        .await
        .unwrap();
    assert_eq!(png, b"PNG");
    let arguments = &runner.xcrun_arguments()[0];
    assert_eq!(
        arguments[..5],
        strings(&["simctl", "io", "U", "screenshot", "--type=png"])
    );
    let file = PathBuf::from(arguments.last().unwrap());
    assert_eq!(file.extension().unwrap(), "png");
    assert!(!file.exists(), "The temporary file is removed");
}

#[tokio::test]
async fn idempotent_commands_tolerate_their_no_op_errors() {
    let runner = FakeProcessRunner::replying(|command| match command.arguments[1].as_str() {
        "list" => Reply::stdout(simctl_fixtures::devices()),
        "boot" => Reply::failure(149, "Unable to boot device in current state: Booted"),
        "bootstatus" => Reply::default(),
        "spawn" => locale(command, "en_US").unwrap_or_default(),
        "shutdown" => Reply::failure(149, "Unable to shutdown device in current state: Shutdown"),
        _ => Reply::failure(3, "found nothing to terminate"),
    });
    let claims = Temporary::folder("crampet-claims");
    let lifecycle = SimctlLifecycle::new(runner).with_claims_directory(&claims.0);
    // Listed as shut down, but already booted by the time `boot` runs.
    lifecycle
        .boot(&DeviceSpec::id(DeviceId::new(IPHONE_17_ON_IOS_26)), &())
        .await
        .unwrap();
    lifecycle.shutdown(&device()).await.unwrap();
    lifecycle.terminate("com.example", &device()).await.unwrap();
}

#[tokio::test]
async fn other_failures_throw_process_failed_with_simctls_message() {
    let runner = FakeProcessRunner::replying(|_| Reply::failure(149, "Invalid device: NOPE"));
    let error = SimctlLifecycle::new(runner)
        .shutdown(&DeviceId::new("NOPE"))
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(
        error.message.contains("Invalid device: NOPE"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("simctl shutdown NOPE"),
        "{}",
        error.message
    );
}

// SimctlLifecycle

#[tokio::test]
async fn list_keeps_ios_devices_only() {
    let devices = SimctlLifecycle::new(listing_runner()).list().await.unwrap();
    assert_eq!(devices.len(), 4);
    assert!(devices.iter().all(|d| d.os_name == "iOS"));
    assert_eq!(devices.iter().filter(|d| d.is_available).count(), 3);
}

#[tokio::test]
async fn available_skips_unavailable_devices() {
    let devices = available(&SimctlLifecycle::new(listing_runner()))
        .await
        .unwrap();
    assert_eq!(devices.len(), 3);
    assert!(devices.iter().all(|d| d.is_available));
}

#[tokio::test]
async fn no_available_device_says_how_to_get_one() {
    let runner = FakeProcessRunner::replying(|_| Reply::stdout(r#"{"devices":{}}"#));
    let error = available(&SimctlLifecycle::new(runner)).await.unwrap_err();
    assert_eq!(error.code, Code::DeviceNotFound);
    assert_eq!(
        error.hint.as_deref(),
        Some(
            "Install an iOS runtime in Xcode › Settings › Components, or with \
             `xcodebuild -downloadPlatform iOS`."
        )
    );
}

#[tokio::test]
async fn boot_prefers_the_booted_device_and_only_waits() {
    let runner = listing_runner();
    let claims = Temporary::folder("crampet-claims");
    let device = SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .boot(&DeviceSpec::model("iPhone 17", None), &())
        .await
        .unwrap()
        .info;

    assert_eq!(device.id, DeviceId::new(BOOTED_IPHONE_17));
    assert_eq!(device.state, DeviceState::Booted);
    let mut expected = vec![
        strings(&["simctl", "list", "-j", "devicetypes", "devices"]),
        strings(&["simctl", "bootstatus", BOOTED_IPHONE_17, "-b"]),
    ];
    expected.extend(locale_reads(BOOTED_IPHONE_17));
    assert_eq!(runner.xcrun_arguments(), expected);
}

#[tokio::test]
async fn boot_sets_the_locale_and_reboots_only_when_it_differs() {
    let id = BOOTED_IPHONE_17;
    // The device reports itself shut down from the second listing after `shutdown`.
    let listings = AtomicUsize::new(0);
    let runner = FakeProcessRunner::replying(move |command| {
        if starts_with(command, &["simctl", "list"]) {
            let listing = listings.fetch_add(1, Ordering::SeqCst);
            return Reply::stdout(if listing < 2 {
                simctl_fixtures::devices().to_owned()
            } else {
                simctl_fixtures::devices().replace(r#""state": "Booted""#, r#""state": "Shutdown""#)
            });
        }
        locale(command, "en_AU").unwrap_or_default()
    });
    let claims = Temporary::folder("crampet-claims");
    SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .boot(
            &DeviceSpec::model("iPhone 17", None).with_locale(DeviceLocale::new("de-DE").unwrap()),
            &(),
        )
        .await
        .unwrap();

    let defaults = |rest: &[&str]| {
        let mut all = strings(&["simctl", "spawn", id, "defaults"]);
        all.extend(strings(rest));
        all
    };
    // Waiting for the shutdown reads only the devices.
    let list = strings(&["simctl", "list", "-j", "devices"]);
    assert_eq!(
        runner.xcrun_arguments()[4..],
        [
            defaults(&["write", "-g", "AppleLanguages", "-array", "de-DE"]),
            defaults(&["write", "-g", "AppleLocale", "-string", "de_DE"]),
            strings(&["simctl", "shutdown", id]),
            list.clone(),
            list,
            strings(&["simctl", "boot", id]),
            strings(&["simctl", "bootstatus", id, "-b"]),
        ]
    );

    // Already in en_AU, asked for en_AU: no reboot.
    let settled = FakeProcessRunner::replying(|command| {
        if starts_with(command, &["simctl", "list"]) {
            Reply::stdout(simctl_fixtures::devices())
        } else {
            locale(command, "en_AU").unwrap_or_default()
        }
    });
    let claims = Temporary::folder("crampet-claims");
    SimctlLifecycle::new(settled.clone())
        .with_claims_directory(&claims.0)
        .boot(
            &DeviceSpec::model("iPhone 17", None).with_locale(DeviceLocale::new("en_AU").unwrap()),
            &(),
        )
        .await
        .unwrap();
    assert_eq!(settled.xcrun_arguments().len(), 4);
}

fn keyboard_write() -> Vec<String> {
    strings(&[
        "simctl",
        "spawn",
        "U",
        "defaults",
        "write",
        "com.apple.keyboard.preferences",
        "AutomaticMinimizationEnabled",
        "-bool",
        "NO",
    ])
}

#[tokio::test]
async fn preventing_system_prompts_switches_password_auto_fill() {
    let runner = FakeProcessRunner::default();
    let lifecycle = SimctlLifecycle::new(runner.clone());
    let preventing = |prevents| DeviceSettings {
        prevents_system_prompts: prevents,
        ..DeviceSettings::default()
    };
    lifecycle
        .prepare(&device(), &preventing(Some(true)))
        .await
        .unwrap();
    lifecycle
        .prepare(&device(), &preventing(Some(false)))
        .await
        .unwrap();
    lifecycle
        .prepare(&device(), &preventing(None))
        .await
        .unwrap();
    let write = |value: &str| {
        strings(&[
            "simctl",
            "spawn",
            "U",
            "defaults",
            "write",
            "com.apple.WebUI",
            "AutoFillPasswords",
            "-bool",
            value,
        ])
    };
    assert_eq!(
        runner.xcrun_arguments(),
        [
            write("NO"),
            keyboard_write(),
            write("YES"),
            keyboard_write(),
            keyboard_write()
        ]
    );
}

#[tokio::test]
async fn boot_honours_the_os_version_and_boots_a_shut_down_device() {
    let runner = listing_runner();
    let claims = Temporary::folder("crampet-claims");
    let device = SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .boot(&DeviceSpec::model("iPhone 17", OsVersion::parse("26")), &())
        .await
        .unwrap()
        .info;

    assert_eq!(device.id, DeviceId::new(IPHONE_17_ON_IOS_26));
    assert_eq!(device.state, DeviceState::Booted);
    assert!(device.os_version.matches(&OsVersion::new(vec![26])));
    let mut expected = vec![
        strings(&["simctl", "boot", IPHONE_17_ON_IOS_26]),
        strings(&["simctl", "bootstatus", IPHONE_17_ON_IOS_26, "-b"]),
    ];
    expected.extend(locale_reads(IPHONE_17_ON_IOS_26));
    assert_eq!(runner.xcrun_arguments()[1..], expected);
}

#[tokio::test]
async fn boot_an_id_no_simulator_has_is_device_not_found() {
    let claims = Temporary::folder("crampet-claims");
    let error = SimctlLifecycle::new(listing_runner())
        .with_claims_directory(&claims.0)
        .boot(
            &DeviceSpec::id(DeviceId::new("5478ACAC-F153-4E6F-B206-C5D46A505ADB")),
            &(),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DeviceNotFound);
    assert!(error.hint.unwrap().contains("iPhone 17 (iOS 27.0)"));
}

// Creating

#[tokio::test]
async fn boot_creates_the_model_on_the_newest_matching_runtime() {
    let runner = creating_runner();
    let claims = Temporary::folder("crampet-claims");
    let device = SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .boot(&DeviceSpec::model("iPhone 18", None), &())
        .await
        .unwrap()
        .info;

    assert_eq!(device.id, DeviceId::new("NEW"));
    assert_eq!(device.name, "Crampet iPhone 18 (iOS 27.0)");
    assert_eq!(device.model, "iPhone 18");
    assert_eq!(device.state, DeviceState::Booted);
    assert_eq!(
        runner.xcrun_arguments()[..4],
        [
            strings(&["simctl", "list", "-j", "devicetypes", "devices"]),
            strings(&["simctl", "list", "-j", "runtimes"]),
            strings(&[
                "simctl",
                "create",
                "Crampet iPhone 18 (iOS 27.0)",
                "com.apple.CoreSimulator.SimDeviceType.iPhone-18",
                "com.apple.CoreSimulator.SimRuntime.iOS-27-0",
            ]),
            strings(&["simctl", "boot", "NEW"]),
        ]
    );
}

#[tokio::test]
async fn boot_creates_the_model_on_the_runtime_the_os_version_names() {
    let runner = creating_runner();
    // iOS 27.0 runs it too, and is newer, but isn't the OS asked for.
    let claims = Temporary::folder("crampet-claims");
    SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .boot(
            &DeviceSpec::model("iPhone Air", OsVersion::parse("26")),
            &(),
        )
        .await
        .unwrap();
    let arguments = runner.xcrun_arguments();
    let create = arguments
        .iter()
        .find(|a| a.get(1).is_some_and(|c| c == "create"))
        .unwrap();
    assert_eq!(
        create.last().unwrap(),
        "com.apple.CoreSimulator.SimRuntime.iOS-26-5"
    );
}

#[tokio::test]
async fn a_missing_runtime_says_how_to_install_it() {
    let claims = Temporary::folder("crampet-claims");
    let error = SimctlLifecycle::new(creating_runner())
        .with_claims_directory(&claims.0)
        .boot(&DeviceSpec::model("iPhone 18", OsVersion::parse("28")), &())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DeviceNotFound);
    assert_eq!(error.message, "No iOS 28 simulator runtime is installed");
    assert!(
        error
            .hint
            .unwrap()
            .contains("xcodebuild -downloadPlatform iOS -buildVersion 28")
    );
}

#[tokio::test]
async fn a_model_no_runtime_runs_lists_the_models() {
    let claims = Temporary::folder("crampet-claims");
    let error = SimctlLifecycle::new(creating_runner())
        .with_claims_directory(&claims.0)
        .boot(&DeviceSpec::model("iPhone 18", OsVersion::parse("26")), &())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::DeviceNotFound);
    assert_eq!(
        error.message,
        r#"Xcode has no "iPhone 18" simulator for iOS 26"#
    );
    assert_eq!(error.hint.as_deref(), Some("Models: iPhone Air, iPhone 17"));
}

fn overrides(file: &Path) -> BTreeMap<String, bool> {
    let jobs = plist::Value::from_file(file).unwrap().into_dictionary();
    let jobs = jobs.unwrap().into_iter();
    jobs.map(|(job, off)| (job, off.as_boolean().unwrap()))
        .collect()
}

/// A Mac with the fixture's simulators and the one Crampet makes to go without services, once
/// it's created. launchd says the overrides file's jobs are off.
fn reduced_runner(folder: &Path) -> FakeProcessRunner {
    reduced_runner_whose_launchd(folder, Reply::stdout)
}

/// `answers` is given what launchd would say.
fn reduced_runner_whose_launchd(
    folder: &Path,
    answers: impl Fn(String) -> Reply + Send + Sync + 'static,
) -> FakeProcessRunner {
    let file = folder.join("com.apple.CoreSimulator.SimDevice.NEW/disabled.plist");
    let state = std::sync::Mutex::new(None::<&str>);
    FakeProcessRunner::replying(move |command| {
        let mut state = state.lock().unwrap();
        let arguments: Vec<&str> = command.arguments.iter().map(String::as_str).collect();
        match arguments[1..] {
            ["list", "-j", "runtimes"] => Reply::stdout(simctl_fixtures::runtimes()),
            ["list", ..] => {
                let mut list: serde_json::Value =
                    serde_json::from_str(simctl_fixtures::devices()).unwrap();
                if let Some(state) = *state {
                    let runtime = "com.apple.CoreSimulator.SimRuntime.iOS-27-0";
                    let device = serde_json::json!({
                        "udid": "NEW", "name": "Crampet iPhone 17 (iOS 27.0, fewer services)",
                        "state": state, "isAvailable": true,
                        "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
                    });
                    let devices = list["devices"][runtime].as_array_mut().unwrap();
                    devices.push(device);
                }
                Reply::stdout(list.to_string())
            }
            ["create", ..] => {
                *state = Some("Shutdown");
                Reply::stdout("NEW\n")
            }
            ["boot", "NEW"] => {
                *state = Some("Booted");
                Reply::default()
            }
            ["shutdown", "NEW"] => {
                *state = Some("Shutdown");
                Reply::default()
            }
            ["spawn", "NEW", "launchctl", ..] => {
                let off = if file.exists() {
                    overrides(&file)
                } else {
                    BTreeMap::new()
                };
                let line = |(job, off): (&String, &bool)| {
                    format!(
                        "\"{job}\" => {}\n",
                        if *off { "disabled" } else { "enabled" }
                    )
                };
                answers(off.iter().map(line).collect())
            }
            _ => locale(command, "en_US").unwrap_or_default(),
        }
    })
}

#[tokio::test]
async fn a_simulator_without_services_is_one_crampet_makes() {
    let (claims, folder) = (
        Temporary::folder("crampet-claims"),
        Temporary::folder("crampet-overrides"),
    );
    let runner = reduced_runner(&folder.0);
    let lifecycle = SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .with_overrides_directory(&folder.0);
    let count = |verb: &str| {
        let commands = runner.xcrun_arguments();
        commands.iter().filter(|a| a[1] == verb).count()
    };

    // The booted iPhone 17 is the user's.
    let siri = without(SystemService::Siri);
    let booted = lifecycle.boot(&siri, &()).await.unwrap();
    assert_eq!(booted.info.id, DeviceId::new("NEW"));
    assert_eq!(booted.info.model, "iPhone 17");
    assert_eq!(booted.services_off, siri.services_off);
    assert_eq!(
        (count("create"), count("boot"), count("shutdown")),
        (1, 1, 0)
    );
    drop(booted);

    // As it was: used as it is.
    let booted = lifecycle.boot(&siri, &()).await.unwrap();
    assert_eq!(booted.services_off, siri.services_off);
    assert_eq!(
        (count("create"), count("boot"), count("shutdown")),
        (1, 1, 0)
    );
    drop(booted);

    // Another project's services: set again, which takes a boot.
    let push = without(SystemService::Push);
    let booted = lifecycle.boot(&push, &()).await.unwrap();
    assert_eq!(booted.info.id, DeviceId::new("NEW"));
    assert_eq!(booted.services_off, push.services_off);
    assert_eq!(
        (count("create"), count("boot"), count("shutdown")),
        (1, 2, 1)
    );
    let file = folder
        .0
        .join("com.apple.CoreSimulator.SimDevice.NEW/disabled.plist");
    let jobs = overrides(&file);
    assert!(jobs["com.apple.apsd"]);
    assert!(!jobs["com.apple.siriactionsd"], "on again");
    drop(booted);

    // A project that says nothing about services keeps to the user's.
    let device = lifecycle
        .boot(&DeviceSpec::model("iPhone 17", None), &())
        .await
        .unwrap();
    assert_eq!(device.info.id, DeviceId::new(BOOTED_IPHONE_17));
    assert!(device.services_off.is_empty());
}

#[tokio::test]
async fn a_run_goes_on_with_services_that_cant_be_turned_off() {
    let claims = Temporary::folder("crampet-claims");
    let blocked = Temporary::folder("crampet-overrides");
    std::fs::write(blocked.0.join("file"), "").unwrap();
    let booted = SimctlLifecycle::new(reduced_runner(&blocked.0))
        .with_claims_directory(&claims.0)
        .with_overrides_directory(blocked.0.join("file"))
        .boot(&without(SystemService::Siri), &())
        .await
        .unwrap();
    assert!(booted.services_off.is_empty());
}

fn without(service: SystemService) -> DeviceSpec {
    DeviceSpec::model("iPhone 17", None).without_services(BTreeSet::from([service]))
}

/// Another session boots the simulator while this one waits for its claim.
#[derive(Debug)]
struct BootedMeanwhile(SimctlLifecycle);

#[async_trait::async_trait]
impl HeldDevices for BootedMeanwhile {
    async fn take(&self, id: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        self.0.simctl(&["boot", id.as_str()]).await.unwrap();
        None
    }
}

#[tokio::test]
async fn services_change_only_once_a_simulator_booted_meanwhile_is_shut_down() {
    let claims = Temporary::folder("crampet-claims");
    let folder = Temporary::folder("crampet-overrides");
    let runner = reduced_runner(&folder.0);
    let lifecycle = SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .with_overrides_directory(&folder.0);

    let held = BootedMeanwhile(SimctlLifecycle::new(runner.clone()));
    let push = without(SystemService::Push);
    let booted = lifecycle.boot(&push, &held).await.unwrap();

    assert_eq!(booted.services_off, push.services_off);
    let commands = runner.xcrun_arguments();
    let power: Vec<&str> = commands
        .iter()
        .map(|arguments| arguments[1].as_str())
        .filter(|verb| ["boot", "shutdown"].contains(verb))
        .collect();
    assert_eq!(power, ["boot", "shutdown", "boot"]);
}

#[tokio::test]
async fn every_run_says_which_services_stayed_on() {
    let claims = Temporary::folder("crampet-claims");
    let folder = Temporary::folder("crampet-overrides");
    let runner = reduced_runner_whose_launchd(&folder.0, |_| Reply::default());
    let lifecycle = SimctlLifecycle::new(runner)
        .with_claims_directory(&claims.0)
        .with_overrides_directory(&folder.0);
    for _ in ["booting it", "already booted"] {
        let spec = without(SystemService::Siri);
        let booted = lifecycle.boot(&spec, &()).await.unwrap();
        assert!(booted.services_off.is_empty());
    }
}

#[tokio::test]
async fn a_launchd_that_doesnt_answer_fails_no_run() {
    let claims = Temporary::folder("crampet-claims");
    let folder = Temporary::folder("crampet-overrides");
    let runner = reduced_runner_whose_launchd(&folder.0, |_| Reply::failure(1, "busy"));
    let siri = without(SystemService::Siri);
    let booted = SimctlLifecycle::new(runner)
        .with_claims_directory(&claims.0)
        .with_overrides_directory(&folder.0)
        .boot(&siri, &())
        .await
        .unwrap();
    assert_eq!(booted.services_off, siri.services_off);
}

#[tokio::test]
async fn a_simulator_without_services_picked_by_its_id_says_whats_off_and_stays_so() {
    let claims = Temporary::folder("crampet-claims");
    let folder = Temporary::folder("crampet-overrides");
    let runner = reduced_runner(&folder.0);
    let lifecycle = SimctlLifecycle::new(runner.clone())
        .with_claims_directory(&claims.0)
        .with_overrides_directory(&folder.0);
    let siri = without(SystemService::Siri);
    drop(lifecycle.boot(&siri, &()).await.unwrap());

    let by_id = DeviceSpec::id(DeviceId::new("NEW"));
    let by_id = by_id.without_services(BTreeSet::from([SystemService::Push]));
    let booted = lifecycle.boot(&by_id, &()).await.unwrap();

    assert_eq!(booted.services_off, siri.services_off);
    assert!(!runner.xcrun_arguments().iter().any(|a| a[1] == "shutdown"));
}

#[tokio::test]
async fn a_damaged_overrides_file_is_replaced() {
    let claims = Temporary::folder("crampet-claims");
    let folder = Temporary::folder("crampet-overrides");
    let simulator = folder.0.join("com.apple.CoreSimulator.SimDevice.NEW");
    std::fs::create_dir(&simulator).unwrap();
    std::fs::write(simulator.join("disabled.plist"), "<plist><dict><key>").unwrap();
    let siri = without(SystemService::Siri);
    let booted = SimctlLifecycle::new(reduced_runner(&folder.0))
        .with_claims_directory(&claims.0)
        .with_overrides_directory(&folder.0)
        .boot(&siri, &())
        .await
        .unwrap();
    assert_eq!(booted.services_off, siri.services_off);
}

#[tokio::test]
async fn delete_created_leaves_the_users_simulators() {
    // Only the first is named as Crampet names the simulators it creates.
    let listing = simctl_fixtures::devices()
        .replace(
            "\"name\": \"iPhone 17 Pro\"\n",
            "\"name\": \"Crampet iPhone 17 Pro (iOS 27.0)\"\n",
        )
        .replace(
            "\"state\": \"Booted\",\n        \"name\": \"iPhone 17\"",
            "\"state\": \"Booted\",\n        \"name\": \"Crampet 157\"",
        );
    assert!(listing.contains("Crampet 157"));
    let runner = FakeProcessRunner::replying(move |command| {
        if starts_with(command, &["simctl", "list"]) {
            Reply::stdout(listing.clone())
        } else {
            Reply::default()
        }
    });
    let claims = Temporary::folder("crampet-claims");
    let lifecycle = SimctlLifecycle::new(runner.clone()).with_claims_directory(&claims.0);
    let deleted = lifecycle.delete_created().await.unwrap();

    let id = "866227F1-511D-4B77-88E5-98BC6C7F6461";
    assert_eq!(
        deleted.iter().map(|d| d.id.clone()).collect::<Vec<_>>(),
        [DeviceId::new(id)]
    );
    // Listed shut down, so it's deleted without a shutdown first.
    assert_eq!(
        runner.xcrun_arguments()[1..],
        [strings(&["simctl", "delete", id])]
    );

    let _in_use = lifecycle.claim(&deleted[0].id).await.unwrap();
    let error = lifecycle.delete_created().await.unwrap_err();
    assert_eq!(error.code, Code::DeviceUnavailable);
    assert_eq!(runner.xcrun_arguments().len(), 3, "only listed again");
}

// Settings and permissions (SimctlEvidenceTests)

#[tokio::test]
async fn prepare_sets_appearance_and_status_bar() {
    let runner = FakeProcessRunner::default();
    SimctlLifecycle::new(runner.clone())
        .prepare(
            &device(),
            &DeviceSettings {
                appearance: Some(Appearance::Dark),
                status_bar: Some(StatusBar::clean()),
                prevents_system_prompts: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "ui", "U", "appearance", "dark"]),
            strings(&[
                "simctl",
                "status_bar",
                "U",
                "override",
                "--time",
                "9:41",
                "--batteryLevel",
                "100",
                "--batteryState",
                "charged",
                "--wifiMode",
                "active",
                "--wifiBars",
                "3",
                "--cellularMode",
                "active",
                "--cellularBars",
                "4",
                "--dataNetwork",
                "wifi",
            ]),
            keyboard_write(),
        ]
    );
}

#[tokio::test]
async fn prepare_switches_keyboard_minimization_off_even_with_no_settings() {
    let runner = FakeProcessRunner::default();
    SimctlLifecycle::new(runner.clone())
        .prepare(&device(), &DeviceSettings::default())
        .await
        .unwrap();
    assert_eq!(runner.xcrun_arguments(), [keyboard_write()]);
}

#[tokio::test]
async fn sets_permissions_through_privacy() {
    let runner = FakeProcessRunner::default();
    let lifecycle = SimctlLifecycle::new(runner.clone());
    lifecycle
        .set_permission(
            Permission::PhotosAddOnly,
            permission::State::Granted,
            "app",
            &device(),
        )
        .await
        .unwrap();
    lifecycle
        .set_permission(
            Permission::LocationAlways,
            permission::State::Denied,
            "app",
            &device(),
        )
        .await
        .unwrap();
    lifecycle
        .set_permission(
            Permission::Contacts,
            permission::State::NotDetermined,
            "app",
            &device(),
        )
        .await
        .unwrap();
    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "privacy", "U", "grant", "photos-add", "app"]),
            strings(&["simctl", "privacy", "U", "revoke", "location-always", "app"]),
            strings(&["simctl", "privacy", "U", "reset", "contacts", "app"]),
        ]
    );
}

#[tokio::test]
async fn permissions_simctl_cant_set_are_unsupported() {
    for permission in [Permission::Camera, Permission::Notifications] {
        let runner = FakeProcessRunner::default();
        let error = SimctlLifecycle::new(runner.clone())
            .set_permission(permission, permission::State::Granted, "app", &device())
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::Unsupported);
        assert_eq!(runner.commands(), []);
    }
}

// Video

#[tokio::test]
async fn video_starts_once_simctl_says_so_and_stops_with_sigint() {
    let file = Temporary::path("video");
    let video = file.0.with_extension("mp4");
    let written = video.clone();
    let runner = FakeProcessRunner::starting(move |_, output| {
        std::fs::write(output.unwrap(), "Recording started\n").unwrap();
        let written = written.clone();
        Ok(Box::new(FakeRunningProcess::on_signal(move |signal| {
            if signal == SIGINT {
                let _ = std::fs::write(&written, "video");
            }
        })) as Box<dyn RunningProcess>)
    });
    let recording = SimctlLifecycle::new(runner.clone())
        .start_video(&device(), &video)
        .await
        .unwrap();
    assert_eq!(
        runner.xcrun_arguments(),
        [strings(&[
            "simctl",
            "io",
            "U",
            "recordVideo",
            "--codec=h264",
            "--force",
            &video.to_string_lossy(),
        ])]
    );
    recording.stop().await.unwrap();
    assert_eq!(std::fs::read(&video).unwrap(), b"video");
    let _ = std::fs::remove_file(&video);
}

#[tokio::test]
async fn video_that_exits_before_starting_fails() {
    let runner = FakeProcessRunner::starting(|_, output| {
        std::fs::write(output.unwrap(), "Invalid device: U\n").unwrap();
        let process = FakeRunningProcess::default();
        process.exit.finish(1);
        Ok(Box::new(process) as Box<dyn RunningProcess>)
    });
    let Err(error) = SimctlLifecycle::new(runner)
        .start_video(&device(), Path::new("/tmp/never.mp4"))
        .await
    else {
        panic!("started");
    };
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(error.message.contains("Invalid device"));
}

#[tokio::test]
async fn video_with_no_file_fails_on_stop() {
    let runner = FakeProcessRunner::starting(|_, output| {
        std::fs::write(output.unwrap(), "Recording started\n").unwrap();
        Ok(Box::new(FakeRunningProcess::default()) as Box<dyn RunningProcess>)
    });
    let file = Temporary::path("video");
    let recording = SimctlLifecycle::new(runner)
        .start_video(&device(), &file.0.with_extension("mp4"))
        .await
        .unwrap();
    let error = recording.stop().await.unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
}

// App logs

const APP_INFO: &str = r#"{
    ApplicationType = User;
    CFBundleExecutable = SampleApp;
    CFBundleIdentifier = "dev.crampet.fixtures.sampleapp";
}"#;

const LOG_SHOW: &str = concat!(
    r#"{"eventType":"logEvent","timestamp":"2026-10-03 12:44:10.000000+1000","messageType":"Default","#,
    r#""subsystem":"com.apple.UIKit","category":"","eventMessage":"Too early","processID":1}"#,
    "\n",
    r#"{"eventType":"activityCreateEvent","timestamp":"2026-10-03 12:44:17.000000+1000","#,
    r#""messageType":"","subsystem":"","category":"","eventMessage":"activity","processID":1}"#,
    "\n",
    r#"{"eventType":"logEvent","timestamp":"2026-10-03 12:44:17.158324+1000","messageType":"Default","#,
    r#""subsystem":"com.apple.UIKit","category":"BackgroundTask","#,
    r#""eventMessage":"Will invalidate assertion","processID":1}"#,
    "\n",
    r#"{"eventType":"logEvent","timestamp":"2026-10-03 12:44:18.000000+1000","messageType":"Error","#,
    r#""subsystem":"dev.crampet.fixtures.sampleapp","category":"app","#,
    r#""eventMessage":"Launched variant=baseline","processID":1}"#,
    "\n",
    r#"{"count":4,"finished":1}"#,
);

#[tokio::test]
async fn reads_the_apps_log_since_a_moment() {
    let since = parse_simctl_timestamp("2026-10-03 12:44:16.000000+1000").unwrap();
    let runner = FakeProcessRunner::replying(|command| match command.arguments[1].as_str() {
        "appinfo" => Reply::stdout(APP_INFO),
        _ => Reply::stdout(LOG_SHOW),
    });
    let lines = SimctlLifecycle::new(runner.clone())
        .app_logs(APP_ID, &device(), since)
        .await
        .unwrap();

    let epoch = since.duration_since(UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(
        runner.xcrun_arguments(),
        [
            strings(&["simctl", "appinfo", "U", APP_ID]),
            strings(&[
                "simctl",
                "spawn",
                "U",
                "log",
                "show",
                "--style",
                "ndjson",
                "--info",
                "--start",
                &format!("@{epoch}"),
                "--predicate",
                r#"process == "SampleApp""#,
            ]),
        ]
    );
    // The line before `since` is dropped; the summary line isn't a log line.
    let messages: Vec<&str> = lines.iter().map(|l| l.message.as_str()).collect();
    assert_eq!(
        messages,
        ["Will invalidate assertion", "Launched variant=baseline"]
    );
    let levels: Vec<LogLevel> = lines.iter().map(|l| l.level).collect();
    assert_eq!(levels, [LogLevel::Notice, LogLevel::Error]);
    let system: Vec<bool> = lines.iter().map(|l| l.is_system).collect();
    assert_eq!(system, [true, false]);
    assert_eq!(lines[1].subsystem.as_deref(), Some(APP_ID));
    assert_eq!(lines[1].category.as_deref(), Some("app"));
}

#[tokio::test]
async fn logs_of_an_app_that_isnt_installed_fail() {
    let runner = FakeProcessRunner::replying(|_| Reply::stdout("{\n}"));
    let error = SimctlLifecycle::new(runner)
        .app_logs("nope", &device(), std::time::SystemTime::now())
        .await
        .unwrap_err();
    assert!(error.message.contains("isn't installed"));
}

#[test]
fn parses_simctl_timestamps() {
    let log = parse_simctl_timestamp("2026-10-03 12:44:16.158324+1000").unwrap();
    let crash = parse_simctl_timestamp("2026-10-03 12:44:16.3111 +1000").unwrap();
    let utc = parse_simctl_timestamp("2026-10-03 02:44:16.000-0500").unwrap();
    assert_eq!(
        log.duration_since(UNIX_EPOCH).unwrap().as_secs(),
        1_790_995_456
    );
    let apart = crash
        .duration_since(log)
        .or_else(|_| log.duration_since(crash))
        .unwrap();
    assert!(apart < Duration::from_secs(1));
    assert_eq!(
        utc.duration_since(UNIX_EPOCH).unwrap(),
        Duration::from_secs(1_791_013_456)
    );
    assert_eq!(parse_simctl_timestamp("yesterday"), None);
}

// Crash reports

/// A trimmed `.ips` report, shaped like the ones the simulator writes.
fn ips(app: &str, device: &str, time: &str, asi: bool) -> String {
    let asi = if asi {
        r#","asi":{"libswiftCore.dylib":["SampleApp/AboutUIKitView.swift:27: Fatal error: bug-crash-settings"]}"#
    } else {
        ""
    };
    format!(
        concat!(
            r#"{{"app_name":"SampleApp","timestamp":"{time}","bug_type":"309","bundleID":"{app}"}}"#,
            "\n",
            r#"{{"captureTime":"{time}","coalitionName":"com.apple.CoreSimulator.SimDevice.{device}","#,
            r#""exception":{{"type":"EXC_BREAKPOINT","signal":"SIGTRAP"}},"#,
            r#""termination":{{"indicator":"Trace/BPT trap: 5"}}{asi},"faultingThread":0,"#,
            r#""threads":[{{"frames":[{{"symbol":"$ss17_assertionFailure","imageIndex":0}},"#,
            r#"{{"imageIndex":1}},{{"symbol":"-[UIView _addSubview:]","imageIndex":2}}]}}],"#,
            r#""usedImages":[{{"name":"libswiftCore.dylib"}},{{"name":"SampleApp.debug.dylib"}},"#,
            r#"{{"name":"UIKitCore"}}]}}"#,
        ),
        time = time,
        app = app,
        device = device,
        asi = asi
    )
}

const CRASH_TIME: &str = "2026-10-03 12:44:16.3111 +1000";

#[tokio::test]
async fn finds_the_apps_crashes_on_this_simulator() {
    let directory = Temporary::folder("crashes");
    let write =
        |name: &str, contents: &str| std::fs::write(directory.0.join(name), contents).unwrap();
    write("SampleApp-1.ips", &ips(APP_ID, "U", CRASH_TIME, true));
    write(
        "SampleApp-2.ips",
        &ips(APP_ID, "OTHER", "2026-10-03 12:45:00.0 +1000", true),
    );
    write(
        "Other-3.ips",
        &ips("com.example.other", "U", CRASH_TIME, true),
    );
    write(
        "SampleApp-0.ips",
        &ips(APP_ID, "U", "2026-10-03 11:00:00.0 +1000", true),
    );
    write("intelligencetasksd.ips", "{\"bug_type\":\"211\"}\n{}");
    write("notes.txt", "not a report");

    let since = parse_simctl_timestamp("2026-10-03 12:00:00.0 +1000").unwrap();
    let lifecycle = SimctlLifecycle::new(FakeProcessRunner::default())
        .with_crash_reports_directory(&directory.0);
    let reports = lifecycle
        .crash_reports(APP_ID, &device(), since)
        .await
        .unwrap();

    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.file.file_name().unwrap(), "SampleApp-1.ips");
    assert_eq!(
        report.exception.as_deref(),
        Some("EXC_BREAKPOINT (SIGTRAP)")
    );
    assert_eq!(
        report.reason.as_deref(),
        Some("SampleApp/AboutUIKitView.swift:27: Fatal error: bug-crash-settings")
    );
    assert_eq!(
        report.frames,
        [
            "$ss17_assertionFailure (libswiftCore.dylib)",
            "? (SampleApp.debug.dylib)",
            "-[UIView _addSubview:] (UIKitCore)",
        ]
    );
    // One already written comes back without waiting for it.
    let start = Instant::now();
    assert_eq!(
        lifecycle
            .crash_report(APP_ID, &device(), since)
            .await
            .unwrap()
            .as_ref(),
        Some(report)
    );
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn without_a_runtime_message_the_reason_is_the_termination() {
    let data = ips(APP_ID, "U", CRASH_TIME, false);
    let parsed = IpsReport::parse(data.as_bytes(), Path::new("/tmp/x.ips")).unwrap();
    assert_eq!(parsed.device, Some(DeviceId::new("U")));
    assert_eq!(parsed.report.reason.as_deref(), Some("Trace/BPT trap: 5"));
}

/// Holds every device asked for, noting which.
#[derive(Default)]
struct Holding(std::sync::Mutex<Vec<DeviceId>>);

#[async_trait::async_trait]
impl crampet_device::HeldDevices for Holding {
    async fn take(&self, device: &DeviceId) -> Option<Arc<dyn crampet_device::DeviceClaim>> {
        self.0.lock().unwrap().push(device.clone());
        Some(Arc::new(()))
    }
}

#[tokio::test]
async fn boot_takes_over_a_claim_this_process_holds() {
    let runner = listing_runner();
    let claims = Temporary::folder("crampet-claims");
    let lifecycle = SimctlLifecycle::new(runner.clone()).with_claims_directory(&claims.0);
    let held = Holding::default();

    lifecycle
        .boot(&DeviceSpec::model("iPhone 17", None), &held)
        .await
        .unwrap();

    assert_eq!(
        *held.0.lock().unwrap(),
        [DeviceId::new(BOOTED_IPHONE_17)],
        "the simulator the spec names"
    );
    // Claiming it would stop the kept driver as one left behind.
    let looked_for_drivers = |command: &ProcessCommand| command.executable.ends_with("ps");
    assert!(!runner.commands().iter().any(looked_for_drivers));
    assert_eq!(std::fs::read_dir(&claims.0).unwrap().count(), 0);
}
