//! Opening, creating and inspecting projects, and reading their
//! flows, through Engine (D45).

use crate::support;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crampet_engine::{Engine, EngineConfiguration};

use crampet_flows::FlowSummary;
use crampet_persistence::{IndexStore, ProjectFolder, SqliteProjectRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{FlowId, ProjectId, SystemService};
use crampet_projects::config::{
    AgentRole, Container, IosDevice, IosTarget, Services, ServicesChange, Targets,
};
use crampet_projects::{Project, ProjectConfig, ProjectKind, ProjectRepository};
use support::PROJECT_ID;
use support::flows::{SETTINGS, SIGN_IN, files as flows};

fn engine_storing(store: PathBuf) -> Engine {
    support::engine_on_host(EngineConfiguration::new(store, BTreeMap::new()))
}

fn config(id: &str, container: Container) -> ProjectConfig {
    ProjectConfig::new(
        ProjectId::new(id),
        Targets {
            ios: Some(IosTarget::new(container, "App", "com.example.app")),
        },
    )
    .unwrap()
}

#[tokio::test]
async fn opening_reads_the_config_from_the_nearest_crampet_folder() {
    // Given a project with a folder inside it
    let root = support::project(None, &BTreeMap::new());
    let sources = root.join("App/Sources");
    fs::create_dir_all(&sources).unwrap();
    let engine = support::engine(&[]);

    // When it is opened from its root and from below
    let from_root = engine.open_project(&root).await.unwrap();
    let from_below = engine.open_project(&sources).await.unwrap();

    // Then both are the project the config declares
    assert_eq!(from_root.id(), &ProjectId::new(PROJECT_ID));
    // As Foundation's `resolvingSymlinksInPath`, which keeps `/var` rather than `/private/var`;
    // on Windows it expands TEMP's 8.3 spelling (`RUNNER~1` on CI), so build it as the code does.
    assert_eq!(from_root.root, ProjectFolder::new(&root).root);
    assert_eq!(
        from_root
            .config
            .targets
            .ios
            .as_ref()
            .map(|t| t.scheme.as_str()),
        Some("App")
    );
    assert_eq!(from_below, from_root);
}

#[cfg(unix)]
#[tokio::test]
async fn a_checkout_reached_through_a_link_is_the_same_project() {
    // Given a link to a project
    let root = support::project(None, &BTreeMap::new());
    let link = support::folder().join("linked");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let engine = support::engine(&[]);

    // When / then both paths open the same project
    assert_eq!(
        engine.open_project(&link).await.unwrap(),
        engine.open_project(&root).await.unwrap()
    );
}

#[tokio::test]
async fn a_store_that_cant_be_written_doesnt_stop_opening() {
    // Given a store whose folder would have to be inside a file
    let root = support::project(None, &BTreeMap::new());
    let file = support::folder().join("not-a-folder");
    fs::write(&file, "").unwrap();
    let engine = engine_storing(file.join("store"));

    // When the project is opened
    let project = engine.open_project(&root).await.unwrap();

    // Then it opens with its flows readable
    assert_eq!(engine.flows(&project).await.unwrap(), []);
}

#[cfg(unix)]
#[tokio::test]
async fn a_linked_crampet_folder_is_a_project() {
    // Given a folder whose `.crampet` links to another project's
    let shared = support::project(None, &BTreeMap::new()).join(".crampet");
    let root = support::folder();
    std::os::unix::fs::symlink(&shared, root.join(".crampet")).unwrap();

    // When the folder is opened
    let project = support::engine(&[]).open_project(&root).await.unwrap();

    // Then it is that project
    assert_eq!(project.id(), &ProjectId::new(PROJECT_ID));
}

#[tokio::test]
async fn a_folder_without_crampet_is_refused_and_left_as_it_is() {
    // Given an empty folder
    let folder = support::folder();

    // When the folder is opened
    let error = support::engine(&[])
        .open_project(&folder)
        .await
        .unwrap_err();

    // Then it is refused and stays empty
    assert_eq!(error.code, Code::InvalidArguments);
    assert!(!folder.join(".crampet").exists());
}

#[tokio::test]
async fn opening_records_the_project_in_the_index() {
    // Given a project and an empty store
    let root = support::project(None, &BTreeMap::new());
    let store = support::folder();

    // When the project is opened
    let project = engine_storing(store.clone())
        .open_project(&root)
        .await
        .unwrap();

    // Then the index lists it
    let known =
        SqliteProjectRepository::new(IndexStore::open(&store.join("crampet.sqlite")).unwrap())
            .projects()
            .await
            .unwrap();
    assert_eq!(
        known.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
        [project.id().clone()]
    );
    assert_eq!(known.first().map(|p| p.root.clone()), Some(project.root));
}

#[tokio::test]
async fn recent_projects_are_the_opened_ones_still_there_latest_first() {
    // Given three projects initialised in turn, the first removed since
    let engine = support::engine(&[]);
    assert_eq!(engine.recent_projects().await, Vec::new());
    let mut roots = Vec::new();
    let ids: Vec<String> = (0..3)
        .map(|_| uuid::Uuid::new_v4().to_string().to_uppercase())
        .collect();
    for id in &ids {
        let root = support::folder();
        engine
            .init_project_with_config(
                &root,
                config(id, Container::Project("App.xcodeproj".to_owned())),
            )
            .await
            .unwrap();
        roots.push(root);
    }
    fs::remove_dir_all(roots[0].join(".crampet")).unwrap();
    // When the second is opened again
    engine.open_project(&roots[1]).await.unwrap();
    let recent = engine.recent_projects().await;

    // Then it moves up, and the removed one is left out
    assert_eq!(
        recent.iter().map(|p| p.id.to_string()).collect::<Vec<_>>(),
        [ids[1].clone(), ids[2].clone()]
    );
    assert_eq!(
        recent.first().map(|p| p.root.clone()),
        Some(ProjectFolder::new(&roots[1]).root)
    );
}

#[tokio::test]
async fn checkouts_of_one_project_stay_separate() {
    // Given two checkouts: every clone has the same project.id (D36), each its own `Project` (D45)
    let main = support::project(None, &flows(&[("auth/sign-in.flow.yaml", SIGN_IN)]));
    let worktree = support::project(
        None,
        &flows(&[
            ("auth/sign-in.flow.yaml", SIGN_IN),
            ("settings.flow.yaml", SETTINGS),
        ]),
    );
    let engine = support::engine(&[]);

    // When both are opened
    let first = engine.open_project(&main).await.unwrap();
    let second = engine.open_project(&worktree).await.unwrap();

    // Then each lists its own flows
    let ids = |flows: Vec<FlowSummary>| flows.into_iter().map(|f| f.id).collect::<Vec<_>>();
    assert_eq!(first.id(), second.id());
    assert_eq!(
        ids(engine.flows(&first).await.unwrap()),
        [FlowId::new("auth.sign-in")]
    );
    assert_eq!(
        ids(engine.flows(&second).await.unwrap()),
        [FlowId::new("account.settings"), FlowId::new("auth.sign-in")]
    );
}

#[tokio::test]
async fn a_project_whose_folder_is_gone_is_an_error() {
    // Given an opened project, then removed
    let root = support::project(None, &flows(&[("auth/sign-in.flow.yaml", SIGN_IN)]));
    let engine = support::engine(&[]);
    let project = engine.open_project(&root).await.unwrap();
    fs::remove_dir_all(root.join(".crampet")).unwrap();

    // When its flows are read
    let error = engine.flows(&project).await.unwrap_err();

    // Then the error says to open it where it moved
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(
        error.hint.as_deref(),
        Some("If the project moved, open it again in its new folder")
    );
}

#[tokio::test]
async fn init_writes_the_config_and_gitignore_that_open_reads_back() {
    // Given an empty folder and a config
    let root = support::folder();
    let config = config(
        "0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B",
        Container::Project("App.xcodeproj".to_owned()),
    );
    let engine = support::engine(&[]);

    // When the project is initialised
    let project = engine
        .init_project_with_config(&root, config.clone())
        .await
        .unwrap();

    // Then the files are written and open again
    assert_eq!(project.config, config);
    let crampet = root.join(".crampet");
    assert_eq!(
        ProjectConfig::from_yaml_text(
            &fs::read_to_string(crampet.join("crampet.yaml")).unwrap(),
            None
        )
        .unwrap(),
        config
    );
    assert_eq!(
        fs::read_to_string(crampet.join(".gitignore")).unwrap(),
        "local/\nenv/*.env\n"
    );
    assert_eq!(engine.flows(&project).await.unwrap(), []);
    assert_eq!(engine.open_project(&root).await.unwrap(), project);
    // A second init is refused.
    let again = engine
        .init_project_with_config(&root, config)
        .await
        .unwrap_err();
    assert_eq!(again.code, Code::InvalidArguments);
}

#[tokio::test]
async fn init_adds_to_an_existing_gitignore() {
    // Given a `.gitignore` of the user's own
    let root = support::folder();
    let crampet = root.join(".crampet");
    fs::create_dir_all(&crampet).unwrap();
    fs::write(crampet.join(".gitignore"), "scratch/\n").unwrap();

    // When the project is initialised
    support::engine(&[])
        .init_project_with_config(
            &root,
            config(
                "0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B",
                Container::Workspace("App.xcworkspace".to_owned()),
            ),
        )
        .await
        .unwrap();

    // Then the missing line is appended
    assert_eq!(
        fs::read_to_string(crampet.join(".gitignore")).unwrap(),
        "scratch/\nenv/*.env\n"
    );
}

#[tokio::test]
async fn flows_are_summarised_in_id_order_and_read_by_id() {
    // Given a project with two flows
    let root = support::project(
        None,
        &flows(&[
            ("auth/sign-in.flow.yaml", SIGN_IN),
            ("settings.flow.yaml", SETTINGS),
        ]),
    );
    let engine = support::engine(&[]);
    let project = engine.open_project(&root).await.unwrap();

    // When the flows are listed
    let summaries = engine.flows(&project).await.unwrap();

    // Then they are sorted by id
    assert_eq!(
        summaries,
        [
            FlowSummary {
                id: FlowId::new("account.settings"),
                name: "Open settings".to_owned(),
                intent: "Open the settings from Home".to_owned(),
                tags: vec![],
                environments: vec!["staging".to_owned()],
                path: "settings.flow.yaml".to_owned(),
            },
            FlowSummary {
                id: FlowId::new("auth.sign-in"),
                name: "Sign in".to_owned(),
                intent: "Sign in and land on Home".to_owned(),
                tags: vec!["auth".to_owned(), "smoke".to_owned()],
                environments: vec![],
                path: "auth/sign-in.flow.yaml".to_owned(),
            },
        ]
    );
    let flow = engine
        .flow(&FlowId::new("auth.sign-in"), &project)
        .await
        .unwrap();
    assert_eq!(flow.yaml(), SIGN_IN);
    let unknown = engine
        .flow(&FlowId::new("auth.sign-out"), &project)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, Code::InvalidArguments);
}

