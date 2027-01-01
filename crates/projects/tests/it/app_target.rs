//! Picking the target `crampet init` writes, and the one a build of a platform uses.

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
fn a_target_is_picked_when_only_one_matches() {
    // Given projects with one target or several
    let only = ProjectDescriptor::new(ProjectKind::IosNative, vec![], vec![staging()]);
    let cases = [
        ("the only target", &only, None, None, staging()),
        (
            "by scheme",
            &descriptor(),
            Some("App Staging"),
            None,
            staging(),
        ),
        (
            "by bundle id",
            &descriptor(),
            None,
            Some("com.example.app.widgets"),
            widgets(),
        ),
        (
            "by both",
            &descriptor(),
            Some("App"),
            Some("com.example.app"),
            app(),
        ),
    ];
    for (name, descriptor, scheme, bundle_id, expected) in cases {
        // When / Then the match is picked
        assert_eq!(
            descriptor.target(scheme, bundle_id).unwrap(),
            expected,
            "{name}"
        );
    }
}

#[test]
fn several_matches_are_listed_to_choose_from() {
    // When a scheme builds two apps
    let error = descriptor().target(Some("App"), None).unwrap_err();

    // Then both are listed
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
    // When nothing matches
    let error = descriptor()
        .target(Some("App"), Some("com.example.other"))
        .unwrap_err();

    // Then every target is listed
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
    // When a Flutter project is asked for one
    let error = ProjectDescriptor::new(ProjectKind::Flutter, vec![], vec![])
        .target(None, None)
        .unwrap_err();

    // Then it's unsupported
    assert_eq!(error.code, Code::ProjectUnsupported);
}

#[test]
fn a_config_has_a_target_only_for_its_platforms() {
    // Given a config with an iOS target
    let ios = IosTarget::new(
        Container::Workspace("App.xcworkspace".to_owned()),
        "App",
        "com.example.app",
    );
    let targets = Targets {
        ios: Some(ios.clone()),
    };

    // When / Then iOS gets it
    assert_eq!(targets.target(Platform::Ios).unwrap(), AppTarget::Ios(ios));

    // And web is refused
    let error = targets.target(Platform::Web).unwrap_err();
    assert_eq!(error.code, Code::Unsupported);
    assert_eq!(error.message, "crampet.yaml has no web target");
    assert_eq!(error.hint.as_deref(), Some("Its targets are for ios"));
}
