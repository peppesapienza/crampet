use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Architecture {
    Arm64,
    X86_64,
}

impl Architecture {
    /// What this Mac's simulators run, also when Crampet is an `x86_64` process under Rosetta.
    pub(crate) fn host() -> Self {
        static HOST: OnceLock<Architecture> = OnceLock::new();
        *HOST.get_or_init(|| Self::new(has_arm64_hardware()))
    }

    pub(crate) fn new(arm64_hardware: bool) -> Self {
        if arm64_hardware {
            Self::Arm64
        } else {
            Self::X86_64
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Arm64 => "arm64",
            Self::X86_64 => "x86_64",
        }
    }
}

/// `hw.optional.arm64` is the hardware, so 1 under Rosetta too (`target_arch` is how Crampet was
/// compiled); it doesn't exist on an Intel Mac. An arm64 build needs no asking. Read through
/// `sysctl(8)` rather than `sysctlbyname`, which would need `unsafe` (D75).
fn has_arm64_hardware() -> bool {
    if cfg!(target_arch = "aarch64") {
        return true;
    }
    std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.optional.arm64"])
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "1")
}
