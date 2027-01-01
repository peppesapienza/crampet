//! `doctor`'s checks against a fake probe, each one passing and each one failing.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::{DeviceId, DeviceInfo, DeviceState, OsVersion};
use crampet_engine::doctor::{
    BuiltWith, Check, ClaudeCodeInstall, Doctor, DoctorProbe, DoctorReport, DriverSources, Item,
    Origin, Requirement, Status, Verdict, WorkingSignIn, Xcode,
};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// Answers every probe from its fields, passing by default.
#[derive(Clone)]
struct FakeProbe {
    xcode: Result<Xcode, CrampetError>,
    simulators: Result<Vec<DeviceInfo>, CrampetError>,
    sources: Result<DriverSources, CrampetError>,
    driver_was_cached: Result<bool, CrampetError>,
    built_with: Result<BuiltWith, CrampetError>,
    claude_code: Result<ClaudeCodeInstall, CrampetError>,
    sign_in: Result<WorkingSignIn, CrampetError>,
}

fn simulator(os_version: &str) -> DeviceInfo {
    DeviceInfo {
        id: DeviceId::new(uuid::Uuid::new_v4().to_string().to_uppercase()),
        name: "iPhone 17".to_owned(),
        model: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::parse(os_version).unwrap(),
        state: DeviceState::Shutdown,
        is_available: true,
    }
}

fn xcode(version: &str, build: &str) -> Xcode {
    Xcode {
        developer_directory: PathBuf::from("/Applications/Xcode.app/Contents/Developer"),
        version: version.to_owned(),
        build_version: build.to_owned(),
    }
}

fn installed() -> DriverSources {
    let root = PathBuf::from("/opt/homebrew/Cellar/crampet/0.1.0/share/crampet/driver");
    DriverSources {
        products: Some(root.join("CrampetDriver.xctestrun")),
        root,
        origin: Origin::Share,
    }
}

impl Default for FakeProbe {
    fn default() -> Self {
        Self {
            xcode: Ok(xcode("27.0", "27A266a")),
            simulators: Ok(vec![
                simulator("27.0"),
                simulator("27.0"),
                simulator("26.4"),
            ]),
            sources: Ok(DriverSources {
                root: PathBuf::from("/Users/me/crampet"),
                origin: Origin::Checkout,
                products: None,
            }),
            driver_was_cached: Ok(true),
            built_with: Ok(BuiltWith {
                version: "27.0".to_owned(),
                build_version: "27A266a".to_owned(),
            }),
            claude_code: Ok(ClaudeCodeInstall {
                executable: PathBuf::from("/usr/local/bin/claude"),
                version: "2.1.289".to_owned(),
            }),
            sign_in: Ok(WorkingSignIn::ApiKey),
        }
    }
}

#[async_trait]
impl DoctorProbe for FakeProbe {
    async fn xcode(&self) -> Result<Xcode, CrampetError> {
        self.xcode.clone()
    }
    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.simulators.clone()
    }
    fn driver_location(&self) -> Result<DriverSources, CrampetError> {
        self.sources.clone()
    }
    async fn build_driver(&self, _: &DriverSources, _: &Xcode) -> Result<bool, CrampetError> {
        self.driver_was_cached.clone()
    }
    fn xcode_that_built(&self, _: &Path) -> Result<BuiltWith, CrampetError> {
        self.built_with.clone()
    }
    async fn claude_code(&self) -> Result<ClaudeCodeInstall, CrampetError> {
        self.claude_code.clone()
    }
    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
        self.sign_in.clone()
    }
}

fn doctor(probe: &FakeProbe) -> Doctor {
    Doctor::new(Arc::new(probe.clone()))
}

async fn report(probe: &FakeProbe) -> DoctorReport {
    doctor(probe).report().await
}

fn check(report: &DoctorReport, item: Item) -> &Check {
    report
        .checks
        .iter()
        .find(|check| check.item == item)
        .unwrap()
}

fn error(code: Code, message: &str, hint: &str) -> CrampetError {
    CrampetError::new(code, message).with_hint(hint)
}

async fn streamed(probe: &FakeProbe) -> Vec<Check> {
    let mut run = doctor(probe).checks();
    let mut checks = Vec::new();
    while let Some(check) = run.next().await {
        checks.push(check);
    }
    checks
}

fn no_xcode() -> FakeProbe {
    FakeProbe {
        xcode: Err(error(
            Code::ToolchainMissing,
            "xcode-select: error",
            "Install Xcode",
        )),
        ..FakeProbe::default()
    }
}

