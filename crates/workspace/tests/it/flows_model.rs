use crate::support;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_execution::{RecordedResult, RunResultStatus};
use crampet_flows::{Flow, Grade};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, FlowSnapshotId, RunId};
use crampet_projects::Project;
use crampet_workspace::flows::{FlowCatalog, FlowsModel, FlowsPhase};

const SIGN_IN: &str = r#"crampet: 0
id: auth.sign-in
name: Sign in
intent: Sign in and land on Home
tags: [auth, smoke]
steps:
  - id: s1
    intent: Open the sign-in screen
    tapOn:
      selector: { id: "welcome.signIn" }
      fallbacks: [{ role: button, label: "Sign in" }]
  - id: s2
    intent: Enter the password
    inputText:
      selector: { label: "Password" }
      text: "${secrets.PASSWORD}"
  - id: s3
    intent: Home shows
    assertVisible:
      selector: { id: "home.title" }
    locked: true
"#;

const SETTINGS: &str = r"crampet: 0
id: account.settings
name: Open settings
intent: Open the settings from Home
steps:
  - id: s1
    intent: Sign in
    runFlow:
      ref: auth.sign-in
";

fn id(raw: &str) -> FlowId {
    FlowId::new(raw)
}

/// A project's flows held in memory, read and checked as the Engine does.
#[derive(Debug)]
struct FakeCatalog {
    texts: Mutex<BTreeMap<FlowId, String>>,
    results: Mutex<HashMap<FlowId, RecordedResult>>,
    failure: Mutex<Option<CrampetError>>,
    results_fail: Mutex<bool>,
}

impl FakeCatalog {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            texts: Mutex::new(BTreeMap::from([
                (id("auth.sign-in"), SIGN_IN.to_owned()),
                (id("account.settings"), SETTINGS.to_owned()),
            ])),
            results: Mutex::default(),
            failure: Mutex::default(),
            results_fail: Mutex::new(false),
        })
    }

    fn replace(&self, text: String) {
        self.texts.lock().unwrap().insert(id("auth.sign-in"), text);
    }

    fn check(yaml: &str, replacing: Option<&FlowId>) -> Result<Flow, CrampetError> {
        let flow = Flow::parse(yaml, None)?;
        if replacing.is_some_and(|id| &flow.id != id) {
            return Err(CrampetError::new(Code::FlowInvalid, "The id can't change"));
        }
        Ok(flow)
    }
}

#[async_trait]
impl FlowCatalog for FakeCatalog {
    async fn all_flows(&self, _project: &Project) -> Result<Vec<Flow>, CrampetError> {
        if let Some(failure) = self.failure.lock().unwrap().clone() {
            return Err(failure);
        }
        // Sorted by id, as a `BTreeMap`'s values are.
        self.texts
            .lock()
            .unwrap()
            .values()
            .map(|text| Flow::parse(text, None))
            .collect()
    }

    fn flows_folder(&self, project: &Project) -> PathBuf {
        project.root.join(".crampet").join("flows")
    }

    async fn last_results(
        &self,
        _project: &Project,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError> {
        if *self.results_fail.lock().unwrap() {
            return Err(CrampetError::new(Code::StorageFailed, "No index"));
        }
        Ok(self.results.lock().unwrap().clone())
    }

    async fn check_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        _project: &Project,
    ) -> Result<Flow, CrampetError> {
        Self::check(yaml, id)
    }

    async fn save_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        _project: &Project,
    ) -> Result<Flow, CrampetError> {
        let flow = Self::check(yaml, id)?;
        self.texts
            .lock()
            .unwrap()
            .insert(flow.id.clone(), flow.yaml());
        Ok(flow)
    }
}

fn stub(flow: &str, status: RunResultStatus) -> RecordedResult {
    RecordedResult {
        run_id: RunId::new(),
        flow_id: id(flow),
        version: FlowSnapshotId(1),
        called_versions: HashMap::new(),
        status,
        duration: Duration::from_secs(2),
        finished_at: support::date(1_791_900_000.0),
        stopped_at: None,
        error: None,
        steps: Vec::new(),
    }
}

async fn loaded(catalog: Arc<FakeCatalog>) -> FlowsModel {
    let mut model = FlowsModel::new(support::fake(), catalog);
    model.load().await;
    model
}

fn visible(model: &FlowsModel) -> Vec<&str> {
    model
        .visible_rows()
        .iter()
        .map(|r| r.id().as_str())
        .collect()
}

