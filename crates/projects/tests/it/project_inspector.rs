//! `ProjectInspector` over temporary folders and the fixture app, with `xcodebuild` faked.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::config::{Container, IosTarget};
use crampet_projects::{AppTarget, ProjectInspector, ProjectKind, XcodeApp, XcodeProjectReader};

fn xcode_app(target: &str, bundle_id: &str, configuration: &str) -> XcodeApp {
    XcodeApp {
        target: target.to_owned(),
        bundle_id: bundle_id.to_owned(),
        configuration: configuration.to_owned(),
    }
}

fn app() -> XcodeApp {
    xcode_app("App", "com.example.app", "Debug")
}

fn project(path: &str) -> Container {
    Container::Project(path.to_owned())
}

fn workspace(path: &str) -> Container {
    Container::Workspace(path.to_owned())
}

fn ios(container: Container, scheme: &str, bundle_id: &str) -> AppTarget {
    AppTarget::Ios(IosTarget::new(container, scheme, bundle_id))
}

/// A fresh temporary folder with `paths` in it: a path ending in `/` is a folder.
fn folder(paths: &[&str]) -> PathBuf {
    folder_with(&paths.iter().map(|path| (*path, "")).collect::<Vec<_>>())
}

/// A fresh temporary folder with `files` (path → contents) in it: a path ending in `/` is a folder.
fn folder_with(files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("crampet-inspector-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    for (path, contents) in files {
        let url = root.join(path);
        if path.ends_with('/') {
            fs::create_dir_all(&url).unwrap();
        } else {
            fs::create_dir_all(url.parent().unwrap()).unwrap();
            fs::write(&url, contents).unwrap();
        }
    }
    root
}

/// Answers from fixed tables and records the containers it was asked about.
#[derive(Default, Clone)]
struct FakeXcodeReader {
    schemes: BTreeMap<String, Vec<String>>,
    apps: BTreeMap<String, Vec<XcodeApp>>,
    error: Option<CrampetError>,
    delay: Duration,
    asked: Arc<Mutex<Vec<Container>>>,
}

impl FakeXcodeReader {
    fn new(schemes: &[(&str, &[&str])], apps: &[(&str, Vec<XcodeApp>)]) -> Self {
        Self {
            schemes: schemes
                .iter()
                .map(|(path, names)| {
                    (
                        (*path).to_owned(),
                        names.iter().map(|name| (*name).to_owned()).collect(),
                    )
                })
                .collect(),
            apps: apps
                .iter()
                .map(|(scheme, apps)| ((*scheme).to_owned(), apps.clone()))
                .collect(),
            ..Self::default()
        }
    }

    fn containers(&self) -> Vec<Container> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait]
impl XcodeProjectReader for FakeXcodeReader {
    async fn schemes(
        &self,
        container: &Container,
        _root: &Path,
    ) -> Result<Vec<String>, CrampetError> {
        self.asked.lock().unwrap().push(container.clone());
        tokio::time::sleep(self.delay).await;
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        Ok(self
            .schemes
            .get(container.path())
            .cloned()
            .unwrap_or_default())
    }

