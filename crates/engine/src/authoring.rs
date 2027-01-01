//! Authoring sessions (docs/03-domain-model.md, Authoring session;
//! D50). `start_authoring` checks what it's asked for and starts the session, which plans,
//! explores and synthesizes on its own and waits for the human's `reply` at each review. It's
//! followed with `events` and stopped with `cancel`, as a run is. Only crampet-agents runs
//! `claude` (boundary 3): Engine hands it the tool session's URL and token.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::SystemTime;

use crampet_authoring::AuthoringSession;
use crampet_authoring::synthesizer::Header;
use crampet_execution::Variables;
use crampet_flows::{AppLaunch, Flow, FlowLibrary, FlowRepository, Template};
use crampet_persistence::{ProjectFolder, SessionStore};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SecretRedaction, SessionId};
use crampet_projects::{Project, SecretProvider};
use crampet_secrets::{ProjectSecrets, ProjectVariables};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::Engine;
use crate::authoring_control::{AuthoringControl, SaveFlow};
use crate::authoring_pipeline::AuthoringPipeline;
use crate::authoring_request::{AuthoringHandle, AuthoringReply, AuthoringRequest};
use crate::contexts::device_spec;
use crate::live_session::LiveSession;
use crate::request::SessionFiles;

impl Engine {
    /// Starts authoring a flow for `request.intent`, and returns once its start is logged. What it
    /// asks for is checked first, so a session that can't start fails here and leaves none:
    /// - `INVALID_ARGS` for an empty intent, an unknown environment, or a flow id that isn't one
    ///   or is taken;
    /// - `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid one, or the
    ///   environment's file isn't dotenv;
    /// - `FLOW_INVALID` when the project's flows don't read;
    /// - `UNSUPPORTED` for a platform Crampet can't run here;
    /// - `AGENT_BACKEND_UNAVAILABLE` when `claude` can't be found;
    /// - `STORAGE_FAILED` when the session's log can't be written.
    ///
    /// Needs a Tokio runtime: the session runs as a task of its own.
    #[expect(clippy::too_many_lines, reason = "one step after another, in order")]
    pub async fn start_authoring(
        &self,
        project: &Project,
        request: AuthoringRequest,
    ) -> Result<AuthoringHandle, CrampetError> {
        let project = &Self::reload(project)?;
        let Some(platform) = project.config.targets.platforms().first().copied() else {
            return Err(CrampetError::new(
                Code::ConfigInvalid,
                "crampet.yaml has no target to run",
            ));
        };
        let target = project.config.targets.target(platform)?;
        self.adapters().on(platform)?;
        let device = device_spec(
            request.device.as_ref(),
            request.locale.as_ref(),
            &project.config.device,
        )?;
        let library = self.library(project).await?;
        let flow_id = match &request.flow_id {
            Some(id) => check_new(&library, id)?,
            None => new_id(&library, &request.intent),
        };
        let declared = request
            .environment
            .as_deref()
            .map(|name| project.config.environment(name).cloned())
            .transpose()?;
        let file = request
            .environment
            .as_deref()
            .map(|name| Self::environment_file(name, project))
            .transpose()?;
        let values = match &file {
            Some(file) => ProjectVariables::new(file.clone(), self.environment()).values()?,
            None => BTreeMap::new(),
        };
        let provider = ProjectSecrets::reading(file, self.environment());
        // Read once: what the Operator types is what the log redacts (D43).
        let secrets: BTreeMap<String, String> = provider
            .values()?
            .into_iter()
            .map(|(name, value)| (name, value.into_exposed()))
            .collect();
        let backend = self.agent_backend().await?;

        let id = SessionId::new();
        let (authoring, started) = AuthoringSession::start(
            id,
            project.id().clone(),
            &request.intent,
            library
                .flows
                .iter()
                .map(|flow| flow.id.clone())
                .collect::<HashSet<_>>(),
            AuthoringSession::DEFAULT_SYNTHESIS_ATTEMPTS,
        )?;
        let redaction = SecretRedaction::new(&secrets);
        let folder = SessionStore::new(&self.configuration().store).folder(&id, project.id());
        let session = Arc::new(LiveSession::new(id, folder, redaction.clone())?);
        let saving_engine = self.clone();
        let saving_project = project.clone();
        let save: SaveFlow = Arc::new(move |flow| {
            let engine = saving_engine.clone();
            let project = saving_project.clone();
            Box::pin(async move { engine.save_authored(&flow, &project).await })
        });
        let control = Arc::new(AuthoringControl::new(
            Arc::clone(&session),
            authoring,
            flow_id.clone(),
            request.environment.clone(),
            save,
        ));
        control.started(&started)?;
        self.started().start(Arc::clone(&session));
        tracing::info!(
            session = %id,
            project = %project.id(),
            flow = %flow_id,
            "authoring started"
        );
        tracing::debug!(
            session = %id,
            folder = %session.folder.path().display(),
            environment = request.environment.as_deref(),
            "authoring session opened"
        );
        self.authoring().insert(id, Arc::clone(&control));

        let arguments = request
            .launch_arguments
            .iter()
            .map(|argument| Template::literal(argument))
            .collect();
        let header = Header {
            id: flow_id.clone(),
            name: flow_name(&request.intent),
            intent: request.intent.clone(),
            launch: Some(AppLaunch::new(true, arguments, BTreeMap::new())?),
        };
        let known = Arc::new(secrets);
        let secret_provider: Arc<dyn SecretProvider> = Arc::new(provider.clone());
        let variables = Variables::new(
            values.clone().into_iter().collect(),
            id.to_string(),
            crate::environments::run_timestamp(SystemTime::now()),
            platform,
            move |name: String| {
                let known = Arc::clone(&known);
                let provider = provider.clone();
                async move {
                    match known.get(&name) {
                        Some(value) => Ok(value.clone()),
                        None => provider.secret(&name).await,
                    }
                }
            },
        );
        let handle = AuthoringHandle {
            session: id,
            folder: SessionFiles::from(&session.folder),
            flow_id,
        };
        let pipeline = AuthoringPipeline {
            control,
            project: project.clone(),
            request,
            library,
            header,
            device,
            app_id: target.app_id().to_owned(),
            platform,
            engine: self.clone(),
            backend,
            scratch: self.agent_scratch(&id),
            values,
            names: declared.map_or_else(Default::default, |declared| {
                (declared.vars, declared.secrets)
            }),
            secrets: secret_provider,
            variables,
            redaction,
        };
        // The session outlives `start_authoring`: the caller follows it with `events`, answers it
        // with `reply` and stops it with `cancel`.
        tokio::spawn(pipeline.execute());
        Ok(handle)
    }

