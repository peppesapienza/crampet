//! Strict reading: unknown keys, duplicate keys, wrong kinds and YAML's own number, alias and
//! merge-key rules, with the marks, prefixes and wording users see. The messages are pinned here
//! before the flow and project models port, so a change to the reader shows up on its own.

use crampet_primitives::error::Code;
use crampet_primitives::{Keyword, Role};
use crampet_yaml::{
    Cursor, Format, FromYaml, KeywordReading, LaterKeys, NamedItems, ReadError, Value,
};

// A cut-down crampet.yaml.

const CONFIG: Format = Format::new("crampet.yaml", Code::ConfigInvalid, None);
const LATER_PLATFORMS: LaterKeys = LaterKeys::new(&["android"], "Android is M10");

#[derive(Debug, Clone, Copy, PartialEq)]
enum HealMode {
    Off,
    Propose,
    Auto,
}

impl Keyword for HealMode {
    const ALL: &'static [Self] = &[Self::Off, Self::Propose, Self::Auto];
    fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Propose => "propose",
            Self::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum HealChange {
    Selector,
    Fallback,
}

impl Keyword for HealChange {
    const ALL: &'static [Self] = &[Self::Selector, Self::Fallback];
    fn as_str(self) -> &'static str {
        match self {
            Self::Selector => "selector",
            Self::Fallback => "fallback",
        }
    }
}

impl FromYaml for HealChange {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        cursor.keyword("a heal change")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum AgentRole {
    Planner,
    Operator,
}

impl Keyword for AgentRole {
    const ALL: &'static [Self] = &[Self::Planner, Self::Operator];
    fn as_str(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Operator => "operator",
        }
    }
}

#[derive(Debug)]
struct Config;

impl FromYaml for Config {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let keys = [
            "crampet",
            "project",
            "targets",
            "device",
            "defaults",
            "interruptions",
            "healing",
            "agents",
        ];
        let fields = cursor.strict_mapping(&keys, "the config", &LaterKeys::NONE)?;
        let project =
            fields
                .field("project")?
                .strict_mapping(&["id"], "project", &LaterKeys::NONE)?;
        let _: String = project.decode("id")?;
        let targets =
            fields
                .field("targets")?
                .strict_mapping(&["ios"], "targets", &LATER_PLATFORMS)?;
        if let Some(ios) = targets.get("ios") {
            let ios = ios.strict_mapping(
                &[
                    "project",
                    "workspace",
                    "scheme",
                    "configuration",
                    "bundleId",
                ],
                "an iOS target",
                &LaterKeys::NONE,
            )?;
            let _: String = ios.decode("scheme")?;
        }
        if let Some(device) = fields.get("device") {
            let device = device.strict_mapping(&["locale", "ios"], "device", &LaterKeys::NONE)?;
            if let Some(ios) = device.get("ios") {
                ios.strict_mapping(&["model", "os"], "an iOS device", &LaterKeys::NONE)?;
            }
        }
        if let Some(defaults) = fields.get("defaults") {
            let defaults = defaults.strict_mapping(
                &["timeoutMs", "verificationRuns"],
                "defaults",
                &LaterKeys::NONE,
            )?;
            let _: Option<i64> = defaults.decode_optional("timeoutMs")?;
        }
        let _: Option<Vec<std::collections::BTreeMap<String, String>>> =
            fields.decode_optional("interruptions")?;
        if let Some(healing) = fields.get("healing") {
            let healing =
                healing.strict_mapping(&["mode", "autoApply"], "healing", &LaterKeys::NONE)?;
            let _: Option<HealMode> = healing.keyword_optional("mode", "a heal mode")?;
            if let Some(auto_apply) = healing.get("autoApply") {
                let auto_apply = auto_apply.strict_mapping(
                    &["maxOps", "allowedOps", "minConfidence"],
                    "autoApply",
                    &LaterKeys::NONE,
                )?;
                let _: Option<Vec<HealChange>> = auto_apply.decode_optional("allowedOps")?;
            }
        }
        if let Some(agents) = fields.get("agents") {
            let agents = agents.mapping()?;
            for key in agents.keys() {
                if key == "default" {
                    agents.field(key)?.strict_mapping(
                        &["agent"],
                        "the agents' default",
                        &LaterKeys::NONE,
                    )?;
                    continue;
                }
                AgentRole::read_keyword(key, "an agent role", &agents.path_to(key), true)?;
            }
        }
        Ok(Config)
    }
}

