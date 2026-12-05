//! How a flow file spells a flow, read strictly (D17). Each type reads its own part; a step's keys
//! and its one action key share a mapping: `Step` checks the keys, `Action` finds the action. The
//! keys here are also the ones the canonical writer writes.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use crampet_primitives::{CrampetError, FlowId, Keyword, Permission, Point, Role};
use crampet_yaml::{
    Cursor, Document, FromYaml, KeywordReading, LaterKeys, Mapping, PathComponent, ReadError,
};

use crate::app_launch::AppLaunch;
use crate::flow::{Flow, Preconditions, SystemPrompts};
use crate::format::{
    AlertAction, FILE, LATER_FLOW_KEYS, LATER_PRECONDITION_KEYS, LATER_STEP_KEYS, OVERRIDES,
    PermissionGrant,
};
use crate::selector::{ElementSelector, Relation, SelectorKeys, TextMatch};
use crate::step::{
    Action, AlertResponse, AssertText, InputText, Kind, RunFlow, ScrollUntilVisible, Step, StepId,
    Target, WaitFor,
};
use crate::template::Template;

impl Flow {
    /// Reads a flow file strictly (D17): unknown keys and actions, values of the wrong kind and
    /// broken invariants are `FLOW_INVALID`, located by file, line, column and step id. `source`
    /// is the file's path, for messages.
    pub fn parse(yaml: &str, source: Option<&str>) -> Result<Flow, CrampetError> {
        FILE.decode(yaml, source)
    }

    /// `parse`, also returning the file, to locate problems found later (`unresolved_calls`).
    pub fn read(yaml: &str, source: Option<&str>) -> Result<(Flow, Document), CrampetError> {
        FILE.read(yaml, source)
    }

    /// A `FLOW_INVALID` for each `runFlow` step calling an id that `exists` rejects, located in
    /// `document` (from `read`) as a reading error is.
    pub fn unresolved_calls(
        &self,
        document: &Document,
        exists: impl Fn(&FlowId) -> bool,
    ) -> Vec<CrampetError> {
        self.steps
            .iter()
            .enumerate()
            .filter_map(|(index, step)| {
                let Action::RunFlow(call) = &step.action else {
                    return None;
                };
                if exists(&call.reference) {
                    return None;
                }
                let path = [
                    PathComponent::key("steps"),
                    PathComponent::index(index),
                    PathComponent::key(Kind::RunFlow.as_str()),
                    PathComponent::key("ref"),
                ];
                Some(document.error(
                    &path,
                    format!(
                        "`runFlow` calls `{}`, and no flow has that id",
                        call.reference
                    ),
                    None,
                ))
            })
            .collect()
    }
}

/// `keys` followed by `also`: a mapping that two types read.
fn keys<'a>(keys: &[&'a str], also: &[&'a str]) -> Vec<&'a str> {
    keys.iter().chain(also).copied().collect()
}

fn names<K: Keyword>() -> Vec<&'static str> {
    K::ALL.iter().map(|case| case.as_str()).collect()
}

const TARGET_KEYS: [&str; 2] = ["selector", "fallbacks"];
const TEXT_MATCH_KEYS: [&str; 3] = ["equals", "contains", "matches"];

impl FromYaml for Flow {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &[
                "crampet",
                "id",
                "name",
                "intent",
                "tags",
                "env",
                "preconditions",
                "steps",
            ],
            "the flow",
            &LATER_FLOW_KEYS,
        )?;
        let version: i64 = fields.decode("crampet")?;
        if version != Flow::FORMAT_VERSION {
            return Err(ReadError::new(
                &fields.path_to("crampet"),
                format!(
                    "This Crampet reads flow format {}, not {version}",
                    Flow::FORMAT_VERSION
                ),
            )
            .with_hint("Format 0 is unstable; edit the file to match docs/04-flow-format.md"));
        }
        let id: FlowId = fields.decode("id")?;
        let name: String = fields.decode("name")?;
        let intent: String = fields.decode("intent")?;
        let tags: Vec<String> = fields.decode_optional("tags")?.unwrap_or_default();
        let environments: Vec<String> = fields.decode_optional("env")?.unwrap_or_default();
        let preconditions: Preconditions =
            fields.decode_optional("preconditions")?.unwrap_or_default();
        let steps: Vec<Step> = fields.decode("steps")?;
        cursor.checking(|| Flow::with(id, name, intent, tags, environments, preconditions, steps))
    }
}

