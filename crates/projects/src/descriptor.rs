//! What `ProjectInspector` finds in a project's folder, and the app `crampet init` picks from it.

use std::fmt;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform};

use crate::config::IosTarget;

/// What `ProjectInspector` found in a project's folder: the kind of app, why it thinks so, and the
/// apps Crampet could build and run from it. An unsupported kind is a finding, not an error:
/// `crampet inspect` prints it, and `check_supported()` turns it into one for `crampet init`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectDescriptor {
    pub kind: ProjectKind,
    /// What the inspector saw, in the order it looked: `found SampleApp.xcodeproj`,
    /// `package.json depends on react-native`, `scheme SampleApp builds SampleApp (…)`.
    pub evidence: Vec<String>,
    /// Every app a scheme builds, in container and scheme order; empty unless `kind` is supported.
    pub targets: Vec<AppTarget>,
}

impl ProjectDescriptor {
    pub fn new(kind: ProjectKind, evidence: Vec<String>, targets: Vec<AppTarget>) -> Self {
        Self {
            kind,
            evidence,
            targets,
        }
    }

    /// Whether Crampet can test this kind of project; v1 tests native iOS apps only.
    pub fn supported(&self) -> bool {
        self.kind.is_supported()
    }

    /// Fails with `PROJECT_UNSUPPORTED` when Crampet can't test this kind of project, or no
    /// scheme builds an iOS app.
    pub fn check_supported(&self) -> Result<(), CrampetError> {
        if !self.supported() {
            return Err(CrampetError::new(
                Code::ProjectUnsupported,
                self.kind.unsupported_message(),
            )
            .with_hint(
                "Crampet tests native iOS apps for now: point it at a folder with the app's \
                     .xcodeproj or .xcworkspace.",
            ));
        }
        if self.targets.is_empty() {
            return Err(
                CrampetError::new(Code::ProjectUnsupported, "No scheme builds an iOS app")
                    .with_hint(
                        "Share the app's scheme in Xcode (Product › Scheme › Manage Schemes…) so \
                     `xcodebuild -list` sees it.",
                    ),
            );
        }
        Ok(())
    }

    /// The one target `crampet init` writes: the only one, or the one with this scheme and bundle
    /// id (either is enough when it's the only match). Fails as `check_supported()`, and with
    /// `INVALID_ARGS`, listing the targets, when none or several match.
    pub fn target(
        &self,
        scheme: Option<&str>,
        bundle_id: Option<&str>,
    ) -> Result<AppTarget, CrampetError> {
        self.check_supported()?;
        let matches: Vec<&AppTarget> = self
            .targets
            .iter()
            .filter(|target| target.matches(scheme, bundle_id))
            .collect();
        if let [only] = matches.as_slice() {
            return Ok((*only).clone());
        }
        let listed: Vec<String> = if matches.is_empty() {
            self.targets.iter().map(ToString::to_string).collect()
        } else {
            matches.iter().map(ToString::to_string).collect()
        };
        let message = if matches.is_empty() {
            // Only a scheme or a bundle id can rule out every target.
            let parts: Vec<String> = [
                scheme.map(|scheme| format!("scheme `{scheme}`")),
                bundle_id.map(|bundle_id| format!("bundle id `{bundle_id}`")),
            ]
            .into_iter()
            .flatten()
            .collect();
            format!("No app here has {}", parts.join(" and "))
        } else {
            format!("{} apps can be tested here", matches.len())
        };
        Err(
            CrampetError::new(Code::InvalidArguments, message).with_hint(format!(
                "Choose one by its scheme, and its bundle id if the scheme builds several: {}",
                listed.join("; ")
            )),
        )
    }
}

/// The stack a project is built with. Only `IosNative` is supported in v1; the others are
/// recognised so Crampet can say why it can't test them (docs/02-architecture.md §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectKind {
    IosNative,
    ReactNative,
    Expo,
    Flutter,
    AndroidNative,
    /// A web app, or one in a native shell (Capacitor, Cordova).
    Web,
    Unknown,
}

crate::keywords!(ProjectKind {
    IosNative => "iosNative",
    ReactNative => "reactNative",
    Expo => "expo",
    Flutter => "flutter",
    AndroidNative => "androidNative",
    Web => "web",
    Unknown => "unknown",
});

impl ProjectKind {
    pub fn is_supported(self) -> bool {
        self == ProjectKind::IosNative
    }

    /// What `crampet inspect` and the app call the kind.
    pub fn title(self) -> &'static str {
        match self {
            ProjectKind::IosNative => "Native iOS app",
            ProjectKind::ReactNative => "React Native app",
            ProjectKind::Expo => "Expo app",
            ProjectKind::Flutter => "Flutter app",
            ProjectKind::AndroidNative => "Native Android app",
            ProjectKind::Web => "Web app",
            ProjectKind::Unknown => "Unknown",
        }
    }

    fn unsupported_message(self) -> &'static str {
        match self {
            ProjectKind::IosNative => "This is a native iOS project",
            ProjectKind::ReactNative => {
                "This is a React Native project, which Crampet doesn't support yet"
            }
            ProjectKind::Expo => "This is an Expo project, which Crampet doesn't support yet",
            ProjectKind::Flutter => "This is a Flutter project, which Crampet doesn't support yet",
            ProjectKind::AndroidNative => {
                "This is an Android project, which Crampet doesn't support yet"
            }
            ProjectKind::Web => "This is a web project, which Crampet doesn't support",
            ProjectKind::Unknown => "No Xcode project or workspace found",
        }
    }
}

/// An app Crampet can build and run, per platform. `BuildStrategy` builds one; `crampet init`
/// writes the chosen one to `crampet.yaml`'s `targets`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AppTarget {
    Ios(IosTarget),
}

impl AppTarget {
    pub fn platform(&self) -> Platform {
        match self {
            AppTarget::Ios(_) => Platform::Ios,
        }
    }

    /// What the app installs and launches as: the bundle id on iOS.
    pub fn app_id(&self) -> &str {
        match self {
            AppTarget::Ios(ios) => &ios.bundle_id,
        }
    }

    fn matches(&self, scheme: Option<&str>, bundle_id: Option<&str>) -> bool {
        match self {
            AppTarget::Ios(ios) => {
                scheme.is_none_or(|scheme| scheme == ios.scheme)
                    && bundle_id.is_none_or(|bundle_id| bundle_id == ios.bundle_id)
            }
        }
    }
}

impl fmt::Display for AppTarget {
    /// `` scheme `App` in App.xcodeproj: com.example.app (Debug) ``.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppTarget::Ios(ios) => write!(
                f,
                "scheme `{}` in {}: {} ({})",
                ios.scheme,
                ios.container.path(),
                ios.bundle_id,
                ios.configuration
            ),
        }
    }
}