    /// Gives a running authoring session the human's reply to what it waits for, and returns once
    /// the reply is logged; `Save` returns once the flow is written. `INVALID_ARGS` for a session
    /// this engine isn't authoring, and for a reply its state doesn't take (an approval with a
    /// question unanswered, a save before verification), which changes nothing; `FLOW_INVALID`
    /// when the draft can't be saved; `STORAGE_FAILED`.
    pub async fn reply(
        &self,
        session: &SessionId,
        reply: AuthoringReply,
    ) -> Result<(), CrampetError> {
        let control = self.authoring().get(session).cloned().ok_or_else(|| {
            CrampetError::new(
                Code::InvalidArguments,
                format!("There's no authoring session {session} running"),
            )
            .with_hint("Start one with `start_authoring`; one that ended takes no replies")
        })?;
        control.reply(reply).await
    }

    /// Writes an authored flow as a new one, and returns its path under `.crampet/flows`.
    async fn save_authored(&self, flow: &Flow, project: &Project) -> Result<String, CrampetError> {
        // Another session, or the human, may have saved one with this id since the session
        // started.
        let library = self.library(project).await?;
        check_new(&library, &flow.id)?;
        let (_, path) = library.saving(flow.clone())?;
        let folder = ProjectFolder::new(&project.root);
        folder.check_exists()?;
        folder.flows().save(flow).await?;
        Ok(path)
    }
}

/// `id`, when no flow has it. `INVALID_ARGS` for an id that isn't one or is taken: saving would
/// replace that flow.
fn check_new(library: &FlowLibrary, id: &FlowId) -> Result<FlowId, CrampetError> {
    if !id.is_well_formed() {
        return Err(
            CrampetError::new(Code::InvalidArguments, format!("`{id}` isn't a flow id")).with_hint(
                "Use dot-separated names of letters, digits, `-` and `_`, such as auth.login",
            ),
        );
    }
    if library.flows.iter().any(|flow| flow.id == *id) {
        return Err(CrampetError::new(
            Code::InvalidArguments,
            format!("The project already has a flow `{id}`"),
        )
        .with_hint("Choose another id; editing a flow is the Flows screen's"));
    }
    Ok(id.clone())
}

/// `authored.<the intent's first words>`, numbered when a flow has it already.
fn new_id(library: &FlowLibrary, intent: &str) -> FlowId {
    // Foundation's `.diacriticInsensitive` folding: decomposed, its marks dropped.
    let folded: String = intent
        .to_lowercase()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .collect();
    let words: Vec<&str> = folded
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(6)
        .collect();
    let base = format!(
        "authored.{}",
        if words.is_empty() {
            "flow".to_owned()
        } else {
            words.join("-")
        }
    );
    let taken: HashSet<&str> = library
        .flows
        .iter()
        .map(|flow| flow.id.0.as_str())
        .collect();
    let mut candidate = base.clone();
    let mut number = 1;
    while taken.contains(candidate.as_str()) {
        number += 1;
        candidate = format!("{base}-{number}");
    }
    FlowId::new(candidate)
}

/// A flow's `name` from its intent: its first line, at most 80 characters.
fn flow_name(intent: &str) -> String {
    let line = intent
        .split(['\n', '\r'])
        .find(|line| !line.is_empty())
        .unwrap_or(intent);
    let trimmed = line.trim_matches(|character: char| character == ' ' || character == '\t');
    if trimmed.chars().count() > 80 {
        format!("{}…", trimmed.chars().take(79).collect::<String>())
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flow_id_is_made_from_the_intents_first_words() {
        let library = FlowLibrary::from_files(&BTreeMap::new()).unwrap();
        // Given plain, accented and wordless intents
        for (intent, id) in [
            (
                "Continue past the welcome",
                "authored.continue-past-the-welcome",
            ),
            (
                "Öffne die Kontodetails, schließe sie und gehe zurück",
                "authored.offne-die-kontodetails-schlie-e-sie",
            ),
            ("  !! ", "authored.flow"),
        ] {
            // When / then the id is made from its words
            assert_eq!(new_id(&library, intent).0, id, "{intent:?}");
        }
    }

    #[test]
    fn a_flow_name_is_the_intents_first_line_cut_to_80_characters() {
        let long = "x".repeat(81);
        let cut = format!("{}…", "x".repeat(79));
        // A short first line and one too long
        for (intent, name) in [("\nOpen it\nthen close", "Open it"), (&long, &cut)] {
            // When / then the name is that line
            assert_eq!(flow_name(intent), name, "{intent:?}");
        }
    }
}