impl FromYaml for Preconditions {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &["launchApp", "permissions", "systemPrompts"],
            "preconditions",
            &LATER_PRECONDITION_KEYS,
        )?;
        let mut permissions = HashMap::new();
        if fields.contains("permissions") {
            let settings = fields.field("permissions")?.mapping()?;
            for key in settings.keys() {
                let permission =
                    Permission::read_keyword(key, "a permission", &settings.path_to(key), true)?;
                let grant: PermissionGrant = settings.keyword(key, "a permission setting")?;
                permissions.insert(permission, grant.into());
            }
        }
        Ok(Preconditions {
            launch_app: fields.decode_optional("launchApp")?,
            permissions,
            system_prompts: fields
                .keyword_optional::<SystemPrompts>("systemPrompts", "a systemPrompts setting")?,
        })
    }
}

impl FromYaml for AppLaunch {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &["clearState", "arguments", "environment"],
            "launchApp",
            &LaterKeys::NONE,
        )?;
        let clear_state = fields.flag("clearState")?.unwrap_or(false);
        let arguments: Vec<Template> = fields.decode_optional("arguments")?.unwrap_or_default();
        let environment: BTreeMap<String, Template> =
            fields.decode_optional("environment")?.unwrap_or_default();
        cursor.checking(|| AppLaunch::new(clear_state, arguments, environment))
    }
}

impl FromYaml for Template {
    /// A string, checked for variables when it's read.
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let string: String = cursor.decode()?;
        cursor.checking(|| Template::new(&string))
    }
}

impl FromYaml for StepId {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.decode().map(StepId)
    }
}

impl FromYaml for Step {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &keys(
                &["id", "intent", "optional", "timeoutMs", "locked", "note"],
                &names::<Kind>(),
            ),
            "a step",
            &LATER_STEP_KEYS,
        )?;
        let id: StepId = fields.decode("id")?;
        let intent: String = fields.decode("intent")?;
        let action = Action::read(cursor, &fields)?;
        let is_optional = fields.flag("optional")?.unwrap_or(false);
        // A timeout that isn't positive is refused by `Step::with`, as Swift's `Duration` is.
        let timeout = fields
            .decode_optional::<i64>("timeoutMs")?
            .map(|ms| Duration::from_millis(u64::try_from(ms).unwrap_or(0)));
        let is_locked = fields.flag("locked")?.unwrap_or(false);
        let note: Option<String> = fields.decode_optional("note")?;
        cursor.checking(|| Step::with(id, intent, action, is_optional, timeout, is_locked, note))
    }
}

