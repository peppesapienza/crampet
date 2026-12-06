//! `scripts/parity/compare.sh` and the half of `lib.sh` it uses, in Rust so the Rust CLI is
//! measured against the Swift baseline on macOS, Linux and Windows (D73, #291).
//! `contracts/baseline/README.md` says what's compared; `capture-baseline.sh` still writes the
//! baseline with `lib.sh`, so a change to the normaliser, the cases or the run shape goes in both.

pub mod cases;
pub mod diff;
pub mod golden;
pub mod normalise;
pub mod process;
#[cfg(target_os = "macos")]
pub mod run;
pub mod tolerance;

use std::path::PathBuf;
use std::process::Command;

/// Where the harness reads from: the checkout and what's in it.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The checkout, as `git rev-parse --show-toplevel` spells it.
    pub root: PathBuf,
}

impl Layout {
    /// The checkout the current folder is in.
    pub fn current() -> Result<Self, String> {
        let output = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|error| format!("can't run git: {error}"))?;
        if !output.status.success() {
            return Err("not inside a git checkout".to_owned());
        }
        let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Ok(Self {
            root: PathBuf::from(root),
        })
    }

    pub fn baseline(&self) -> PathBuf {
        self.root.join("contracts").join("baseline")
    }

    pub fn fixture(&self) -> PathBuf {
        self.root.join("fixtures").join("sample-ios-app")
    }

    /// The fixture's project id: the `  id: ` line of its `crampet.yaml`, as `lib.sh` reads it.
    pub fn project_id(&self) -> Result<String, String> {
        let path = self.fixture().join(".crampet").join("crampet.yaml");
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("can't read {}: {error}", path.display()))?;
        text.lines()
            .find_map(|line| line.strip_prefix("  id: "))
            .map(str::to_owned)
            .ok_or_else(|| format!("{} has no project id", path.display()))
    }
}
