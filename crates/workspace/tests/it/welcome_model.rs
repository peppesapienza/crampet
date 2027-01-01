//! The init wizard, the recent projects and the doctor, on canned
//! answers for everything Welcome asks of Engine.

use crate::support;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_engine::doctor::DoctorReport;
use crampet_engine::doctor::{Check, Item, Status};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, ProjectId};
use crampet_projects::config::{Container, IosTarget};
use crampet_projects::{AppTarget, KnownProject, Project, ProjectDescriptor, ProjectKind};
use crampet_workspace::welcome::{
    DoctorChecks, DoctorModel, Doctoring, InitPhase, InitProjectModel, ProjectInitializing,
    RecentProjectListing, RecentProjectsModel, known_project_name,
};
use crampet_workspace::window::CheckoutReference;

fn app(scheme: &str) -> AppTarget {
    AppTarget::Ios(IosTarget::new(
        Container::Project("App.xcodeproj".to_owned()),
        scheme,
        format!("com.example.{scheme}"),
    ))
}

fn sample_descriptor() -> ProjectDescriptor {
    ProjectDescriptor::new(
        ProjectKind::IosNative,
        vec!["found App.xcodeproj".to_owned()],
        vec![app("One"), app("Two")],
    )
}

fn sample_project() -> Project {
    support::fake()
}

/// A Mac with canned answers for everything Welcome asks of Engine.
#[derive(Debug)]
struct FakeServices {
    descriptor: Result<ProjectDescriptor, CrampetError>,
    created: Result<Project, CrampetError>,
    recent: Vec<KnownProject>,
    report: DoctorReport,
    /// What `init_project` was asked.
    requests: Mutex<Vec<AppTarget>>,
}

impl Default for FakeServices {
    fn default() -> Self {
        Self {
            descriptor: Ok(sample_descriptor()),
            created: Ok(sample_project()),
            recent: Vec::new(),
            report: DoctorReport { checks: Vec::new() },
            requests: Mutex::default(),
        }
    }
}

#[async_trait]
impl ProjectInitializing for FakeServices {
    async fn inspect(&self, _root: &Path) -> Result<ProjectDescriptor, CrampetError> {
        self.descriptor.clone()
    }

    async fn init_project(
        &self,
        _root: &Path,
        target: AppTarget,
        _model: Option<&str>,
    ) -> Result<Project, CrampetError> {
        self.requests.lock().unwrap().push(target);
        self.created.clone()
    }
}

#[async_trait]
impl RecentProjectListing for FakeServices {
    async fn recent_projects(&self) -> Vec<KnownProject> {
        self.recent.clone()
    }
}

impl Doctoring for FakeServices {
    fn doctor(&self) -> DoctorChecks {
        let (sender, checks) = DoctorChecks::channel();
        for check in &self.report.checks {
            sender.send(check.clone()).unwrap();
        }
        checks
    }
}

mod init_project_model {
    use super::*;

    fn model(services: FakeServices) -> (Arc<FakeServices>, InitProjectModel) {
        let services = Arc::new(services);
        let model = InitProjectModel::new(support::work_app(), services.clone());
        (services, model)
    }

    #[tokio::test]
    async fn inspecting_shows_what_the_folder_holds() {
        // Given a folder not yet inspected
        let (_, mut model) = model(FakeServices::default());
        assert!(model.descriptor().is_none());

        // When it's inspected
        model.inspect().await;

        // Then the first app is selected
        assert_eq!(model.descriptor(), Some(&sample_descriptor()));
        assert!(model.can_create());
        assert_eq!(
            model.selected_target.as_ref(),
            sample_descriptor().targets.first()
        );
    }

    #[tokio::test]
    async fn creates_the_selected_app() {
        // Given the second app selected
        let (services, mut model) = model(FakeServices::default());
        model.inspect().await;
        model.selected_target = Some(sample_descriptor().targets[1].clone());

        // When the project is created
        let checkout = model.create().await;

        // Then that app is set up
        assert_eq!(
            *services.requests.lock().unwrap(),
            [sample_descriptor().targets[1].clone()]
        );
        assert_eq!(checkout, Some(CheckoutReference::of(&sample_project())));
        assert_eq!(model.phase(), InitPhase::Ready);
    }

    #[tokio::test]
    async fn an_unsupported_folder_cant_be_set_up() {
        // Given a Flutter folder
        let descriptor = ProjectDescriptor::new(
            ProjectKind::Flutter,
            vec!["pubspec.yaml".to_owned()],
            Vec::new(),
        );
        let (_, mut model) = model(FakeServices {
            descriptor: Ok(descriptor),
            ..FakeServices::default()
        });

        // When it's inspected
        model.inspect().await;

        // Then it can't be created
        assert_eq!(
            model.unsupported().map(|e| e.code),
            Some(Code::ProjectUnsupported)
        );
        assert!(!model.can_create());
    }

