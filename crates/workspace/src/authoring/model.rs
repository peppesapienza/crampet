use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(debug_assertions)]
use async_trait::async_trait;
use crampet_device::DeviceId;
use crampet_engine::session_event::PlanRecord;
use crampet_engine::{AuthoringReply, AuthoringRequest};

use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;

use super::{AuthoringSessions, AuthoringViewState};
use crate::evidence::EvidenceReading;
use crate::sessions::{SessionEvents, following};
use crate::step::Step;

/// The Author screen's session (#41): the start form, then one authoring session followed from
/// its events and answered through `reply`, as `crampet author` answers it. The window keeps it,
/// so the session goes on while another place is on screen.
#[derive(Debug)]
pub struct AuthoringModel {
    /// The journey, in words, as the start form holds it.
    pub intent: String,
    /// `None` authors without one (D41).
    pub environment: Option<String>,
    /// The environments `crampet.yaml` declares, sorted.
    environments: Vec<String>,
    /// The session this model started, or replays.
    session: Option<SessionId>,
    state: AuthoringViewState,
    is_starting: bool,
    /// A reply is on its way: the controls that send one wait for it.
    is_replying: bool,
    /// Why the session didn't start, or a reply was refused; the view shows it and clears it.
    pub failure: Option<CrampetError>,
    /// Why following the session's events stopped before its end.
    stream_failure: Option<CrampetError>,
    /// Where each of the state's `screens` is, once its file is found.
    screens: HashMap<String, PathBuf>,
    control: Arc<dyn AuthoringSessions>,
    sessions: Arc<dyn SessionEvents>,
    /// Finds the screens' files; without it, they show as placeholders.
    evidence: Option<Arc<dyn EvidenceReading>>,
    project: Option<Project>,
    /// Bumped by each `begin_follow`, so only the latest one applies what it reads.
    following: u64,
}

impl AuthoringModel {
    pub fn new(
        control: Arc<dyn AuthoringSessions>,
        sessions: Arc<dyn SessionEvents>,
        evidence: Option<Arc<dyn EvidenceReading>>,
    ) -> Self {
        Self {
            intent: String::new(),
            environment: None,
            environments: Vec::new(),
            session: None,
            state: AuthoringViewState::default(),
            is_starting: false,
            is_replying: false,
            failure: None,
            stream_failure: None,
            screens: HashMap::new(),
            control,
            sessions,
            evidence,
            project: None,
            following: 0,
        }
    }

    pub fn environments(&self) -> &[String] {
        &self.environments
    }

    pub fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    pub fn state(&self) -> &AuthoringViewState {
        &self.state
    }

    pub fn is_starting(&self) -> bool {
        self.is_starting
    }

    pub fn is_replying(&self) -> bool {
        self.is_replying
    }

    pub fn stream_failure(&self) -> Option<&CrampetError> {
        self.stream_failure.as_ref()
    }

    pub fn screens(&self) -> &HashMap<String, PathBuf> {
        &self.screens
    }

    /// Reads the project's environments, keeping the picked one if it's still declared.
    pub fn open(&mut self, project: Project) {
        // A `BTreeMap`'s keys are sorted.
        self.environments = project.config.environments.keys().cloned().collect();
        if self
            .environment
            .as_ref()
            .is_some_and(|e| !self.environments.contains(e))
        {
            self.environment = None;
        }
        if self.environment.is_none() && self.environments.len() == 1 {
            self.environment = self.environments.first().cloned();
        }
        self.project = Some(project);
    }

    pub fn can_start(&self) -> bool {
        self.project.is_some()
            && self.session.is_none()
            && !self.is_starting
            && !self.intent.trim().is_empty()
    }

    /// Starts authoring the form's intent in the picked environment, on `device` (`None`: the
    /// model `crampet.yaml` pins).
    pub async fn start(&mut self, device: Option<DeviceId>) {
        self.begin_start(device).run(self).await;
    }

