//! How `crampet.yaml` spells a project's config, read strictly (D17). Everything but `crampet`,
//! `project` and `targets` has defaults. The key lists are also the keys the writer writes.

use std::collections::BTreeMap;
use std::time::Duration;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, ProjectId, SystemService};
use crampet_yaml::{Cursor, Format, FromYaml, KeywordReading, LaterKeys, ReadError};

use super::{
    Agent, AgentProgram, AgentRole, Agents, AutoApply, Budget, Change, Container, Defaults, Device,
    Environment, Evidence, Healing, Interruption, IosDevice, IosTarget, ProjectConfig, Services,
    Targets, is_environment_name,
};

pub(super) const FILE: Format = Format::new("crampet.yaml", Code::ConfigInvalid, None);

/// Platforms the format will have, which v1 doesn't run yet (ADR-0008).
const LATER_PLATFORMS: LaterKeys = LaterKeys::new(
    &["android", "web"],
    "This Crampet runs iOS apps only (ADR-0008)",
);

pub(super) const KEYS: [&str; 11] = [
    "crampet",
    "project",
    "targets",
    "device",
    "environments",
    "defaults",
    "interruptions",
    "evidence",
    "healing",
    "agents",
    "dangerousLabels",
];

/// `agents.default`, beside the roles.
pub(super) const DEFAULT_KEY: &str = "default";

const NONE: LaterKeys = LaterKeys::NONE;

impl ProjectConfig {
    /// Reads `crampet.yaml` strictly (D17): unknown keys, values of the wrong kind and broken
    /// invariants fail with `CONFIG_INVALID`, located by file, line and column. `source` is the
    /// file's path, for messages.
    pub fn from_yaml_text(yaml: &str, source: Option<&str>) -> Result<Self, CrampetError> {
        FILE.decode(yaml, source)
    }
}

/// A duration of whole milliseconds; a negative one is zero, which the checks refuse as Swift's
/// negative `Duration` is refused.
fn milliseconds(ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(ms).unwrap_or(0))
}

impl FromYaml for ProjectConfig {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&KEYS, "the config", &NONE)?;
        let version: i64 = fields.decode("crampet")?;
        if version != Self::FORMAT_VERSION {
            return Err(ReadError::new(
                &fields.path_to("crampet"),
                format!(
                    "This Crampet reads config format {}, not {version}",
                    Self::FORMAT_VERSION
                ),
            )
            .with_hint("Format 0 is unstable; edit the file to match docs/03-domain-model.md"));
        }
        let id = project_id(cursor)?;
        let targets: Targets = fields.decode("targets")?;
        let device = fields.decode_optional("device")?.unwrap_or_default();
        let environments = match fields.get("environments") {
            Some(value) if !value.is_null() => environments(&value)?,
            _ => BTreeMap::new(),
        };
        let defaults = fields.decode_optional("defaults")?.unwrap_or_default();
        let interruptions = fields.decode_optional("interruptions")?.unwrap_or_default();
        let evidence = fields.decode_optional("evidence")?.unwrap_or_default();
        let healing = fields.decode_optional("healing")?.unwrap_or_default();
        let agents = fields.decode_optional("agents")?.unwrap_or_default();
        let dangerous_labels = fields
            .decode_optional("dangerousLabels")?
            .unwrap_or_default();
        let config = fields.checking("targets", || ProjectConfig::new(id, targets))?;
        Ok(ProjectConfig {
            device,
            environments,
            defaults,
            interruptions,
            evidence,
            healing,
            agents,
            dangerous_labels,
            ..config
        })
    }
}

/// `project.id`, a UUID (D36).
fn project_id(cursor: &Cursor<'_>) -> Result<ProjectId, ReadError> {
    let fields = cursor.mapping()?;
    let Some(project) = fields.get("project") else {
        return Err(ReadError::new(fields.path(), "`project` is missing").with_hint(
            "`crampet init` writes it: `project: { id: <a new UUID, e.g. from uuidgen> }` (D36)",
        ));
    };
    let project = project.strict_mapping(&["id"], "project", &NONE)?;
    let id: String = project.decode("id")?;
    // Foundation's `UUID(uuidString:)`: hyphenated, either case.
    if id.len() != 36 || uuid::Uuid::try_parse(&id).is_err() {
        return Err(
            ReadError::new(&project.path_to("id"), format!("`{id}` isn't a UUID")).with_hint(
                "A project's id is the UUID `crampet init` wrote; keep it as it is (D36)",
            ),
        );
    }
    Ok(ProjectId(id))
}