#[tokio::test]
async fn rows_show_tags_steps_and_the_worst_grade() {
    // Given a project of two flows
    let model = loaded(FakeCatalog::new()).await;

    // When its table is read
    let ids: Vec<&str> = model.rows().iter().map(|r| r.id().as_str()).collect();

    // Then each row has its tags, steps and worst grade
    assert_eq!(ids, ["account.settings", "auth.sign-in"]);
    let sign_in = model.row(&id("auth.sign-in")).unwrap();
    assert_eq!(sign_in.step_count(), 3);
    assert_eq!(sign_in.flow.tags, ["auth", "smoke"]);
    // `{ id }` is A, a role and label B, and a label alone C.
    assert_eq!(sign_in.worst_grade(), Some(Grade::C));
    assert_eq!(
        model.row(&id("account.settings")).unwrap().worst_grade(),
        None
    );
    assert_eq!(model.flow_count(Grade::C), 1);
    assert_eq!(model.flow_count(Grade::A), 0);
    assert!(sign_in.last_result.is_none());
}

#[tokio::test]
async fn filters_by_tag_and_search() {
    // Given a loaded table
    let mut model = loaded(FakeCatalog::new()).await;
    assert_eq!(model.tags(), ["auth", "smoke"]);

    // When a tag is picked
    model.selected_tag = Some("smoke".to_owned());

    // Then only its flows show
    assert_eq!(visible(&model), ["auth.sign-in"]);

    // When words are searched
    model.selected_tag = None;
    model.search_text = "settings".to_owned();

    // Then the flows holding them all show
    assert_eq!(visible(&model), ["account.settings"]);
    model.search_text = "  sign   home ".to_owned();
    assert_eq!(visible(&model), ["auth.sign-in"]);
    model.search_text = "nothing like this".to_owned();
    assert_eq!(visible(&model), [] as [&str; 0]);
}

/// D79: as `localizedStandardContains`, either side may have the accent, precomposed or not.
#[tokio::test]
async fn search_ignores_accents() {
    // Given a flow with accents in its name
    let catalog = FakeCatalog::new();
    catalog.replace(SIGN_IN.replace("name: Sign in", "name: Café Ångström"));
    let mut model = loaded(catalog).await;

    // When / Then it's found with or without them
    for search in ["cafe", "CAFÉ", "cafe\u{301}", "angstrom", "ångström cafe"] {
        model.search_text = search.to_owned();
        assert_eq!(visible(&model), ["auth.sign-in"], "{search}");
    }

    // Given an accent only in the search
    // An accent in the search alone doesn't stop a match.
    model.search_text = "séttings".to_owned();

    // When / Then it still matches, but a wrong letter doesn't
    assert_eq!(visible(&model), ["account.settings"]);
    model.search_text = "cafes".to_owned();
    assert_eq!(visible(&model), [] as [&str; 0]);
}

/// D79: case folding in full, so one letter can match two, either way round.
#[tokio::test]
async fn search_folds_case_in_full() {
    // Given a name with letters that fold to two
    let catalog = FakeCatalog::new();
    catalog.replace(SIGN_IN.replace("name: Sign in", "name: Straße ﬁle"));
    let mut model = loaded(catalog).await;

    // When / Then either spelling finds it
    for search in ["strasse", "STRASSE", "straße", "STRAẞE", "file", "ﬁle"] {
        model.search_text = search.to_owned();
        assert_eq!(visible(&model), ["auth.sign-in"], "{search}");
    }

    // Given the name spelt out
    let catalog = FakeCatalog::new();
    catalog.replace(SIGN_IN.replace("name: Sign in", "name: Strasse file"));
    let mut model = loaded(catalog).await;

    // When / Then the single letters find it too
    for search in ["straße", "ﬁle"] {
        model.search_text = search.to_owned();
        assert_eq!(visible(&model), ["auth.sign-in"], "{search}");
    }
}

#[tokio::test]
async fn rows_carry_the_last_result() {
    // Given one flow has run
    let catalog = FakeCatalog::new();
    catalog.results.lock().unwrap().insert(
        id("auth.sign-in"),
        stub("auth.sign-in", RunResultStatus::Failed),
    );

    // When the table loads
    let model = loaded(catalog).await;

    // Then only its row has a result
    let result = model.row(&id("auth.sign-in")).unwrap().last_result.as_ref();
    assert_eq!(result.map(|r| r.status), Some(RunResultStatus::Failed));
    assert!(
        model
            .row(&id("account.settings"))
            .unwrap()
            .last_result
            .is_none()
    );
}

#[tokio::test]
async fn flows_that_dont_read_are_a_failure() {
    // Given a flow file that doesn't parse
    let catalog = FakeCatalog::new();
    *catalog.failure.lock().unwrap() = Some(CrampetError::new(
        Code::FlowInvalid,
        "a.flow.yaml: no steps",
    ));

    // When the table loads
    let model = loaded(catalog).await;

    // Then the phase is that failure
    let FlowsPhase::Failed(error) = model.phase() else {
        panic!("Expected a failure, got {:?}", model.phase());
    };
    assert_eq!(error.code, Code::FlowInvalid);
}