#[tokio::test]
async fn flows_that_dont_read_are_an_error() {
    // Given a flow with only its id
    let root = support::project(
        None,
        &flows(&[("broken.flow.yaml", "crampet: 0\nid: broken\n")]),
    );
    let engine = support::engine(&[]);
    let project = engine.open_project(&root).await.unwrap();

    // When the flows are listed
    let error = engine.flows(&project).await.unwrap_err();

    // Then the flow is invalid
    assert_eq!(error.code, Code::FlowInvalid);
}

#[tokio::test]
async fn inspecting_a_react_native_app_says_it_isnt_supported() {
    // A React Native app's `package.json`
    let root = support::folder();
    fs::write(
        root.join("package.json"),
        r#"{ "dependencies": { "react-native": "0.80.0" } }"#,
    )
    .unwrap();

    // When the folder is inspected
    let descriptor = support::engine(&[]).inspect(&root).await.unwrap();

    // Then the kind is React Native, unsupported
    assert_eq!(descriptor.kind, ProjectKind::ReactNative);
    assert!(!descriptor.supported());
}

#[test]
fn printing_the_engine_or_its_configuration_leaves_the_environment_out() {
    // Given a configuration holding secrets
    let configuration = EngineConfiguration::new(
        "/tmp/store",
        BTreeMap::from([("SECRET_PIN".to_owned(), "4321-secret".to_owned())]),
    );

    // When both are printed every way
    let engine = support::engine_on_host(configuration.clone());
    let printed = [
        format!("{configuration:#?}"),
        format!("{configuration}"),
        format!("{engine:?}"),
        format!("{engine:#?}"),
        format!("{:?}", engine.configuration()),
    ];

    // Then no output holds the secret
    assert!(!printed.iter().any(|text| text.contains("4321-secret")));
}