const MINIMAL_CONFIG: &str = "\
crampet: 0
project:
  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301
targets:
  ios:
    project: App.xcodeproj
    scheme: App
    bundleId: com.example.app
";

const HEADER: &str = "crampet: 0\nproject:\n  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301\n";

fn config_error(yaml: &str) -> String {
    let error = CONFIG.decode::<Config>(yaml, None).expect_err(yaml);
    assert_eq!(error.code, Code::ConfigInvalid);
    error.message
}

#[test]
fn a_config_refusal_names_the_place_it_is_in() {
    // Given config files that each break one rule
    let cases = [
        (
            format!("{MINIMAL_CONFIG}timeout: 5"),
            "crampet.yaml:9:1: Unknown key `timeout` in the config",
        ),
        (
            format!("{MINIMAL_CONFIG}device:\n  ios: {{ model: iPhone 17, runtime: \"27\" }}"),
            "crampet.yaml:10:28: Unknown key `runtime` in an iOS device",
        ),
        (
            MINIMAL_CONFIG.replace("scheme: App", "scheme: App\n    sdk: iphoneos"),
            "crampet.yaml:8:5: Unknown key `sdk` in an iOS target",
        ),
        (
            format!("{HEADER}targets:\n  android: {{ module: app }}"),
            "crampet.yaml:5:3: `android` isn't supported yet",
        ),
        (
            format!("{MINIMAL_CONFIG}healing: {{ mode: yes }}"),
            "crampet.yaml:9:18: `yes` isn't a heal mode",
        ),
        (
            format!("{MINIMAL_CONFIG}healing:\n  autoApply: {{ allowedOps: [selector, rewrite] }}"),
            "crampet.yaml:10:39: `rewrite` isn't a heal change",
        ),
        (
            format!("{MINIMAL_CONFIG}agents:\n  surgeon: {{}}"),
            "crampet.yaml:10:3: `surgeon` isn't an agent role",
        ),
        (
            format!("{MINIMAL_CONFIG}agents:\n  default: {{ model: opus }}"),
            "crampet.yaml:10:14: Unknown key `model` in the agents' default",
        ),
        (
            format!("{MINIMAL_CONFIG}defaults: {{ timeoutMs: soon }}"),
            "crampet.yaml:9:24: Expected a whole number, found text `soon`",
        ),
        (
            format!("{MINIMAL_CONFIG}interruptions: {{ title: Rate }}"),
            "crampet.yaml:9:16: Expected a list, found a mapping",
        ),
        (
            "crampet: 0\ntargets: {}".to_owned(),
            "crampet.yaml:1:1: `project` is missing",
        ),
        (
            format!("{HEADER}  name: App"),
            "crampet.yaml:4:3: Unknown key `name` in project",
        ),
        (
            String::new(),
            "crampet.yaml: The crampet.yaml file is empty",
        ),
    ];

    // When / Then each refusal names the place it's in
    for (yaml, message) in cases {
        assert_eq!(config_error(&yaml), message, "{yaml}");
    }
}

#[test]
fn a_duplicate_key_is_refused_at_its_first_occurrence() {
    // When / Then a duplicate key is refused at its first occurrence
    assert_eq!(
        config_error(&format!("{MINIMAL_CONFIG}targets: {{}}")),
        "crampet.yaml:4:1: `targets` appears twice in the same mapping"
    );
    assert!(
        config_error(&MINIMAL_CONFIG.replace("project: App.xcodeproj", "scheme: App"))
            .contains("`scheme` appears twice")
    );
}

