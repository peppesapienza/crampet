//! Opening, creating and inspecting projects, and reading their
//! flows, through Engine (D45).

mod support;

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
use crampet_projects::{ProjectConfig, ProjectKind, ProjectRepository};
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
    let root = support::project(None, &BTreeMap::new());
    let sources = root.join("App/Sources");
    fs::create_dir_all(&sources).unwrap();
    let engine = support::engine(&[]);

    let from_root = engine.open_project(&root).await.unwrap();
    let from_below = engine.open_project(&sources).await.unwrap();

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
    let root = support::project(None, &BTreeMap::new());
    let link = support::folder().join("linked");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let engine = support::engine(&[]);

    assert_eq!(
        engine.open_project(&link).await.unwrap(),
        engine.open_project(&root).await.unwrap()
    );
}

#[tokio::test]
async fn a_store_that_cant_be_written_doesnt_stop_opening() {
    let root = support::project(None, &BTreeMap::new());
    // The store's folder would have to be inside a file.
    let file = support::folder().join("not-a-folder");
    fs::write(&file, "").unwrap();
    let engine = engine_storing(file.join("store"));

    let project = engine.open_project(&root).await.unwrap();

    assert_eq!(engine.flows(&project).await.unwrap(), []);
}

#[cfg(unix)]
#[tokio::test]
async fn a_linked_crampet_folder_is_a_project() {
    let shared = support::project(None, &BTreeMap::new()).join(".crampet");
    let root = support::folder();
    std::os::unix::fs::symlink(&shared, root.join(".crampet")).unwrap();

    let project = support::engine(&[]).open_project(&root).await.unwrap();

    assert_eq!(project.id(), &ProjectId::new(PROJECT_ID));
}

#[tokio::test]
async fn a_folder_without_crampet_is_not_a_project() {
    let folder = support::folder();

    let error = support::engine(&[])
        .open_project(&folder)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
    // Nothing is created in a folder that isn't a project.
    assert!(!folder.join(".crampet").exists());
}