impl FromYaml for Targets {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["ios"], "targets", &LATER_PLATFORMS)?;
        Ok(Targets {
            ios: fields.decode_optional("ios")?,
        })
    }
}

impl FromYaml for IosTarget {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let keys = [
            "project",
            "workspace",
            "scheme",
            "configuration",
            "bundleId",
        ];
        let fields = cursor.strict_mapping(&keys, "an iOS target", &NONE)?;
        let project: Option<String> = fields.decode_optional("project")?;
        let workspace: Option<String> = fields.decode_optional("workspace")?;
        let container = match (project, workspace) {
            (Some(project), None) => Container::Project(project),
            (None, Some(workspace)) => Container::Workspace(workspace),
            _ => {
                return Err(cursor
                    .error("An iOS target needs exactly one of `project`, `workspace`")
                    .with_hint(
                        "The .xcodeproj or .xcworkspace that holds the scheme, from the repository \
                         root",
                    ));
            }
        };
        let scheme: String = fields.decode("scheme")?;
        let configuration = fields
            .decode_optional("configuration")?
            .unwrap_or_else(|| Self::DEFAULT_CONFIGURATION.to_owned());
        let bundle_id: String = fields.decode("bundleId")?;
        Ok(IosTarget::new(container, scheme, bundle_id).with_configuration(configuration))
    }
}

impl FromYaml for Device {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["locale", "ios"], "device", &LATER_PLATFORMS)?;
        Ok(Device {
            locale: fields
                .decode_optional("locale")?
                .unwrap_or_else(|| Self::DEFAULT_LOCALE.to_owned()),
            ios: fields.decode_optional("ios")?,
        })
    }
}

impl FromYaml for IosDevice {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["model", "os", "services"], "an iOS device", &NONE)?;
        Ok(IosDevice {
            model: fields.decode("model")?,
            os: fields.decode_optional("os")?,
            services: fields.decode_optional("services")?.unwrap_or_default(),
        })
    }
}

impl FromYaml for Services {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["fast", "keep", "off"], "services", &NONE)?;
        let fast: Option<bool> = fields.decode_optional("fast")?;
        let keep: Option<Vec<Service>> = fields.decode_optional("keep")?;
        let off: Option<Vec<Service>> = fields.decode_optional("off")?;
        let set = |listed: Option<Vec<Service>>| {
            let listed = listed.unwrap_or_default().into_iter();
            listed.map(|Service(service)| service).collect()
        };
        match (fast.unwrap_or_default(), keep, off) {
            (true, keep, None) => Ok(Services::Fast { keep: set(keep) }),
            (false, None, off) => Ok(Services::Without(set(off))),
            (true, _, Some(_)) => Err(ReadError::new(
                &fields.path_to("off"),
                "`fast: true` turns every service off already",
            )
            .with_hint("List the ones the app needs in `keep`, or leave `fast` out")),
            (false, Some(_), _) => Err(ReadError::new(
                &fields.path_to("keep"),
                "`keep` is for `fast: true`: every service is on without it",
            )
            .with_hint("Add `fast: true`, or list what to turn off in `off`")),
        }
    }
}

/// `SystemService` is Primitives', and so is none of this crate's traits to implement on it.
struct Service(SystemService);

impl FromYaml for Service {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.keyword("a system service").map(Self)
    }
}

/// `environments:`, whose keys are environment names.
fn environments(cursor: &Cursor<'_>) -> Result<BTreeMap<String, Environment>, ReadError> {
    let mapping = cursor.mapping()?;
    let mut environments = BTreeMap::new();
    for name in mapping.keys() {
        if !is_environment_name(name) {
            return Err(ReadError::new(
                &mapping.path_to(name),
                format!("`{name}` isn't an environment name"),
            )
            .with_hint("Use letters, digits, - and _: it names the file env/<name>.env")
            .about_key());
        }
        environments.insert(name.to_owned(), mapping.decode(name)?);
    }
    Ok(environments)
}

impl FromYaml for Environment {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["vars", "secrets"], "an environment", &NONE)?;
        let vars = fields.decode_optional("vars")?.unwrap_or_default();
        let secrets = fields.decode_optional("secrets")?.unwrap_or_default();
        cursor.checking(|| Environment::new(vars, secrets))
    }
}

impl FromYaml for Defaults {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &["timeoutMs", "verificationRuns", "retries"],
            "defaults",
            &NONE,
        )?;
        let timeout: Option<i64> = fields.decode_optional("timeoutMs")?;
        let runs: Option<i64> = fields.decode_optional("verificationRuns")?;
        let retries: Option<i64> = fields.decode_optional("retries")?;
        let defaults = Defaults::default();
        cursor.checking(|| {
            Defaults::new(
                timeout.map_or(defaults.timeout, milliseconds),
                runs.unwrap_or(defaults.verification_runs),
                retries.unwrap_or(defaults.retries.into()),
            )
        })
    }
}