#[test]
fn an_unknown_key_or_value_hints_at_the_known_ones() {
    // When / Then an unknown key or value is hinted with the known ones
    let error = CONFIG
        .decode::<Config>(&format!("{HEADER}  name: App"), None)
        .unwrap_err();
    assert_eq!(error.hint.as_deref(), Some("Expected `id`"));
    let error = CONFIG
        .decode::<Config>(&format!("{HEADER}targets:\n  android: {{}}"), None)
        .unwrap_err();
    assert_eq!(error.hint.as_deref(), Some("Android is M10"));
    let error = CONFIG
        .decode::<Config>(&format!("{MINIMAL_CONFIG}healing: {{ mode: yes }}"), None)
        .unwrap_err();
    assert_eq!(
        error.hint.as_deref(),
        Some("Use one of: off, propose, auto")
    );
}

#[test]
fn a_source_path_is_the_file_named_in_the_message() {
    // Given a config with an unknown key, read from a named file
    let yaml = format!("{MINIMAL_CONFIG}timeout: 5");

    // When it is decoded
    let error = CONFIG
        .decode::<Config>(&yaml, Some(".crampet/crampet.yaml"))
        .unwrap_err();

    // Then the message starts with the file name
    assert!(
        error.message.starts_with(".crampet/crampet.yaml:9:1:"),
        "{}",
        error.message
    );
}

#[test]
fn a_syntax_error_is_located_and_a_second_document_is_refused() {
    // When / Then a syntax error is located, and a second document is refused
    assert_eq!(
        config_error("crampet: 0\nproject: id: x\n"),
        "crampet.yaml:2:12: This isn't valid YAML: mapping values are not allowed in this context"
    );
    assert!(config_error("a: 1\n---\nb: 2\n").contains("but found another document"));
}

// A cut-down flow.

const FLOW: Format = Format::new(
    "flow",
    Code::FlowInvalid,
    Some(NamedItems::new("steps", "id", "step")),
);
const LATER_STEP_KEYS: LaterKeys =
    LaterKeys::new(&["longPressOn"], "M1 reads the core of the flow format");
const LATER_TOP_KEYS: LaterKeys = LaterKeys::new(&["meta"], "M1 reads the core of the flow format");
const OVERRIDES: LaterKeys = LaterKeys::new(&["ios", "android"], "Overrides come later");

#[derive(Debug)]
struct Flow;

#[derive(Debug)]
struct Selector;

impl FromYaml for Selector {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields =
            cursor.strict_mapping(&["id", "role", "label"], "a selector", &LaterKeys::NONE)?;
        let _: Option<Role> = fields.keyword_optional("role", "a role")?;
        Ok(Selector)
    }
}

#[derive(Debug)]
struct Step;

impl FromYaml for Step {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &[
                "id",
                "intent",
                "optional",
                "timeoutMs",
                "tapOn",
                "hideKeyboard",
            ],
            "a step",
            &LATER_STEP_KEYS,
        )?;
        let _: String = fields.decode("id")?;
        let _ = fields.flag("optional")?;
        let _: Option<i64> = fields.decode_optional("timeoutMs")?;
        if let Some(tap) = fields.get("tapOn") {
            let tap = tap.strict_mapping(&["selector", "fallbacks"], "tapOn", &OVERRIDES)?;
            let _: Selector = tap.decode("selector")?;
        }
        Ok(Step)
    }
}

impl FromYaml for Flow {
    fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
        let fields = cursor.strict_mapping(
            &["crampet", "id", "name", "intent", "steps"],
            "a flow",
            &LATER_TOP_KEYS,
        )?;
        let version: i64 = fields.decode("crampet")?;
        fields.checking("crampet", || {
            if version == 0 {
                Ok(())
            } else {
                Err(crampet_primitives::CrampetError::new(
                    Code::FlowInvalid,
                    format!("This Crampet reads flow format 0, not {version}"),
                ))
            }
        })?;
        let _: Vec<Step> = fields.decode("steps")?;
        Ok(Flow)
    }
}