    async fn apps(
        &self,
        scheme: &str,
        _container: &Container,
        _root: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError> {
        Ok(self.apps.get(scheme).cloned().unwrap_or_default())
    }
}

#[tokio::test]
async fn a_native_app_at_the_root_is_supported() {
    // Given a project with an app and a scheme that builds none
    let root = folder(&[
        "App.xcodeproj/",
        "App/ContentView.swift",
        "App/Assets.xcassets/",
    ]);
    let reader = FakeXcodeReader::new(
        &[("App.xcodeproj", &["App", "AppKitTools"])],
        &[("App", vec![app()])],
    );

    // When inspected
    let descriptor = ProjectInspector::new(reader).inspect(&root).await.unwrap();

    // Then the app is its one target, with the evidence
    assert_eq!(descriptor.kind, ProjectKind::IosNative);
    assert!(descriptor.supported());
    assert_eq!(
        descriptor.targets,
        [ios(project("App.xcodeproj"), "App", "com.example.app")]
    );
    assert_eq!(
        descriptor.evidence,
        [
            "found `App.xcodeproj`",
            "scheme `App` builds `App` (com.example.app, Debug)",
            "scheme `AppKitTools` builds no iOS app",
        ]
    );
    descriptor.check_supported().unwrap();
}

#[tokio::test]
async fn every_app_of_every_scheme_is_a_target() {
    // Given two schemes building different apps
    let root = folder(&["App.xcodeproj/"]);
    let reader = FakeXcodeReader::new(
        &[("App.xcodeproj", &["App", "App Staging"])],
        &[
            ("App", vec![app()]),
            (
                "App Staging",
                vec![xcode_app("App", "com.example.app.staging", "Staging")],
            ),
        ],
    );

    // When inspected
    let descriptor = ProjectInspector::new(reader).inspect(&root).await.unwrap();

    // Then both are targets, with their configurations
    assert_eq!(
        descriptor.targets,
        [
            ios(project("App.xcodeproj"), "App", "com.example.app"),
            AppTarget::Ios(
                IosTarget::new(
                    project("App.xcodeproj"),
                    "App Staging",
                    "com.example.app.staging"
                )
                .with_configuration("Staging")
            ),
        ]
    );
}

#[tokio::test]
async fn a_workspace_is_read_instead_of_its_project() {
    // Given a CocoaPods layout
    let root = folder(&[
        "ios/App.xcworkspace/",
        "ios/App.xcodeproj/",
        "ios/Pods/Pods.xcodeproj/",
    ]);
    let reader = FakeXcodeReader::new(
        &[("ios/App.xcworkspace", &["App"])],
        &[("App", vec![app()])],
    );

    // When inspected
    let descriptor = ProjectInspector::new(reader.clone())
        .inspect(&root)
        .await
        .unwrap();

    // Then only the workspace is asked, and Pods is skipped
    assert_eq!(reader.containers(), [workspace("ios/App.xcworkspace")]);
    assert_eq!(
        descriptor.targets,
        [ios(
            workspace("ios/App.xcworkspace"),
            "App",
            "com.example.app"
        )]
    );
    assert_eq!(
        descriptor.evidence,
        [
            "found `ios/App.xcworkspace`",
            "found `ios/App.xcodeproj`",
            "`ios/App.xcodeproj` is read through `ios/App.xcworkspace`",
            "scheme `App` builds `App` (com.example.app, Debug)",
        ]
    );
}

#[tokio::test]
async fn projects_are_looked_for_two_folders_down_nearest_first() {
    // Given projects at several depths, and in folders to skip
    let root = folder(&[
        "apps/ios/Deep.xcodeproj/",
        "Root.xcodeproj/",
        "ios/Mid.xcodeproj/",
        "App.iOS/Dot.xcodeproj/",
        "a/b/c/TooDeep.xcodeproj/",
        "node_modules/lib/Lib.xcodeproj/",
        ".hidden/Hidden.xcodeproj/",
        "Root.xcodeproj/project.xcworkspace/",
    ]);
    let reader = FakeXcodeReader::default();

    // When inspected
    ProjectInspector::new(reader.clone())
        .inspect(&root)
        .await
        .unwrap();

    // Then the near ones are read, nearest first
    assert_eq!(
        reader.containers(),
        [
            project("Root.xcodeproj"),
            project("App.iOS/Dot.xcodeproj"),
            project("ios/Mid.xcodeproj"),
            project("apps/ios/Deep.xcodeproj"),
        ]
    );
}

#[tokio::test]
async fn a_workspace_elsewhere_does_not_hide_the_app() {
    // Given an app's project and an unrelated workspace
    let root = folder(&["App.xcodeproj/", "Tools/Tools.xcworkspace/"]);
    let reader = FakeXcodeReader::new(
        &[
            ("App.xcodeproj", &["App"]),
            ("Tools/Tools.xcworkspace", &["Lint"]),
        ],
        &[("App", vec![app()])],
    );

    // When inspected
    let descriptor = ProjectInspector::new(reader.clone())
        .inspect(&root)
        .await
        .unwrap();

    // Then both are read and the app is found
    assert_eq!(
        reader.containers(),
        [
            workspace("Tools/Tools.xcworkspace"),
            project("App.xcodeproj")
        ]
    );
    assert_eq!(
        descriptor.targets,
        [ios(project("App.xcodeproj"), "App", "com.example.app")]
    );
}

#[tokio::test]
async fn the_same_app_in_two_workspaces_is_one_target() {
    // Given two workspaces with a scheme in common
    let root = folder(&["App.xcworkspace/", "App-Dev.xcworkspace/", "App.xcodeproj/"]);
    let reader = FakeXcodeReader::new(
        &[
            ("App.xcworkspace", &["App"]),
            ("App-Dev.xcworkspace", &["App", "Dev"]),
        ],
        &[
            ("App", vec![app()]),
            (
                "Dev",
                vec![xcode_app("App", "com.example.app.dev", "Debug")],
            ),
        ],
    );

    // When inspected
    let descriptor = ProjectInspector::new(reader).inspect(&root).await.unwrap();

    // Then the app is listed once, and the evidence says so
    assert_eq!(
        descriptor.targets,
        [
            ios(workspace("App-Dev.xcworkspace"), "App", "com.example.app"),
            ios(
                workspace("App-Dev.xcworkspace"),
                "Dev",
                "com.example.app.dev"
            ),
        ]
    );
    assert!(
        descriptor.evidence.contains(
            &"scheme `App` in `App.xcworkspace` builds the same app as in `App-Dev.xcworkspace`"
                .to_owned()
        )
    );
}

#[tokio::test]
async fn slow_schemes_time_out() {
    // Given a reader slower than the limit
    let root = folder(&["App.xcodeproj/"]);
    let reader = FakeXcodeReader {
        delay: Duration::from_secs(30),
        ..FakeXcodeReader::new(&[("App.xcodeproj", &["App"])], &[])
    };

    // When inspected
    let error = ProjectInspector::new(reader)
        .with_time_limit(Duration::from_millis(50))
        .inspect(&root)
        .await
        .unwrap_err();

    // Then it times out
    assert_eq!(error.code, Code::Timeout);
}

#[tokio::test]
async fn an_ios_project_without_apps_is_not_testable() {
    // Given a scheme that builds no app
    let root = folder(&["Kit.xcodeproj/"]);
    let reader = FakeXcodeReader::new(&[("Kit.xcodeproj", &["Kit"])], &[]);

    // When inspected
    let descriptor = ProjectInspector::new(reader).inspect(&root).await.unwrap();

    // Then it's iOS, with nothing to test
    assert_eq!(descriptor.kind, ProjectKind::IosNative);
    assert_eq!(descriptor.targets, []);
    let error = descriptor.check_supported().unwrap_err();
    assert_eq!(error.code, Code::ProjectUnsupported);
    assert_eq!(error.message, "No scheme builds an iOS app");
}

#[tokio::test]
async fn reader_errors_pass_through() {
    // Given a reader with no Xcode
    let root = folder(&["App.xcodeproj/"]);
    let reader = FakeXcodeReader {
        error: Some(CrampetError::new(Code::ToolchainMissing, "no Xcode")),
        ..FakeXcodeReader::default()
    };

    // When inspected
    let error = ProjectInspector::new(reader)
        .inspect(&root)
        .await
        .unwrap_err();

    // Then its error comes out
    assert_eq!(error.code, Code::ToolchainMissing);
}

#[tokio::test]
async fn a_file_is_not_a_project() {
    // Given a file
    let file = folder(&["notes.txt"]).join("notes.txt");

    // When it's inspected
    let error = ProjectInspector::new(FakeXcodeReader::default())
        .inspect(&file)
        .await
        .unwrap_err();

    // Then it's a bad argument
    assert_eq!(error.code, Code::InvalidArguments);
}

struct Stack {
    files: &'static [(&'static str, &'static str)],
    kind: ProjectKind,
    evidence: &'static str,
    message: &'static str,
}

const STACKS: [Stack; 8] = [
    Stack {
        files: &[
            (
                "package.json",
                r#"{ "dependencies": { "react": "19.0.0", "react-native": "0.80.0" } }"#,
            ),
            ("ios/App.xcworkspace/", ""),
            ("android/build.gradle", ""),
        ],
        kind: ProjectKind::ReactNative,
        evidence: "`package.json` depends on react-native",
        message: "This is a React Native project, which Crampet doesn't support yet",
    },
    Stack {
        files: &[(
            "package.json",
            r#"{ "dependencies": { "expo": "54.0.0", "react-native": "0.80.0" } }"#,
        )],
        kind: ProjectKind::Expo,
        evidence: "`package.json` depends on expo",
        message: "This is an Expo project, which Crampet doesn't support yet",
    },
    Stack {
        files: &[
            (
                "pubspec.yaml",
                "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n",
            ),
            ("ios/Runner.xcworkspace/", ""),
        ],
        kind: ProjectKind::Flutter,
        evidence: "`pubspec.yaml` depends on the Flutter SDK",
        message: "This is a Flutter project, which Crampet doesn't support yet",
    },
    Stack {
        files: &[("settings.gradle.kts", ""), ("app/build.gradle.kts", "")],
        kind: ProjectKind::AndroidNative,
        evidence: "found `settings.gradle.kts`",
        message: "This is an Android project, which Crampet doesn't support yet",
    },
    Stack {
        files: &[
            (
                "package.json",
                r#"{ "devDependencies": { "@capacitor/ios": "7.0.0" } }"#,
            ),
            ("ios/App/App.xcworkspace/", ""),
        ],
        kind: ProjectKind::Web,
        evidence: "`package.json` depends on @capacitor/ios, so it's a web app in a native shell",
        message: "This is a web project, which Crampet doesn't support",
    },
    Stack {
        files: &[(
            "package.json",
            r#"{ "dependencies": { "next": "16.0.0" } }"#,
        )],
        kind: ProjectKind::Web,
        evidence: "found `package.json` and no mobile app",
        message: "This is a web project, which Crampet doesn't support",
    },
    Stack {
        files: &[("Package.swift", ""), ("Sources/Kit/Kit.swift", "")],
        kind: ProjectKind::Unknown,
        evidence: "a Swift package alone builds no iOS app: it needs an Xcode project",
        message: "No Xcode project or workspace found",
    },
    Stack {
        files: &[("README.md", "")],
        kind: ProjectKind::Unknown,
        evidence: "",
        message: "No Xcode project or workspace found",
    },
];

#[tokio::test]
async fn unsupported_stacks_are_reported() {
    // Given a folder of each stack Crampet can't test
    for stack in STACKS {
        let root = folder_with(stack.files);
        let reader = FakeXcodeReader::default();

        // When inspected
        let descriptor = ProjectInspector::new(reader.clone())
            .inspect(&root)
            .await
            .unwrap();

        // Then it's named and refused, without asking Xcode
        let kind = stack.kind;
        assert_eq!(descriptor.kind, kind);
        assert!(!descriptor.supported(), "{kind:?}");
        assert!(descriptor.targets.is_empty(), "{kind:?}");
        assert!(reader.containers().is_empty(), "{kind:?}");
        if !stack.evidence.is_empty() {
            assert!(
                descriptor.evidence.contains(&stack.evidence.to_owned()),
                "{kind:?}: {:?}",
                descriptor.evidence
            );
        }
        let error = descriptor.check_supported().unwrap_err();
        assert_eq!(error.code, Code::ProjectUnsupported, "{kind:?}");
        assert_eq!(error.message, stack.message);
        assert!(error.hint.is_some(), "{kind:?}");
    }
}

#[tokio::test]
async fn an_invalid_package_json_does_not_hide_the_app() {
    // Given a broken `package.json` beside a project
    let root = folder_with(&[("package.json", "{ not json"), ("App.xcodeproj/", "")]);

    // When inspected
    let descriptor = ProjectInspector::new(FakeXcodeReader::default())
        .inspect(&root)
        .await
        .unwrap();

    // Then it's a native app, and the evidence says why
    assert_eq!(descriptor.kind, ProjectKind::IosNative);
    assert!(
        descriptor
            .evidence
            .contains(&"`package.json` isn't valid JSON".to_owned())
    );
}

#[tokio::test]
async fn the_fixture_app_is_a_native_ios_app() {
    // Given the fixture app
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sample-ios-app");
    let reader = FakeXcodeReader::new(
        &[("SampleApp.xcodeproj", &["SampleApp"])],
        &[(
            "SampleApp",
            vec![xcode_app(
                "SampleApp",
                "dev.crampet.fixtures.sampleapp",
                "Debug",
            )],
        )],
    );

    // When inspected
    let descriptor = ProjectInspector::new(reader.clone())
        .inspect(&root)
        .await
        .unwrap();

    // Then it's the target its `crampet.yaml` records
    assert_eq!(descriptor.kind, ProjectKind::IosNative);
    assert_eq!(reader.containers(), [project("SampleApp.xcodeproj")]);
    assert_eq!(
        descriptor.evidence,
        [
            "found `SampleApp.xcodeproj`",
            "scheme `SampleApp` builds `SampleApp` (dev.crampet.fixtures.sampleapp, Debug)",
        ]
    );
    assert_eq!(
        descriptor.target(None, None).unwrap(),
        ios(
            project("SampleApp.xcodeproj"),
            "SampleApp",
            "dev.crampet.fixtures.sampleapp"
        )
    );
}