#[tokio::test]
async fn everything_passes() {
    // Given a machine with everything in place
    let probe = FakeProbe::default();

    // When doctor reports
    let report = report(&probe).await;

    // Then every item passes, in order, with what it found
    let items: Vec<Item> = report.checks.iter().map(|check| check.item).collect();
    assert_eq!(items, Item::ALL);
    assert!(
        report
            .checks
            .iter()
            .all(|c| c.status == Status::Passed && c.hint.is_none())
    );
    assert!(report.can_run() && report.all_passed() && !report.has_warnings());
    for (item, summary) in [
        (Item::Xcode, "Xcode 27.0 (27A266a)"),
        (Item::Simulators, "3 available: iOS 26.4 (1), iOS 27.0 (2)"),
        (
            Item::DriverLocation,
            "/Users/me/crampet: the checkout crampet was built in (no CRAMPET_DRIVER_SOURCES, \
             none installed next to crampet)",
        ),
        (Item::Driver, "Built for this Xcode (cached)"),
        (Item::ClaudeCode, "2.1.289 at /usr/local/bin/claude"),
        (Item::AgentSignIn, "The Anthropic API key works"),
    ] {
        assert_eq!(check(&report, item).summary, summary);
    }
}

#[tokio::test]
async fn the_streamed_checks_are_the_ones_the_report_collects() {
    for (name, probe) in [
        ("all passing", FakeProbe::default()),
        ("with skipped checks", no_xcode()),
    ] {
        // When the checks are read one by one, and collected by the run
        let checks = streamed(&probe).await;
        let collected = doctor(&probe).checks().report().await;

        // Then both are the report, which lists them in order
        assert_eq!(checks.len(), Item::ALL.len(), "{name}");
        assert_eq!(DoctorReport::unordered(checks), collected, "{name}");
        assert_eq!(collected, report(&probe).await, "{name}");
        let items: Vec<Item> = collected.checks.iter().map(|check| check.item).collect();
        assert_eq!(items, Item::ALL, "{name}");
    }
}

#[tokio::test]
async fn the_verdict_separates_runs_from_agents() {
    // Given probes with less and less in place
    let no_agents = FakeProbe {
        claude_code: Err(CrampetError::new(
            Code::AgentBackendUnavailable,
            "No claude",
        )),
        ..FakeProbe::default()
    };
    for (name, probe, verdict) in [
        ("everything", FakeProbe::default(), Verdict::Ready),
        ("no claude", no_agents, Verdict::ReadyForRuns),
        ("no Xcode", no_xcode(), Verdict::NotReady),
    ] {
        // When / then each gets its verdict
        assert_eq!(report(&probe).await.verdict(), verdict, "{name}");
    }
}

#[tokio::test]
async fn no_xcode_skips_what_needs_it() {
    // A machine without Xcode
    let probe = no_xcode();

    // When doctor reports
    let report = report(&probe).await;

    // Then what needs Xcode is skipped
    assert_eq!(check(&report, Item::Xcode).status, Status::Failed);
    assert_eq!(
        check(&report, Item::Xcode).hint.as_deref(),
        Some("Install Xcode")
    );
    assert_eq!(check(&report, Item::Simulators).status, Status::Skipped);
    assert_eq!(check(&report, Item::Driver).status, Status::Skipped);
    assert_eq!(check(&report, Item::Driver).summary, "Needs Xcode");
    // The driver's location and the agents need no Xcode.
    assert_eq!(check(&report, Item::DriverLocation).status, Status::Passed);
    assert_eq!(check(&report, Item::AgentSignIn).status, Status::Passed);
    assert!(!report.can_run());
}

#[tokio::test]
async fn an_old_xcode_fails() {
    // A machine with Xcode 26
    let probe = FakeProbe {
        xcode: Ok(xcode("26.4", "26E100")),
        ..FakeProbe::default()
    };

    // When doctor reports
    let report = report(&probe).await;

    // Then the Xcode check fails as too old
    let found = check(&report, Item::Xcode);
    assert_eq!(found.status, Status::Failed);
    assert!(found.summary.contains("too old"));
    assert!(
        found
            .hint
            .as_deref()
            .is_some_and(|hint| hint.contains("Install Xcode 27"))
    );
    assert_eq!(check(&report, Item::Driver).status, Status::Passed);
    assert!(!report.can_run());
}