/// A flow with one step, `s1`, whose `tapOn` is `selector` and which has `extra` keys.
fn minimal(top: &str, selector: &str, extra: &str) -> String {
    let extra = if extra.is_empty() {
        String::new()
    } else {
        format!("{extra}\n    ")
    };
    format!(
        "crampet: 0\nid: auth.login\nname: Name\nintent: Intent\n{top}\nsteps:\n  - id: s1\n    \
         intent: Tap it\n    {extra}tapOn: {{ selector: {selector} }}\n  "
    )
}

const SELECTOR: &str = "{ id: \"welcome.signIn\" }";

fn flow_error(yaml: &str) -> String {
    let error = FLOW.decode::<Flow>(yaml, None).expect_err(yaml);
    assert_eq!(error.code, Code::FlowInvalid);
    error.message
}

#[test]
fn a_flow_refusal_names_the_step_it_is_in() {
    // Given flow files that each break one rule
    let cases = [
        (
            "crampet: 1\nid: a\nname: n\nintent: i\nsteps: []".to_owned(),
            "flow:1:10: This Crampet reads flow format 0, not 1",
        ),
        (
            minimal("", SELECTOR, "timeoutMS: 5"),
            "flow:9:5: step s1: Unknown key `timeoutMS` in a step",
        ),
        (
            minimal("", SELECTOR, "longPressOn: {}"),
            "flow:9:5: step s1: `longPressOn` isn't supported yet",
        ),
        (
            minimal("meta: {}", SELECTOR, ""),
            "flow:5:1: `meta` isn't supported yet",
        ),
        (
            minimal("", "{ role: buton }", ""),
            "flow:9:32: step s1: `buton` isn't a role",
        ),
    ];

    // When / Then each refusal names the step it's in
    for (yaml, message) in cases {
        assert_eq!(flow_error(&yaml), message, "{yaml}");
    }
    // Each of these messages must contain its part.
    let parts = [
        (
            minimal("", "{ id: \"x\" }, ios: { id: \"y\" }", ""),
            "step s1: `ios` isn't supported yet",
        ),
        (
            minimal("id: again", SELECTOR, ""),
            "`id` appears twice in the same mapping",
        ),
        (
            minimal("", SELECTOR, "optional: yes"),
            "step s1: Expected `true` or `false`, found `yes`",
        ),
        (
            minimal("", "\"welcome\"", ""),
            "step s1: Expected a mapping for a selector, found text",
        ),
        (
            minimal("", "~", ""),
            "step s1: Expected a mapping for a selector, found nothing",
        ),
    ];

    // When / Then each message contains the part that names the problem
    for (yaml, part) in parts {
        let message = flow_error(&yaml);
        assert!(message.contains(part), "{message} doesn't contain {part}");
    }
}

#[test]
fn a_document_locates_a_problem_found_after_reading() {
    // Given a flow read from a named file
    let yaml = minimal("", SELECTOR, "");
    let (_, document) = FLOW
        .read::<Flow>(&yaml, Some("auth/login.flow.yaml"))
        .unwrap();
    let path = [
        crampet_yaml::PathComponent::key("steps"),
        crampet_yaml::PathComponent::index(0),
        crampet_yaml::PathComponent::key("tapOn"),
    ];

    // When a problem is found after reading, at a JSON path
    let error = document.error(&path, "`runFlow` calls `x`, and no flow has that id", None);

    // Then it is located in the file and step
    assert_eq!(
        error.message,
        "auth/login.flow.yaml:9:12: step s1: `runFlow` calls `x`, and no flow has that id"
    );
}