impl FromYaml for Interruption {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields =
            cursor.strict_mapping(&["title", "buttons", "press"], "an interruption", &NONE)?;
        let title: String = fields.decode("title")?;
        let buttons: Option<Vec<String>> = fields.decode_optional("buttons")?;
        let press: String = fields.decode("press")?;
        fields.checking("press", || Interruption::new(title, buttons, press))
    }
}

impl FromYaml for Evidence {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["screenshots"], "evidence", &NONE)?;
        Ok(Evidence {
            screenshots: fields
                .keyword_optional("screenshots", "a screenshots setting")?
                .unwrap_or_default(),
        })
    }
}

impl FromYaml for Healing {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["mode", "autoApply"], "healing", &NONE)?;
        Ok(Healing {
            mode: fields
                .keyword_optional("mode", "a heal mode")?
                .unwrap_or_default(),
            auto_apply: fields.decode_optional("autoApply")?.unwrap_or_default(),
        })
    }
}

impl FromYaml for AutoApply {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let keys = ["maxOps", "allowedOps", "minConfidence"];
        let fields = cursor.strict_mapping(&keys, "autoApply", &NONE)?;
        let max_ops: Option<i64> = fields.decode_optional("maxOps")?;
        let allowed_ops: Option<Vec<Change>> = fields.decode_optional("allowedOps")?;
        let min_confidence: Option<f64> = fields.decode_optional("minConfidence")?;
        let defaults = AutoApply::default();
        cursor.checking(|| {
            AutoApply::new(
                max_ops.unwrap_or(defaults.max_ops),
                allowed_ops.unwrap_or(defaults.allowed_ops),
                min_confidence.unwrap_or(defaults.min_confidence),
            )
        })
    }
}

impl FromYaml for Change {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.keyword("a heal change")
    }
}

impl FromYaml for Agents {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.mapping()?;
        let mut overrides = BTreeMap::new();
        let mut default_program = AgentProgram::Claude;
        for key in fields.keys() {
            if key == DEFAULT_KEY {
                let defaults =
                    fields
                        .field(key)?
                        .strict_mapping(&["agent"], "the agents' default", &NONE)?;
                default_program = match defaults.decode_optional::<String>("agent")? {
                    Some(word) => AgentProgram::read_keyword(
                        &word,
                        "an agent",
                        &defaults.path_to("agent"),
                        false,
                    )?,
                    None => AgentProgram::Claude,
                };
                continue;
            }
            let role = AgentRole::read_keyword(key, "an agent role", &fields.path_to(key), true)?;
            overrides.insert(role, agent(&fields.field(key)?, role)?);
        }
        Ok(Agents::new(overrides, default_program))
    }
}

fn agent(cursor: &Cursor<'_>, role: AgentRole) -> Result<Agent, ReadError> {
    let fields = cursor.strict_mapping(&["agent", "model", "budget"], "an agent", &NONE)?;
    let program = match fields.decode_optional::<String>("agent")? {
        Some(word) => Some(AgentProgram::read_keyword(
            &word,
            "an agent",
            &fields.path_to("agent"),
            false,
        )?),
        None => None,
    };
    let model: Option<String> = fields.decode_optional("model")?;
    let budget = match fields.get("budget") {
        Some(budget_field) => {
            let defaults = fields.checking("budget", || role.session_budget())?;
            Some(budget(&budget_field, defaults)?)
        }
        None => None,
    };
    cursor.checking(|| Agent::new(role, program, model, budget))
}

/// The limits the mapping sets, the rest from `defaults`.
fn budget(cursor: &Cursor<'_>, defaults: Budget) -> Result<Budget, ReadError> {
    let fields = cursor.strict_mapping(&["maxTurns", "maxUsd", "maxMinutes"], "a budget", &NONE)?;
    let turns: Option<i64> = fields.decode_optional("maxTurns")?;
    let usd: Option<f64> = fields.decode_optional("maxUsd")?;
    let minutes: Option<i64> = fields.decode_optional("maxMinutes")?;
    cursor.checking(|| {
        Budget::new(
            turns.unwrap_or(defaults.max_turns),
            usd.unwrap_or(defaults.max_usd),
            minutes.map_or(defaults.max_time, |minutes| {
                Duration::from_secs(u64::try_from(minutes).unwrap_or(0).saturating_mul(60))
            }),
        )
    })
}