impl Action {
    /// The step's one action; `Step` reads the rest of the mapping.
    fn read(cursor: &Cursor<'_>, actions: &Mapping<'_>) -> Result<Self, ReadError> {
        let kinds: Vec<Kind> = Kind::ALL
            .iter()
            .copied()
            .filter(|kind| actions.contains(kind.as_str()))
            .collect();
        let [kind] = kinds[..] else {
            let names: Vec<&str> = kinds.iter().map(|kind| kind.as_str()).collect();
            let message = if kinds.is_empty() {
                "The step has no action".to_owned()
            } else {
                format!(
                    "The step has {} actions (`{}`)",
                    kinds.len(),
                    names.join("`, `")
                )
            };
            return Err(cursor
                .error(message)
                .with_hint("Every step has exactly one action; split it into steps"));
        };
        let arguments = actions.field(kind.as_str())?;
        Ok(match kind {
            Kind::LaunchApp => Self::LaunchApp(arguments.decode()?),
            Kind::TapOn => {
                arguments.refuse_keys(&TARGET_KEYS, kind.as_str(), &OVERRIDES)?;
                Self::TapOn(Target::read(&arguments)?)
            }
            Kind::InputText => Self::InputText(arguments.decode()?),
            Kind::HideKeyboard => {
                arguments.refuse_keys(&[], kind.as_str(), &LaterKeys::NONE)?;
                Self::HideKeyboard
            }
            Kind::ScrollUntilVisible => Self::ScrollUntilVisible(arguments.decode()?),
            Kind::WaitFor => Self::WaitFor(arguments.decode()?),
            Kind::AssertVisible | Kind::AssertNotVisible => {
                let fields = arguments.strict_mapping(&["selector"], kind.as_str(), &OVERRIDES)?;
                let selector: ElementSelector = fields.decode("selector")?;
                if kind == Kind::AssertVisible {
                    Self::AssertVisible(selector)
                } else {
                    Self::AssertNotVisible(selector)
                }
            }
            Kind::AssertText => Self::AssertText(arguments.decode()?),
            Kind::HandleAlert => Self::HandleAlert(arguments.decode()?),
            Kind::RunFlow => Self::RunFlow(arguments.decode()?),
        })
    }
}

impl Target {
    /// Reads `selector` and `fallbacks` from an action's arguments; the action checks the other
    /// keys, since it shares the mapping.
    fn read(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.mapping()?;
        let fallbacks: Option<Vec<ElementSelector>> = fields.decode_optional("fallbacks")?;
        if fallbacks.as_ref().is_some_and(Vec::is_empty) {
            return Err(ReadError::new(
                &fields.path_to("fallbacks"),
                "`fallbacks` is empty",
            ));
        }
        Ok(Target::with_fallbacks(
            fields.decode("selector")?,
            fallbacks.unwrap_or_default(),
        ))
    }
}

impl FromYaml for InputText {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &keys(&["text", "mode"], &TARGET_KEYS),
            "inputText",
            &OVERRIDES,
        )?;
        let target = if fields.contains("selector") {
            Some(Target::read(cursor)?)
        } else if fields.contains("fallbacks") {
            return Err(ReadError::new(
                &fields.path_to("fallbacks"),
                "`fallbacks` needs a `selector`",
            ));
        } else {
            None
        };
        Ok(InputText::new(
            target,
            fields.decode("text")?,
            fields
                .keyword_optional("mode", "a mode")?
                .unwrap_or_default(),
        ))
    }
}

impl FromYaml for ScrollUntilVisible {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &keys(&["direction", "maxScrolls"], &TARGET_KEYS),
            "scrollUntilVisible",
            &OVERRIDES,
        )?;
        let target = Target::read(cursor)?;
        let direction = fields
            .keyword_optional("direction", "a direction")?
            .unwrap_or_default();
        let max_scrolls: Option<i64> = fields.decode_optional("maxScrolls")?;
        cursor.checking(|| {
            ScrollUntilVisible::new(
                target,
                direction,
                max_scrolls.unwrap_or(ScrollUntilVisible::DEFAULT_MAX_SCROLLS),
            )
        })
    }
}

impl FromYaml for WaitFor {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["selector", "state"], "waitFor", &OVERRIDES)?;
        Ok(WaitFor::new(
            fields.decode("selector")?,
            fields
                .keyword_optional("state", "a state")?
                .unwrap_or_default(),
        ))
    }
}

impl FromYaml for AssertText {
    /// A selector and one of `equals`, `contains` and `matches`.
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &keys(&["selector"], &TEXT_MATCH_KEYS),
            "assertText",
            &OVERRIDES,
        )?;
        let expected = TextMatch::one_of(&TEXT_MATCH_KEYS, cursor, "assertText")?;
        let selector: ElementSelector = fields.decode("selector")?;
        cursor.checking(|| AssertText::new(selector, expected))
    }
}