    #[tokio::test]
    async fn inspection_failure_has_nothing_to_choose_from() {
        // Given an inspection that times out
        let error = CrampetError::new(Code::Timeout, "xcodebuild took too long");
        let (_, mut model) = model(FakeServices {
            descriptor: Err(error.clone()),
            ..FakeServices::default()
        });

        // When the folder is inspected
        model.inspect().await;

        // Then there's only the failure
        assert_eq!(model.failure(), Some(&error));
        assert!(model.descriptor().is_none());
        assert!(!model.can_create());
    }

    #[tokio::test]
    async fn a_failed_creation_keeps_the_choice() {
        // Given a creation that fails
        let error = CrampetError::new(Code::InvalidArguments, "Already a project");
        let (_, mut model) = model(FakeServices {
            created: Err(error.clone()),
            ..FakeServices::default()
        });
        model.inspect().await;

        // When the project is created
        let checkout = model.create().await;

        // Then the failure shows and it can be retried
        assert_eq!(checkout, None);
        assert_eq!(model.failure(), Some(&error));
        assert_eq!(model.descriptor(), Some(&sample_descriptor()));
        assert!(model.can_create());
    }

    #[tokio::test]
    async fn creating_before_inspecting_does_nothing() {
        // Given a folder not inspected
        let (services, mut model) = model(FakeServices::default());

        // When / Then nothing is asked
        assert_eq!(model.create().await, None);
        assert!(services.requests.lock().unwrap().is_empty());
    }
}

mod welcome {
    use super::*;

    #[tokio::test]
    async fn lists_the_recent_projects() {
        // Given one known project
        let known = KnownProject {
            id: ProjectId::new("P"),
            root: support::work_app(),
            seen_at: SystemTime::now(),
        };
        let mut model = RecentProjectsModel::new(Arc::new(FakeServices {
            recent: vec![known.clone()],
            ..FakeServices::default()
        }));

        // When the list loads
        model.load().await;

        // Then it's listed by its folder's name
        assert_eq!(model.projects, std::slice::from_ref(&known));
        assert_eq!(known_project_name(&known), "app");
    }

    #[tokio::test]
    async fn the_doctor_keeps_its_report() {
        // Given a Mac without Xcode
        let failing = DoctorReport {
            checks: vec![Check {
                item: Item::Xcode,
                status: Status::Failed,
                summary: "No Xcode".to_owned(),
                hint: Some("Install Xcode".to_owned()),
            }],
        };
        let mut model = DoctorModel::new(Arc::new(FakeServices {
            report: failing.clone(),
            ..FakeServices::default()
        }));
        assert!(model.report().is_none());

        // When the doctor checks
        model.check_if_needed().await;

        // Then the report says it can't run
        assert_eq!(model.report(), Some(&failing));
        assert_eq!(model.report().map(DoctorReport::can_run), Some(false));
    }

    /// Streams the checks a test sends.
    #[derive(Debug)]
    struct StreamedDoctor(Mutex<Option<DoctorChecks>>);

    impl Doctoring for StreamedDoctor {
        fn doctor(&self) -> DoctorChecks {
            self.0.lock().unwrap().take().expect("one run")
        }
    }

    #[tokio::test]
    async fn the_doctor_shows_each_check_as_it_finishes() {
        // Given a doctor that streams
        let xcode = Check {
            item: Item::Xcode,
            status: Status::Passed,
            summary: "Xcode 27.0".to_owned(),
            hint: None,
        };
        let (sender, checks) = DoctorChecks::channel();
        let mut model = DoctorModel::new(Arc::new(StreamedDoctor(Mutex::new(Some(checks)))));

        // When one check arrives
        // `recheck`'s steps, to look between them while it runs.
        let mut checks = model.start();
        sender.send(xcode.clone()).unwrap();
        model.record(checks.next().await.unwrap());

        // Then it shows before the report
        assert!(model.is_checking());
        assert!(model.report().is_none());
        assert_eq!(model.finished().len(), 1);
        assert_eq!(model.finished().get(&Item::Xcode), Some(&xcode));

        // When the stream ends
        drop(sender);
        assert!(checks.next().await.is_none());
        model.complete();

        // Then the report is complete
        assert!(!model.is_checking());
        assert_eq!(
            model.report(),
            Some(&DoctorReport {
                checks: vec![xcode]
            })
        );
    }
}