#[tokio::test]
async fn setting_a_roles_agent_writes_it_to_the_projects_config() {
    // Given a project with no model set
    let engine = support::engine(&[]);
    let project = engine
        .open_project(&support::project(None, &flows(&[])))
        .await
        .unwrap();

    // When a model is set, padded, then cleared with a blank one
    let set = Engine::set_agent(AgentRole::Planner, None, Some(" opus\t"), &project).unwrap();
    let written = engine.open_project(&project.root).await.unwrap();
    let reset = Engine::set_agent(AgentRole::Planner, None, Some(" "), &set).unwrap();

    // Then it is written trimmed, and clearing it restores the config
    assert_eq!(
        set.config.agents().get(AgentRole::Planner).model.as_deref(),
        Some("opus")
    );
    assert_eq!(written.config, set.config);
    assert_eq!(reset.config.agents().get(AgentRole::Planner).model, None);
    assert_eq!(reset.config.agents(), project.config.agents());
}

/// A project pinned to an iPhone 17 with every service on.
async fn with_a_pinned_device(engine: &Engine) -> Project {
    let root = support::project(None, &flows(&[]));
    let mut config = engine.open_project(&root).await.unwrap().config;
    config.device.ios = Some(IosDevice {
        model: "iPhone 17".to_owned(),
        os: None,
        services: Services::default(),
    });
    ProjectFolder::new(&root).save(&config).unwrap();
    engine.open_project(&root).await.unwrap()
}