    pub fn begin_start(&mut self, device: Option<DeviceId>) -> Step<Self> {
        if !self.can_start() {
            return Step::Done;
        }
        let Some(project) = self.project.clone() else {
            return Step::Done;
        };
        self.is_starting = true;
        let request = AuthoringRequest {
            environment: self.environment.clone(),
            device,
            ..AuthoringRequest::new(self.intent.trim())
        };
        let control = Arc::clone(&self.control);
        Step::then(
            async move { control.start_authoring_session(&project, request).await },
            |model: &mut Self, started| {
                model.is_starting = false;
                match started {
                    Ok(id) => {
                        model.session = Some(id);
                        model.state = AuthoringViewState::default();
                        model.screens.clear();
                        model.stream_failure = None;
                    }
                    Err(error) => model.failure = Some(error),
                }
            },
        )
    }

    /// Applies the session's entries until it ends or the stream fails; following it again
    /// resumes after the last entry applied.
    pub async fn follow(&mut self) {
        self.begin_follow().run(self).await;
    }

    pub fn begin_follow(&mut self) -> Step<Self> {
        let Some(session) = self.session else {
            return Step::Done;
        };
        self.stream_failure = None;
        self.following += 1;
        let generation = self.following;
        following(
            Arc::clone(&self.sessions),
            session,
            self.state.last_seq + 1,
            move |model: &mut Self, entries| {
                if model.following == generation && model.session == Some(session) {
                    // Applied to a copy, so the view sees the batch at once or not at all.
                    let mut next = model.state.clone();
                    for entry in &entries {
                        next.apply(entry);
                    }
                    model.state = next;
                }
            },
            move |model: &mut Self, error| {
                if model.following == generation && model.session == Some(session) {
                    model.stream_failure = Some(error);
                }
            },
        )
    }

    /// Whether a screen the state has isn't found yet.
    pub fn is_missing_screens(&self) -> bool {
        self.state
            .screens
            .iter()
            .any(|s| !self.screens.contains_key(s))
    }

    /// Reads the session's files again when the state has a screen not found yet: a screen's
    /// file is written before it's logged.
    pub async fn find_screens(&mut self) {
        self.begin_find_screens().run(self).await;
    }

    pub fn begin_find_screens(&mut self) -> Step<Self> {
        let (Some(session), Some(evidence)) = (self.session, &self.evidence) else {
            return Step::Done;
        };
        if !self.is_missing_screens() {
            return Step::Done;
        }
        let evidence = Arc::clone(evidence);
        Step::then(
            async move { evidence.evidence(&session).await },
            move |model: &mut Self, found| {
                // A screen not found shows as a placeholder until a later read finds it.
                let Ok(found) = found else { return };
                if model.session != Some(session) {
                    return;
                }
                let wanted: HashSet<&String> = model.state.screens.iter().collect();
                let files: Vec<_> = found
                    .files
                    .into_iter()
                    .filter(|file| wanted.contains(&file.path))
                    .collect();
                for file in files {
                    model.screens.insert(file.path, file.file);
                }
            },
        )
    }

    /// Sends `reply`; a refusal leaves the session as it was and shows as `failure`.
    pub async fn reply(&mut self, reply: AuthoringReply) {
        self.begin_reply(reply).run(self).await;
    }

    pub fn begin_reply(&mut self, reply: AuthoringReply) -> Step<Self> {
        let Some(session) = self.session else {
            return Step::Done;
        };
        if self.is_replying {
            return Step::Done;
        }
        self.is_replying = true;
        let control = Arc::clone(&self.control);
        Step::then(
            async move { control.reply(&session, reply).await },
            Self::replied,
        )
    }

    /// Approves `plan`, sending it first as the human's edit when it isn't the session's (D52):
    /// its questions answered, its steps rewritten.
    pub async fn approve(&mut self, plan: PlanRecord) {
        self.begin_approve(plan).run(self).await;
    }