/// Agents aren't needed for runs (boundary 4): their checks fail without stopping them.
#[tokio::test]
async fn a_probe_that_fails_fails_its_check_with_its_message_and_hint() {
    let fails = |code| error(code, "It failed", "Fix it");
    // Given one probe failing per row, and the check skipped for want of it
    for (item, probe, skipped, can_run) in [
        (
            Item::Simulators,
            FakeProbe {
                simulators: Err(fails(Code::DeviceNotFound)),
                ..FakeProbe::default()
            },
            None,
            false,
        ),
        (
            Item::DriverLocation,
            FakeProbe {
                sources: Err(fails(Code::BuildFailed)),
                ..FakeProbe::default()
            },
            Some(Item::Driver),
            false,
        ),
        (
            Item::Driver,
            FakeProbe {
                driver_was_cached: Err(fails(Code::BuildFailed)),
                ..FakeProbe::default()
            },
            None,
            false,
        ),
        (
            Item::Driver,
            FakeProbe {
                sources: Ok(installed()),
                built_with: Err(fails(Code::BuildFailed)),
                ..FakeProbe::default()
            },
            None,
            false,
        ),
        (
            Item::ClaudeCode,
            FakeProbe {
                claude_code: Err(fails(Code::AgentBackendUnavailable)),
                ..FakeProbe::default()
            },
            Some(Item::AgentSignIn),
            true,
        ),
        (
            Item::AgentSignIn,
            FakeProbe {
                sign_in: Err(fails(Code::AgentBackendUnavailable)),
                ..FakeProbe::default()
            },
            None,
            true,
        ),
    ] {
        // When doctor reports
        let report = report(&probe).await;

        // Then that check fails and says how to fix it
        let failed = check(&report, item);
        assert_eq!(failed.status, Status::Failed, "{item:?}");
        assert_eq!(failed.summary, "It failed", "{item:?}");
        assert_eq!(failed.hint.as_deref(), Some("Fix it"), "{item:?}");
        if let Some(skipped) = skipped {
            assert_eq!(check(&report, skipped).status, Status::Skipped, "{item:?}");
        }
        assert_eq!(report.can_run(), can_run, "{item:?}");
        assert!(!report.all_passed(), "{item:?}");
    }
    assert_eq!(Item::ClaudeCode.requirement(), Requirement::Agents);
}

#[tokio::test]
async fn a_passing_check_says_where_what_it_found_came_from() {
    let account = vec!["me@example.com".to_owned(), "Claude Max".to_owned()];
    let signed_in = |sign_in| FakeProbe {
        sign_in: Ok(sign_in),
        ..FakeProbe::default()
    };
    let located = |sources| FakeProbe {
        sources: Ok(sources),
        ..FakeProbe::default()
    };
    // Given each place a check can find things in
    for (item, probe, summary) in [
        (
            Item::DriverLocation,
            located(DriverSources {
                root: PathBuf::from("/src/crampet"),
                origin: Origin::Environment,
                products: None,
            }),
            "/src/crampet: set by CRAMPET_DRIVER_SOURCES",
        ),
        (
            Item::DriverLocation,
            located(installed()),
            "/opt/homebrew/Cellar/crampet/0.1.0/share/crampet/driver: built driver installed \
             next to crampet, in ../share/crampet/driver",
        ),
        (
            Item::Driver,
            located(installed()),
            "Built with Xcode 27.0 (27A266a), the selected one",
        ),
        (
            Item::Driver,
            FakeProbe {
                driver_was_cached: Ok(false),
                ..FakeProbe::default()
            },
            "Built for this Xcode in ",
        ),
        (
            Item::AgentSignIn,
            signed_in(WorkingSignIn::ClaudeLogin {
                account: account.clone(),
                config_directory: None,
            }),
            "The Claude login (me@example.com, Claude Max) in ~/.claude works",
        ),
        (
            Item::AgentSignIn,
            signed_in(WorkingSignIn::ClaudeLogin {
                account,
                config_directory: Some(PathBuf::from("/tmp/agents/")),
            }),
            "The Claude login (me@example.com, Claude Max) in /tmp/agents/ works",
        ),
        (
            Item::AgentSignIn,
            signed_in(WorkingSignIn::CloudProvider("Amazon Bedrock".to_owned())),
            "Amazon Bedrock works",
        ),
    ] {
        // When doctor reports
        let report = report(&probe).await;

        // Then the summary starts so (a fresh build ends with how long it took)
        let found = check(&report, item);
        assert_eq!(found.status, Status::Passed, "{summary}");
        assert!(found.summary.starts_with(summary), "{}", found.summary);
    }
}

/// It may still run, so doctor diagnoses (D55) without failing: runs aren't blocked.
#[tokio::test]
async fn a_built_driver_from_another_xcode_warns() {
    // A driver built by another Xcode
    let probe = FakeProbe {
        sources: Ok(installed()),
        built_with: Ok(BuiltWith {
            version: "27.1".to_owned(),
            build_version: "27B5035e".to_owned(),
        }),
        ..FakeProbe::default()
    };

    // When doctor reports
    let report = report(&probe).await;

    // Then the driver check only warns
    let driver = check(&report, Item::Driver);
    assert_eq!(driver.status, Status::Warned);
    assert_eq!(
        driver.summary,
        "Built with Xcode 27.1 (27B5035e), but Xcode 27.0 (27A266a) is selected"
    );
    assert!(
        driver
            .hint
            .as_deref()
            .is_some_and(|hint| hint.contains("CRAMPET_DRIVER_SOURCES"))
    );
    assert!(report.can_run() && report.all_passed() && report.has_warnings());
}