#[test]
fn a_patched_value_is_refused_at_the_json_pointer_of_the_problem() {
    // Given three values, each wrong in a different place
    let timeout = FLOW
        .value(&minimal("", SELECTOR, "timeoutMs: \"500\""), None)
        .unwrap();
    let unknown = FLOW
        .value(&minimal("", "{ id: \"a\" }", "selectr: 1"), None)
        .unwrap();
    let version = FLOW
        .value("crampet: 1\nid: a\nname: n\nintent: i\nsteps: []", None)
        .unwrap();

    // When / Then each is refused at the JSON pointer of its problem
    assert_eq!(
        FLOW.decode_value::<Flow>(&timeout, Some("patched flow"))
            .unwrap_err()
            .message,
        "patched flow at /steps/{id=s1}/timeoutMs: Expected a whole number, found text `500`"
    );
    assert_eq!(
        FLOW.decode_value::<Flow>(&unknown, Some("patched flow"))
            .unwrap_err()
            .message,
        "patched flow at /steps/{id=s1}/selectr: Unknown key `selectr` in a step"
    );
    assert_eq!(
        FLOW.decode_value::<Flow>(&version, Some("patched flow"))
            .unwrap_err()
            .message,
        "patched flow at /crampet: This Crampet reads flow format 0, not 1"
    );
}

#[test]
fn a_value_keeps_each_scalar_kind_by_its_tag() {
    // Given a value with scalars of each kind
    let value = FLOW
        .value(
            "a: 500\nb: \"500\"\nc: true\nd: yes\ne: 1.5\nf: ~\ng: [x, 0x1F]\n",
            None,
        )
        .unwrap();

    // When it is encoded
    let json = serde_json::to_string(&value).unwrap();

    // Then each scalar keeps its kind, and the display matches
    assert_eq!(
        json,
        r#"{"a":500,"b":"500","c":true,"d":true,"e":1.5,"f":null,"g":["x",31]}"#
    );
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), value);
    assert_eq!(
        value.to_string(),
        r#"{"a": 500, "b": "500", "c": true, "d": true, "e": 1.5, "f": null, "g": ["x", 31]}"#
    );
}

#[test]
fn yams_number_forms_are_read() {
    // Given a type that reads YAML's number forms
    #[derive(Debug)]
    struct Numbers(Vec<i64>, Vec<f64>);
    impl FromYaml for Numbers {
        fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
            let fields = cursor.mapping()?;
            Ok(Numbers(fields.decode("ints")?, fields.decode("doubles")?))
        }
    }

    // When the numbers are read
    let numbers = FLOW
        .decode::<Numbers>("ints: [0, 12, -3, +4, 1_000, 0x1F, 0b101, 0o17, 017, 1:30]\ndoubles: [1.5, 2, -0.25, 1e3, .inf]\n", None)
        .unwrap();

    // Then each number has its value
    assert_eq!(numbers.0, [0, 12, -3, 4, 1000, 31, 5, 15, 15, 90]);
    assert_eq!(numbers.1, [1.5, 2.0, -0.25, 1000.0, f64::INFINITY]);
}

#[test]
fn aliases_and_merge_keys_read_as_yams_reads_them() {
    // Given a type that reads aliases and merge keys
    #[derive(Debug, PartialEq)]
    struct Pair(String, String);
    impl FromYaml for Pair {
        fn from_yaml(cursor: &Cursor<'_>) -> Result<Self, ReadError> {
            let fields = cursor.mapping()?;
            Ok(Pair(fields.decode("a")?, fields.decode("b")?))
        }
    }

    // When the pairs are read
    let pairs: Vec<Pair> = FLOW
        .decode(
            "- &base { a: x, b: y }\n- *base\n- { <<: *base, b: z }\n",
            None,
        )
        .unwrap();

    // Then each alias and merge key reads as YAML reads it
    assert_eq!(
        pairs,
        [
            Pair("x".into(), "y".into()),
            Pair("x".into(), "y".into()),
            Pair("x".into(), "z".into())
        ]
    );
}