impl FromYaml for AlertResponse {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields =
            cursor.strict_mapping(&["action", "button"], "handleAlert", &LaterKeys::NONE)?;
        let action: AlertAction = fields.keyword("action", "an alert action")?;
        match (action, fields.decode_optional::<String>("button")?) {
            (AlertAction::Accept, None) => Ok(Self::Accept),
            (AlertAction::Dismiss, None) => Ok(Self::Dismiss),
            (AlertAction::Tap, Some(button)) => Ok(Self::Tap(button)),
            (AlertAction::Tap, None) => {
                Err(cursor.error("`action: tap` needs the `button` to tap"))
            }
            (_, Some(_)) => Err(ReadError::new(
                &fields.path_to("button"),
                "`button` only goes with `action: tap`",
            )),
        }
    }
}

impl FromYaml for RunFlow {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(&["ref", "vars"], "runFlow", &LaterKeys::NONE)?;
        let reference: FlowId = fields.decode("ref")?;
        let vars: BTreeMap<String, Template> = fields.decode_optional("vars")?.unwrap_or_default();
        cursor.checking(|| RunFlow::new(reference, vars))
    }
}

/// The keys of a selector besides its relations.
const SELECTOR_KEYS: [&str; 7] = ["id", "role", "label", "text", "value", "index", "point"];

impl FromYaml for ElementSelector {
    /// One flow-style mapping, e.g. `{ role: cell, index: 2, childOf: { id: "pay.list" } }`.
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &keys(&SELECTOR_KEYS, &names::<Relation>()),
            "a selector",
            &LaterKeys::NONE,
        )?;
        let mut relations = BTreeMap::new();
        for key in fields.keys() {
            if let Some(relation) = Relation::from_keyword(key) {
                relations.insert(relation, fields.decode(key)?);
            }
        }
        let point = if fields.contains("point") {
            let point = fields.field("point")?;
            point.refuse_keys(&["x", "y"], "point", &LaterKeys::NONE)?;
            Some(point.decode::<Point>()?)
        } else {
            None
        };
        let keys = SelectorKeys {
            identifier: fields.decode_optional("id")?,
            role: fields.keyword_optional::<Role>("role", "a role")?,
            label: fields.decode_optional("label")?,
            text: fields.decode_optional("text")?,
            value: fields.decode_optional("value")?,
            index: fields.decode_optional("index")?,
            relations,
            point,
        };
        cursor.checking(|| ElementSelector::new(keys))
    }
}

impl FromYaml for TextMatch {
    /// `"Sign in"`, `{ contains: "card" }` or `{ matches: "^Card \\d+$" }`.
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        if cursor.mapping().is_err() {
            return cursor.decode().map(TextMatch::Equals);
        }
        let keys = ["contains", "matches"];
        cursor.refuse_keys(&keys, "a text match", &LaterKeys::NONE)?;
        TextMatch::one_of(&keys, cursor, "a text match")
    }
}

impl TextMatch {
    /// The one of `keys` that the mapping has (`assertText` also allows `equals`).
    fn one_of(keys: &[&str], cursor: &Cursor<'_>, what: &str) -> Result<Self, ReadError> {
        let fields = cursor.mapping()?;
        let present: Vec<&str> = keys
            .iter()
            .copied()
            .filter(|key| fields.contains(key))
            .collect();
        let [key] = present[..] else {
            return Err(cursor.error(format!(
                "{what} needs exactly one of `{}`",
                keys.join("`, `")
            )));
        };
        match key {
            "equals" => fields.decode(key).map(Self::Equals),
            "contains" => fields.decode(key).map(Self::Contains),
            _ => {
                let pattern: String = fields.decode(key)?;
                fields.checking(key, || Self::matching(&pattern))
            }
        }
    }
}