    pub fn begin_approve(&mut self, plan: PlanRecord) -> Step<Self> {
        let Some(session) = self.session else {
            return Step::Done;
        };
        if self.is_replying {
            return Step::Done;
        }
        self.is_replying = true;
        let edit = (Some(&plan) != self.state.plan.as_ref()).then_some(plan);
        let control = Arc::clone(&self.control);
        Step::then(
            async move {
                if let Some(plan) = edit {
                    control
                        .reply(&session, AuthoringReply::EditPlan(plan))
                        .await?;
                }
                control.reply(&session, AuthoringReply::ApprovePlan).await
            },
            Self::replied,
        )
    }

    fn replied(&mut self, replied: Result<(), CrampetError>) {
        self.is_replying = false;
        if let Err(error) = replied {
            self.failure = Some(error);
        }
    }

    /// Whether `cancel` can stop the session: one this model started that hasn't ended.
    pub fn can_cancel(&self) -> bool {
        self.session.is_some() && !self.state.is_over()
    }

    pub async fn cancel(&self) {
        if let Some(cancel) = self.cancelling() {
            cancel.await;
        }
    }

    /// `cancel`, to wait on away from the model; `None` without a live session.
    pub fn cancelling(&self) -> Option<impl Future<Output = ()> + Send + 'static> {
        let session = self.session?;
        if !self.can_cancel() {
            return None;
        }
        let control = Arc::clone(&self.control);
        Some(async move { control.cancel(&session).await })
    }

    /// Clears an ended session for the next one, keeping the environment.
    pub fn reset(&mut self) {
        if !self.state.is_over() && self.session.is_some() {
            return;
        }
        self.session = None;
        self.state = AuthoringViewState::default();
        self.screens.clear();
        self.stream_failure = None;
        self.failure = None;
        self.intent.clear();
    }
}

#[cfg(debug_assertions)]
impl AuthoringModel {
    /// The recorded session `fixture` (`fixtures/recordings/sessions/`), replayed to its end or
    /// through the entry that first reaches `phase`, for previews.
    pub fn preview(
        fixture: &str,
        phase: Option<crampet_engine::session_event::AuthoringState>,
    ) -> Self {
        use crampet_engine::Engine;
        use crampet_engine::session_event::SessionEvent;

        let folder = crate::sessions::SessionReplay::fixture_folder(fixture);
        // What follows the prefix stays unread: the preview stops where it's asked to.
        let mut model = Self::new(Arc::new(PreviewAuthoring), Arc::new(NoMoreEvents), None);
        let entries = Engine::recorded_events(&folder, 1).unwrap_or_default();
        let end = phase
            .and_then(|phase| {
                entries.iter().position(|entry| {
                    matches!(&entry.event, SessionEvent::AuthoringStateChanged { state, .. } if *state == phase)
                })
            })
            .unwrap_or(entries.len().saturating_sub(1));
        model.session = Some(SessionId::new());
        model.state = AuthoringViewState::of(entries.iter().take(end + 1));
        model.intent = model.state.intent.clone().unwrap_or_default();
        for path in &model.state.screens {
            let file = path
                .split('/')
                .fold(folder.join("artifacts"), |file, part| file.join(part));
            model.screens.insert(path.clone(), file);
        }
        model
    }
}

/// Takes every reply and starts nothing, for previews.
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviewAuthoring;

#[cfg(debug_assertions)]
#[async_trait]
impl AuthoringSessions for PreviewAuthoring {
    async fn start_authoring_session(
        &self,
        _project: &Project,
        _request: AuthoringRequest,
    ) -> Result<SessionId, CrampetError> {
        Ok(SessionId::new())
    }

    async fn reply(
        &self,
        _session: &SessionId,
        _reply: AuthoringReply,
    ) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn cancel(&self, _session: &SessionId) {}
}

#[cfg(debug_assertions)]
#[derive(Debug)]
struct NoMoreEvents;

#[cfg(debug_assertions)]
#[async_trait]
impl SessionEvents for NoMoreEvents {
    async fn events(&self, _session: &SessionId, _seq: u64) -> crate::sessions::SessionEntries {
        crate::sessions::SessionEntries::of([])
    }
}
