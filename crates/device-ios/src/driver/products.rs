use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use crate::files::{property_list_string, xctestrun_file};

/// `CrampetDriver` built, as an install ships it (D55, #138): an `.xctestrun` and the
/// `Debug-iphonesimulator/` bundles it names relative to itself, run as they are with no build.
/// `scripts/build-driver-products.sh` makes the folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriverProducts {
    pub xctestrun: PathBuf,
}

/// An Xcode as a bundle's `Info.plist` records it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BuiltWith {
    /// Marketing version, e.g. `27.0`.
    pub version: String,
    /// e.g. `27A266a`; what tells two Xcodes apart.
    pub build_version: String,
}

impl DriverProducts {
    pub(crate) const RUNNER: &str = "Debug-iphonesimulator/CrampetDriverUITests-Runner.app";
    /// What must be next to the `.xctestrun` for `test-without-building` to run it.
    pub(crate) const BUNDLES: [&str; 2] =
        [Self::RUNNER, "Debug-iphonesimulator/CrampetDriverHost.app"];
    pub(crate) const TEST_BUNDLE: &str =
        "Debug-iphonesimulator/CrampetDriverUITests-Runner.app/PlugIns/CrampetDriverUITests.xctest";

    pub fn new(xctestrun: impl Into<PathBuf>) -> Self {
        Self {
            xctestrun: xctestrun.into(),
        }
    }

    /// `None` unless `folder` holds an `.xctestrun` and the bundles.
    pub fn find(folder: &Path) -> Option<Self> {
        let xctestrun = xctestrun_file(folder)?;
        Self::BUNDLES
            .iter()
            .all(|bundle| folder.join(bundle).is_dir())
            .then(|| Self::new(xctestrun))
    }

    /// The Xcode that built them, from the UI-test bundle's `DTXcode`/`DTXcodeBuild`. Not the
    /// runner app's: it keeps those of Apple's `XCTRunner` template (27A252a in a 27A266a build,
    /// 2026-10-19). `BUILD_FAILED` when the `Info.plist` is missing or lacks them.
    pub fn built_with(&self) -> Result<BuiltWith, CrampetError> {
        let plist = self
            .xctestrun
            .parent()
            .unwrap_or(Path::new(""))
            .join(Self::TEST_BUNDLE)
            .join("Info.plist");
        let version = property_list_string(&plist, "DTXcode")
            .as_deref()
            .and_then(BuiltWith::version);
        let build_version =
            property_list_string(&plist, "DTXcodeBuild").filter(|build| !build.is_empty());
        match (version, build_version) {
            (Some(version), Some(build_version)) => Ok(BuiltWith {
                version,
                build_version,
            }),
            _ => Err(CrampetError::new(
                Code::BuildFailed,
                format!(
                    "{} doesn't say which Xcode built CrampetDriver",
                    plist.display()
                ),
            )
            .with_hint("Reinstall crampet: its built driver is incomplete")),
        }
    }
}

impl BuiltWith {
    pub fn new(version: impl Into<String>, build_version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            build_version: build_version.into(),
        }
    }

    /// `DTXcode` is the version's digits, `MMmp`: `2700` is 27.0, `2641` 26.4.1.
    pub(crate) fn version(code: &str) -> Option<String> {
        let digits: Vec<u32> = code.chars().filter_map(|c| c.to_digit(10)).collect();
        if code.chars().count() != 4 || digits.len() != 4 {
            return None;
        }
        let major = digits[0] * 10 + digits[1];
        Some(if digits[3] == 0 {
            format!("{major}.{}", digits[2])
        } else {
            format!("{major}.{}.{}", digits[2], digits[3])
        })
    }
}