#[tokio::test]
async fn results_that_cant_be_read_dont_hide_the_flows() {
    // Given a results index that fails
    let catalog = FakeCatalog::new();
    *catalog.results_fail.lock().unwrap() = true;

    // When the table loads
    let model = loaded(catalog).await;

    // Then the flows still show
    assert_eq!(model.phase(), &FlowsPhase::Loaded);
    assert_eq!(model.rows().len(), 2);
}

#[tokio::test]
async fn saving_edits_the_flow_and_reloads_the_table() {
    // Given an edited, checked draft
    let mut model = loaded(FakeCatalog::new()).await;
    let sign_in = id("auth.sign-in");
    let editor = model.editor(&sign_in).unwrap();
    assert!(!editor.is_dirty());

    editor.text = editor.text.replace("tags: [auth, smoke]", "tags: [auth]");
    assert!(editor.is_dirty());
    editor.check().await;
    assert!(editor.problem().is_none());

    // When it's saved
    model.save(&sign_in).await;

    // Then the table and editor show the saved text
    assert!(!model.editor(&sign_in).unwrap().is_dirty());
    assert_eq!(model.row(&sign_in).unwrap().flow.tags, ["auth"]);
    // The same editor: its saved text is the one the table now shows.
    let yaml = model.row(&sign_in).unwrap().flow.yaml();
    assert_eq!(model.editor(&sign_in).unwrap().saved_text(), yaml);
}

#[tokio::test]
async fn text_that_doesnt_read_cant_be_saved() {
    // Given a draft with an unknown key
    let mut model = loaded(FakeCatalog::new()).await;
    let sign_in = id("auth.sign-in");
    let editor = model.editor(&sign_in).unwrap();

    editor.text = editor.text.replace("tapOn:", "tapOnn:");

    // When it's checked
    editor.check().await;

    // Then it can't be saved
    assert_eq!(editor.problem().map(|e| e.code), Some(Code::FlowInvalid));
    assert!(!editor.can_save());
    model.save(&sign_in).await;
    assert_eq!(model.row(&sign_in).unwrap().flow.steps.len(), 3);

    // When it's reverted
    let editor = model.editor(&sign_in).unwrap();
    editor.revert();

    // Then the draft is clean
    assert!(editor.problem().is_none());
    assert!(!editor.is_dirty());
}

#[tokio::test]
async fn the_flows_id_cant_be_edited() {
    // Given a draft with another id
    let mut model = loaded(FakeCatalog::new()).await;
    let editor = model.editor(&id("auth.sign-in")).unwrap();

    editor.text = editor.text.replace("id: auth.sign-in", "id: auth.other");

    // When it's checked
    editor.check().await;

    // Then the draft is invalid
    assert_eq!(editor.problem().map(|e| e.code), Some(Code::FlowInvalid));
}

#[tokio::test]
async fn a_draft_survives_a_reload_that_changes_the_file() {
    // Given an unsaved draft, and the file changed outside
    let catalog = FakeCatalog::new();
    let mut model = loaded(catalog.clone()).await;
    let sign_in = id("auth.sign-in");
    model.editor(&sign_in).unwrap().text += "# draft\n";
    catalog.replace(SIGN_IN.replace("[auth, smoke]", "[smoke]"));

    // When the table reloads
    model.load().await;

    // Then the draft stays, over the new saved text
    let editor = model.editor(&sign_in).unwrap();
    assert!(editor.text.ends_with("# draft\n"));
    assert!(editor.saved_text().contains("tags: [smoke]"));
    assert!(editor.is_dirty());
}

#[tokio::test]
async fn step_rows_show_action_selector_and_grade() {
    // Given a loaded table
    let model = loaded(FakeCatalog::new()).await;

    // When a flow's steps are read
    let steps = &model.row(&id("auth.sign-in")).unwrap().steps;

    // Then each shows its action, selector, grade and lock
    let actions: Vec<&str> = steps.iter().map(|s| s.action.as_str()).collect();
    assert_eq!(actions, ["tapOn", "inputText", "assertVisible"]);
    assert_eq!(
        steps[0].selector.as_deref(),
        Some(r#"{ id: "welcome.signIn" }"#)
    );
    assert_eq!(
        steps[0].fallbacks,
        [r#"{ role: button, label: "Sign in" }"#]
    );
    assert_eq!(steps[0].grade, Some(Grade::A));
    assert_eq!(steps[1].detail.as_deref(), Some(r#""${secrets.PASSWORD}""#));
    assert_eq!(steps[1].grade, Some(Grade::C));
    assert!(steps[2].is_locked);
}
