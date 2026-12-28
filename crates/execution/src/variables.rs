//! The values of a flow's `${…}` (docs/04-flow-format.md, Variables).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crampet_flows::{AppLaunch, Flow, FlowLibrary, Part, Template, Variable};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword, Platform};

/// Fetches the value of `${secrets.NAME}` by name; `SECRET_NOT_FOUND` when there's none.
pub type SecretSource = dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<String, CrampetError>> + Send>>
    + Send
    + Sync;

/// The values of a flow's `${…}`: `vars` from the environment file and `--var`, the run's
/// built-ins, and secrets, fetched only when a step types one.
#[derive(Clone)]
pub struct Variables {
    pub values: HashMap<String, String>,
    pub run_id: String,
    pub timestamp: String,
    pub platform: Platform,
    secret: Arc<SecretSource>,
}

/// Without the secret source, which may hold credentials.
impl fmt::Debug for Variables {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Variables")
            .field("values", &self.values)
            .field("run_id", &self.run_id)
            .field("timestamp", &self.timestamp)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

impl Variables {
    /// `secret` gives the value of `${secrets.NAME}`: `SECRET_NOT_FOUND` when there's none.
    pub fn new<F, Fut>(
        values: HashMap<String, String>,
        run_id: impl Into<String>,
        timestamp: impl Into<String>,
        platform: Platform,
        secret: F,
    ) -> Self
    where
        F: Fn(String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, CrampetError>> + Send + 'static,
    {
        Self {
            values,
            run_id: run_id.into(),
            timestamp: timestamp.into(),
            platform,
            secret: Arc::new(move |name| Box::pin(secret(name))),
        }
    }

    /// The value of a variable that isn't a secret: selectors, assertions and `runFlow` vars
    /// can't hold secrets (the flow reader refuses them).
    pub(crate) fn value(&self, variable: &Variable) -> Result<String, CrampetError> {
        match variable {
            Variable::Value(name) => self.values.get(name).cloned().ok_or_else(|| {
                CrampetError::new(
                    Code::InvalidArguments,
                    format!("${{vars.{name}}} has no value"),
                )
                .with_hint(format!(
                    "Set it in the environment file or pass --var {name}=…"
                ))
            }),
            Variable::Secret(name) => Err(CrampetError::new(
                Code::Internal,
                format!("${{secrets.{name}}} reached a place secrets can't go"),
            )),
            Variable::RunId => Ok(self.run_id.clone()),
            Variable::RunTimestamp => Ok(self.timestamp.clone()),
            Variable::Platform => Ok(self.platform.as_str().to_owned()),
        }
    }

    /// The values of the secrets `template` uses, by name.
    pub(crate) async fn secrets(
        &self,
        template: &Template,
    ) -> Result<HashMap<String, String>, CrampetError> {
        let mut secrets = HashMap::new();
        for part in &template.parts {
            if let Part::Variable(Variable::Secret(name)) = part
                && !secrets.contains_key(name)
            {
                let value = (self.secret)(name.clone()).await?;
                secrets.insert(name.clone(), value);
            }
        }
        Ok(secrets)
    }

    /// `template` with every variable replaced, secrets from `secrets` (see `secrets`). The
    /// result may hold a secret, so it's only typed or passed to the app, never logged.
    pub(crate) fn resolve(
        &self,
        template: &Template,
        secrets: &HashMap<String, String>,
    ) -> Result<String, CrampetError> {
        template.resolved(|variable| match variable {
            Variable::Secret(name) if secrets.contains_key(name) => Ok(secrets[name].clone()),
            _ => self.value(variable),
        })
    }

    /// `launch`'s arguments and environment with every variable replaced, for whoever starts the
    /// app as the flow does. They may hold a secret, as `resolve`'s result may.
    pub async fn launch_values(
        &self,
        launch: &AppLaunch,
    ) -> Result<(Vec<String>, HashMap<String, String>), CrampetError> {
        let mut arguments = Vec::new();
        for argument in &launch.arguments {
            arguments.push(self.resolve(argument, &self.secrets(argument).await?)?);
        }
        let mut environment = HashMap::new();
        for (name, value) in &launch.environment {
            let value = self.resolve(value, &self.secrets(value).await?)?;
            environment.insert(name.clone(), value);
        }
        Ok((arguments, environment))
    }

    /// For a called flow: these, with `overrides` replacing `vars` of the same name.
    #[must_use]
    pub(crate) fn overriding(&self, overrides: HashMap<String, String>) -> Variables {
        let mut variables = self.clone();
        variables.values.extend(overrides);
        variables
    }

    /// Checks, before a run starts, that every `${vars.NAME}` the flows use (and the flows they
    /// call) has a value: one of `values`, or in a called flow one its `runFlow` step passes. A
    /// run then never stops halfway for a variable nobody set. Secrets aren't checked: they're
    /// fetched only when a step types one (boundary 7). Fails with `INVALID_ARGS` naming every
    /// variable without a value, and the flows and steps that use it.
    pub fn check(&self, flows: &[Flow], library: &FlowLibrary) -> Result<(), CrampetError> {
        let mut checking = Checking {
            library,
            missing: BTreeMap::new(),
            visited: HashSet::new(),
        };
        let names: Vec<String> = self.values.keys().cloned().collect();
        for flow in flows {
            checking.visit(flow, &names.iter().cloned().collect());
        }
        if checking.missing.is_empty() {
            return Ok(());
        }
        let unset: Vec<String> = checking
            .missing
            .iter()
            .map(|(name, uses)| format!("${{vars.{name}}} ({})", uses.join(", ")))
            .collect();
        let (noun, pronoun) = if unset.len() == 1 {
            ("value", "it")
        } else {
            ("values", "them")
        };
        Err(CrampetError::new(
            Code::InvalidArguments,
            format!("No {noun} for {}", unset.join(", ")),
        )
        .with_hint(format!(
            "Declare {pronoun} under the environment's `vars:` in crampet.yaml and set \
             {pronoun} in .crampet/env/<name>.env or the env var NAME, or pass --var NAME=…"
        )))
    }
}

struct Checking<'a> {
    library: &'a FlowLibrary,
    /// Each variable's uses, by name: sorted, as Swift sorts them for the message.
    missing: BTreeMap<String, Vec<String>>,
    /// A flow checked with these names set; again with other names, a called flow may differ.
    visited: HashSet<(FlowId, Vec<String>)>,
}

impl Checking<'_> {
    fn visit(&mut self, flow: &Flow, names: &HashSet<String>) {
        let mut key: Vec<String> = names.iter().cloned().collect();
        key.sort();
        if !self.visited.insert((flow.id.clone(), key)) {
            return;
        }
        let uses = std::iter::once(("preconditions".to_owned(), flow.preconditions.templates()))
            .chain(
                flow.steps
                    .iter()
                    .map(|step| (format!("step {}", step.id), step.action.templates())),
            );
        for (place, templates) in uses {
            for template in templates {
                for part in &template.parts {
                    if let Part::Variable(Variable::Value(name)) = part
                        && !names.contains(name)
                    {
                        let usage = format!("`{}` {place}", flow.id);
                        let entry = self.missing.entry(name.clone()).or_default();
                        if !entry.contains(&usage) {
                            entry.push(usage);
                        }
                    }
                }
            }
        }
        for call in flow.calls() {
            let Ok(called) = self.library.flow(&call.reference) else {
                continue;
            };
            let mut names = names.clone();
            names.extend(call.vars.keys().cloned());
            self.visit(called, &names);
        }
    }
}
