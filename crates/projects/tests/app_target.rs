//! Ported from `AppTargetTests` (Swift): picking the target `crampet init` writes, and the one a
//! build of a platform uses.

use crampet_primitives::Platform;
use crampet_primitives::error::Code;
use crampet_projects::config::{Container, IosTarget, Targets};
use crampet_projects::{AppTarget, ProjectDescriptor, ProjectKind};

fn target(scheme: &str, bundle_id: &str) -> AppTarget {
    AppTarget::Ios(IosTarget::new(
        Container::Project("App.xcodeproj".to_owned()),
        scheme,
        bundle_id,
    ))
}

fn app() -> AppTarget {
    target("App", "com.example.app")
}

fn widgets() -> AppTarget {
    target("App", "com.example.app.widgets")
}

fn staging() -> AppTarget {
    target("App Staging", "com.example.app.staging")
}

fn descriptor() -> ProjectDescriptor {
    ProjectDescriptor::new(
        ProjectKind::IosNative,
        vec![],
        vec![app(), widgets(), staging()],
    )
}

#[test]
fn the_only_target_needs_no_choice() {
    let descriptor = ProjectDescriptor::new(ProjectKind::IosNative, vec![], vec![staging()]);
    assert_eq!(descriptor.target(None, None).unwrap(), staging());
}

#[test]
fn a_scheme_or_a_bundle_id_picks_the_only_match() {
    assert_eq!(
        descriptor().target(Some("App Staging"), None).unwrap(),
        staging()
    );
    assert_eq!(
        descriptor()
            .target(None, Some("com.example.app.widgets"))
            .unwrap(),
        widgets()
    );
    assert_eq!(
        descriptor()
            .target(Some("App"), Some("com.example.app"))
            .unwrap(),
        app()
    );
}

#[test]
fn several_matches_are_listed() {
    let error = descriptor().target(Some("App"), None).unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(error.message, "2 apps can be tested here");
    assert_eq!(
        error.hint.as_deref(),
        Some(
            "Choose one by its scheme, and its bundle id if the scheme builds several: \
             scheme `App` in App.xcodeproj: com.example.app (Debug); \
             scheme `App` in App.xcodeproj: com.example.app.widgets (Debug)"
        )
    );
}

#[test]
fn no_match_lists_every_target() {
    let error = descriptor()
        .target(Some("App"), Some("com.example.other"))
        .unwrap_err();
    assert_eq!(
        error.message,
        "No app here has scheme `App` and bundle id `com.example.other`"
    );
    assert!(
        error
            .hint
            .unwrap()
            .ends_with("scheme `App Staging` in App.xcodeproj: com.example.app.staging (Debug)")
    );
}

#[test]
fn an_unsupported_project_has_no_target() {
    let error = ProjectDescriptor::new(ProjectKind::Flutter, vec![], vec![])
        .target(None, None)
        .unwrap_err();
    assert_eq!(error.code, Code::ProjectUnsupported);
}

#[test]
fn a_configs_target_for_a_platform() {
    let ios = IosTarget::new(
        Container::Workspace("App.xcworkspace".to_owned()),
        "App",
        "com.example.app",
    );
    let targets = Targets {
        ios: Some(ios.clone()),
    };

    assert_eq!(targets.target(Platform::Ios).unwrap(), AppTarget::Ios(ios));
    let error = targets.target(Platform::Web).unwrap_err();
    assert_eq!(error.code, Code::Unsupported);
    assert_eq!(error.message, "crampet.yaml has no web target");
    assert_eq!(error.hint.as_deref(), Some("Its targets are for ios"));
}