#[tokio::test]
async fn opening_records_the_project_in_the_index() {
    let root = support::project(None, &BTreeMap::new());
    let store = support::folder();

    let project = engine_storing(store.clone())
        .open_project(&root)
        .await
        .unwrap();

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
async fn recent_projects_are_the_opened_ones_that_are_still_there() {
    let engine = support::engine(&[]);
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
    // Opening again moves a project up.
    engine.open_project(&roots[1]).await.unwrap();

    let recent = engine.recent_projects().await;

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
async fn no_project_has_been_opened_yet() {
    assert_eq!(support::engine(&[]).recent_projects().await, Vec::new());
}

#[tokio::test]
async fn checkouts_of_one_project_stay_separate() {
    // Every clone and worktree has the same project.id (D36); each is its own `Project` (D45).
    let main = support::project(None, &flows(&[("auth/sign-in.flow.yaml", SIGN_IN)]));
    let worktree = support::project(
        None,
        &flows(&[
            ("auth/sign-in.flow.yaml", SIGN_IN),
            ("settings.flow.yaml", SETTINGS),
        ]),
    );
    let engine = support::engine(&[]);

    let first = engine.open_project(&main).await.unwrap();
    let second = engine.open_project(&worktree).await.unwrap();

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
    let root = support::project(None, &flows(&[("auth/sign-in.flow.yaml", SIGN_IN)]));
    let engine = support::engine(&[]);
    let project = engine.open_project(&root).await.unwrap();
    fs::remove_dir_all(root.join(".crampet")).unwrap();

    let error = engine.flows(&project).await.unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(
        error.hint.as_deref(),
        Some("If the project moved, open it again in its new folder")
    );
}

#[tokio::test]
async fn init_writes_the_config_flows_and_gitignore() {
    let root = support::folder();
    let config = config(
        "0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B",
        Container::Project("App.xcodeproj".to_owned()),
    );
    let engine = support::engine(&[]);

    let project = engine
        .init_project_with_config(&root, config.clone())
        .await
        .unwrap();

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

    let again = engine
        .init_project_with_config(&root, config)
        .await
        .unwrap_err();
    assert_eq!(again.code, Code::InvalidArguments);
}

#[tokio::test]
async fn init_adds_to_an_existing_gitignore() {
    let root = support::folder();
    let crampet = root.join(".crampet");
    fs::create_dir_all(&crampet).unwrap();
    fs::write(crampet.join(".gitignore"), "scratch/\n").unwrap();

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

    assert_eq!(
        fs::read_to_string(crampet.join(".gitignore")).unwrap(),
        "scratch/\nenv/*.env\n"
    );
}

#[tokio::test]
async fn flows_are_summarised_in_id_order() {
    let root = support::project(
        None,
        &flows(&[
            ("auth/sign-in.flow.yaml", SIGN_IN),
            ("settings.flow.yaml", SETTINGS),
        ]),
    );
    let engine = support::engine(&[]);
    let project = engine.open_project(&root).await.unwrap();

    let summaries = engine.flows(&project).await.unwrap();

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
    let root = support::project(
        None,
        &flows(&[("broken.flow.yaml", "crampet: 0\nid: broken\n")]),
    );
    let engine = support::engine(&[]);
    let project = engine.open_project(&root).await.unwrap();

    let error = engine.flows(&project).await.unwrap_err();

    assert_eq!(error.code, Code::FlowInvalid);
}

#[tokio::test]
async fn inspecting_tells_the_kind() {
    let root = support::folder();
    fs::write(
        root.join("package.json"),
        r#"{ "dependencies": { "react-native": "0.80.0" } }"#,
    )
    .unwrap();

    let descriptor = support::engine(&[]).inspect(&root).await.unwrap();

    assert_eq!(descriptor.kind, ProjectKind::ReactNative);
    assert!(!descriptor.supported());
}

#[test]
fn the_configuration_prints_without_the_environment() {
    let configuration = EngineConfiguration::new(
        "/tmp/store",
        BTreeMap::from([("SECRET_PIN".to_owned(), "4321".to_owned())]),
    );

    assert!(!format!("{configuration:#?}").contains("4321"));
    assert!(!format!("{configuration}").contains("4321"));
    assert!(!format!("{:?}", support::engine_on_host(configuration)).contains("4321"));
}

/// No Swift row: `Engine.setAgent` is the app's Agents screen's, which no Swift test covers.
#[tokio::test]
async fn setting_a_roles_agent_writes_it_to_the_projects_config() {
    let engine = support::engine(&[]);
    let project = engine
        .open_project(&support::project(None, &flows(&[])))
        .await
        .unwrap();

    let set = Engine::set_agent(AgentRole::Planner, None, Some(" opus\t"), &project).unwrap();
    let written = engine.open_project(&project.root).await.unwrap();
    let reset = Engine::set_agent(AgentRole::Planner, None, Some(" "), &set).unwrap();

    assert_eq!(
        set.config.agents().get(AgentRole::Planner).model.as_deref(),
        Some("opus")
    );
    assert_eq!(written.config, set.config);
    assert_eq!(reset.config.agents().get(AgentRole::Planner).model, None);
    assert_eq!(reset.config.agents(), project.config.agents());
}

#[tokio::test]
async fn changing_a_service_keeps_what_the_file_says_since() {
    let engine = support::engine(&[]);
    let root = support::project(None, &flows(&[]));
    let mut config = engine.open_project(&root).await.unwrap().config;
    config.device.ios = Some(IosDevice {
        model: "iPhone 17".to_owned(),
        os: None,
        services: Services::default(),
    });
    ProjectFolder::new(&root).save(&config).unwrap();
    let opened = engine.open_project(&root).await.unwrap();

    let fast = Services::fast().setting(SystemService::Push, true);
    Engine::set_services(&ServicesChange::Replace(fast.clone()), &opened).unwrap();
    // `opened` still has every service on.
    let keep_siri = ServicesChange::Set(vec![SystemService::Siri], true);
    let project = Engine::set_services(&keep_siri, &opened).unwrap();

    let services = project.config.device.ios.clone().unwrap().services;
    assert_eq!(services, fast.setting(SystemService::Siri, true));

    // No difference: the file keeps its comments.
    let file = root.join(".crampet/crampet.yaml");
    let commented = format!("# ours\n{}", fs::read_to_string(&file).unwrap());
    fs::write(&file, &commented).unwrap();
    Engine::set_services(&keep_siri, &project).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), commented);
}