#[tokio::test]
async fn changing_a_service_keeps_what_the_file_says_since() {
    // Given a project changed on disk after `opened` was read
    let engine = support::engine(&[]);
    let opened = with_a_pinned_device(&engine).await;
    let fast = Services::fast().setting(SystemService::Push, true);
    Engine::set_services(&ServicesChange::Replace(fast.clone()), &opened).unwrap();

    // When a service is set through the stale `opened`
    let keep_siri = ServicesChange::Set(vec![SystemService::Siri], true);
    let project = Engine::set_services(&keep_siri, &opened).unwrap();

    // Then both changes hold
    let services = project.config.device.ios.unwrap().services;
    assert_eq!(services, fast.setting(SystemService::Siri, true));
}

#[tokio::test]
async fn a_service_change_that_changes_nothing_leaves_the_files_comments() {
    // Given a commented config
    let engine = support::engine(&[]);
    let project = with_a_pinned_device(&engine).await;
    let file = project.root.join(".crampet/crampet.yaml");
    let commented = format!("# ours\n{}", fs::read_to_string(&file).unwrap());
    fs::write(&file, &commented).unwrap();

    // When a service that is already on is turned on
    let keep_siri = ServicesChange::Set(vec![SystemService::Siri], true);
    Engine::set_services(&keep_siri, &project).unwrap();

    // Then the file isn't rewritten
    assert_eq!(fs::read_to_string(&file).unwrap(), commented);
}
