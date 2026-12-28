//! `crampet.yaml` in canonical form, as flow files are written (D22): fixed key order and layout,
//! defaults left out. Text from the app (prompt titles, buttons, labels) is always double-quoted;
//! names only when plain YAML would misread them. Comments aren't kept (O4).

use std::collections::BTreeSet;

use crampet_primitives::{Keyword, SystemService};
use crampet_yaml::Writer;

use super::reading::DEFAULT_KEY;
use super::{
    AgentProgram, AgentRole, Agents, AutoApply, Container, Defaults, Device, Evidence, Healing,
    Interruption, IosTarget, ProjectConfig, Services, Targets,
};

/// A key and its value as written.
type Pair = (&'static str, String);

impl ProjectConfig {
    /// The config in canonical form; `ProjectConfig::from_yaml_text(&config.yaml())` is `config`.
    pub fn yaml(&self) -> String {
        let mut writer = ConfigWriter::default();
        writer.write(self);
        writer.0.text()
    }
}

impl Agents {
    /// The `agents:` section as `ProjectConfig::yaml` writes it, for showing what a change saves;
    /// empty when every role is the default.
    pub fn yaml(&self) -> String {
        let mut writer = ConfigWriter::default();
        writer.write_agents(self);
        if writer.0.lines.is_empty() {
            String::new()
        } else {
            writer.0.text()
        }
    }
}

/// `value` under `key`, as `spell` writes it, unless it's the default.
fn changed<T: PartialEq>(
    key: &'static str,
    value: &T,
    standard: &T,
    spell: impl FnOnce(&T) -> String,
) -> Option<Pair> {
    (value != standard).then(|| (key, spell(value)))
}

/// A double as Swift's `description` spells the values a config holds (`0.9`, `5.0`).
fn number(value: f64) -> String {
    format!("{value:?}")
}

#[derive(Default)]
struct ConfigWriter(Writer);

impl ConfigWriter {
    fn line(&mut self, level: usize, key: &str, value: Option<&str>) {
        self.0.line(level, key, value);
    }

    fn write(&mut self, config: &ProjectConfig) {
        self.line(
            0,
            "crampet",
            Some(&ProjectConfig::FORMAT_VERSION.to_string()),
        );
        self.line(0, "project", None);
        self.line(1, "id", Some(&config.id.0));
        self.write_targets(&config.targets);
        self.section("device", &device_pairs(&config.device));
        // A `BTreeMap` iterates sorted by name, as Swift sorts `environments` before writing.
        let environments: Vec<(String, String)> = config
            .environments
            .iter()
            .map(|(name, environment)| {
                let lists: Vec<(&str, String)> = [
                    ("vars", &environment.vars),
                    ("secrets", &environment.secrets),
                ]
                .into_iter()
                .filter(|(_, names)| !names.is_empty())
                .map(|(key, names)| {
                    let names: Vec<String> =
                        names.iter().map(|name| Writer::flow_plain(name)).collect();
                    (key, Writer::list(&names))
                })
                .collect();
                let value = if lists.is_empty() {
                    "{}".to_owned()
                } else {
                    Writer::map(&lists)
                };
                (Writer::plain(name), value)
            })
            .collect();
        self.section("environments", &environments);
        self.section("defaults", &defaults_pairs(&config.defaults));
        if !config.interruptions.is_empty() {
            self.line(0, "interruptions", None);
            for interruption in &config.interruptions {
                self.write_interruption(interruption);
            }
        }
        self.section("evidence", &evidence_pairs(config.evidence));
        self.section("healing", &healing_pairs(&config.healing));
        self.write_agents(config.agents());
        if !config.dangerous_labels.is_empty() {
            let labels: Vec<String> = config
                .dangerous_labels
                .iter()
                .map(|label| Writer::quoted(label))
                .collect();
            self.line(0, "dangerousLabels", Some(&Writer::list(&labels)));
        }
    }

    /// `key:` and `pairs` one level under it; nothing when there are no pairs.
    fn section<K: AsRef<str>>(&mut self, key: &str, pairs: &[(K, String)]) {
        if pairs.is_empty() {
            return;
        }
        self.line(0, key, None);
        for (key, value) in pairs {
            self.line(1, key.as_ref(), Some(value));
        }
    }

    fn write_targets(&mut self, targets: &Targets) {
        self.line(0, "targets", None);
        let Some(ios) = &targets.ios else { return };
        self.write_ios(ios);
    }

    fn write_ios(&mut self, ios: &IosTarget) {
        self.line(1, "ios", None);
        match &ios.container {
            Container::Project(path) => self.line(2, "project", Some(&Writer::plain(path))),
            Container::Workspace(path) => self.line(2, "workspace", Some(&Writer::plain(path))),
        }
        self.line(2, "scheme", Some(&Writer::plain(&ios.scheme)));
        if ios.configuration != IosTarget::DEFAULT_CONFIGURATION {
            self.line(2, "configuration", Some(&Writer::plain(&ios.configuration)));
        }
        self.line(2, "bundleId", Some(&Writer::plain(&ios.bundle_id)));
    }

    fn write_interruption(&mut self, interruption: &Interruption) {
        self.0
            .item(1, "title", &Writer::quoted(&interruption.title));
        if let Some(buttons) = &interruption.buttons {
            let buttons: Vec<String> = buttons
                .iter()
                .map(|button| Writer::quoted(button))
                .collect();
            self.line(2, "buttons", Some(&Writer::list(&buttons)));
        }
        self.line(2, "press", Some(&Writer::quoted(&interruption.press)));
    }

    fn write_agents(&mut self, agents: &Agents) {
        let changed_roles: Vec<AgentRole> = AgentRole::ALL
            .iter()
            .copied()
            .filter(|role| agents.get(*role) != role.default_agent())
            .collect();
        let default_changed = agents.default_program != AgentProgram::Claude;
        if changed_roles.is_empty() && !default_changed {
            return;
        }
        self.line(0, "agents", None);
        if default_changed {
            self.line(1, DEFAULT_KEY, None);
            self.line(2, "agent", Some(agents.default_program.as_str()));
        }
        for role in changed_roles {
            let agent = agents.get(role);
            self.line(1, role.as_str(), None);
            if let Some(program) = agent.program {
                self.line(2, "agent", Some(program.as_str()));
            }
            if let Some(model) = &agent.model {
                self.line(2, "model", Some(&Writer::plain(model)));
            }
            if let (Some(budget), Some(standard)) = (agent.budget, role.default_budget()) {
                let limits: Vec<Pair> = [
                    changed(
                        "maxTurns",
                        &budget.max_turns,
                        &standard.max_turns,
                        i64::to_string,
                    ),
                    changed("maxUsd", &budget.max_usd, &standard.max_usd, |usd| {
                        number(*usd)
                    }),
                    changed("maxMinutes", &budget.max_time, &standard.max_time, |time| {
                        (time.as_secs() / 60).to_string()
                    }),
                ]
                .into_iter()
                .flatten()
                .collect();
                if !limits.is_empty() {
                    self.line(2, "budget", Some(&Writer::map(&limits)));
                }
            }
        }
    }
}

fn device_pairs(device: &Device) -> Vec<Pair> {
    let ios = device.ios.as_ref().map(|ios| {
        let pairs: Vec<Pair> = [
            Some(("model", Writer::flow_plain(&ios.model))),
            ios.os.as_ref().map(|os| ("os", Writer::flow_plain(os))),
            services_value(&ios.services).map(|services| ("services", services)),
        ]
        .into_iter()
        .flatten()
        .collect();
        ("ios", Writer::map(&pairs))
    });
    [
        changed(
            "locale",
            &device.locale,
            &Device::DEFAULT_LOCALE.to_owned(),
            |locale| Writer::plain(locale),
        ),
        ios,
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn services_value(services: &Services) -> Option<String> {
    let list = |services: &BTreeSet<SystemService>| {
        let names: Vec<String> = services.iter().map(|s| s.as_str().to_owned()).collect();
        Writer::list(&names)
    };
    let pairs = match services {
        Services::Without(off) if off.is_empty() => return None,
        Services::Without(off) => vec![("off", list(off))],
        Services::Fast { keep } if keep.is_empty() => vec![("fast", "true".to_owned())],
        Services::Fast { keep } => vec![("fast", "true".to_owned()), ("keep", list(keep))],
    };
    Some(Writer::map(&pairs))
}

fn defaults_pairs(defaults: &Defaults) -> Vec<Pair> {
    let standard = Defaults::default();
    [
        changed(
            "timeoutMs",
            &defaults.timeout,
            &standard.timeout,
            |timeout| timeout.as_millis().to_string(),
        ),
        changed(
            "verificationRuns",
            &defaults.verification_runs,
            &standard.verification_runs,
            i64::to_string,
        ),
        changed(
            "retries",
            &defaults.retries,
            &standard.retries,
            u32::to_string,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn evidence_pairs(evidence: Evidence) -> Vec<Pair> {
    let standard = Evidence::default();
    changed(
        "screenshots",
        &evidence.screenshots,
        &standard.screenshots,
        |screenshots| screenshots.as_str().to_owned(),
    )
    .into_iter()
    .collect()
}

fn healing_pairs(healing: &Healing) -> Vec<Pair> {
    let (auto_apply, standard) = (&healing.auto_apply, AutoApply::default());
    let auto_apply_pairs: Vec<Pair> = [
        changed(
            "maxOps",
            &auto_apply.max_ops,
            &standard.max_ops,
            i64::to_string,
        ),
        changed(
            "allowedOps",
            &auto_apply.allowed_ops,
            &standard.allowed_ops,
            |ops| {
                let words: Vec<&str> = ops.iter().map(|op| op.as_str()).collect();
                Writer::list(&words)
            },
        ),
        changed(
            "minConfidence",
            &auto_apply.min_confidence,
            &standard.min_confidence,
            |confidence| number(*confidence),
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    [
        changed("mode", &healing.mode, &Healing::default().mode, |mode| {
            mode.as_str().to_owned()
        }),
        (!auto_apply_pairs.is_empty()).then(|| ("autoApply", Writer::map(&auto_apply_pairs))),
    ]
    .into_iter()
    .flatten()
    .collect()
}
