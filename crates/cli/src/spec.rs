//! Every command's help and arguments, as the Swift build declared them with
//! swift-argument-parser: the help pages and usage errors are a contract the parity baseline
//! checks byte for byte (`contracts/baseline/cli`), so they're data here, rendered by
//! `help` and matched by `parse`.

/// `crampet --version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    pub abstract_text: &'static str,
    pub discussion: &'static str,
    /// In declaration order: usage lists them so, and usage errors are found in it.
    pub args: &'static [Arg],
    pub subcommands: &'static [Spec],
    pub default_subcommand: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Positional,
    Option,
    Flag,
}

/// How an option takes its values, as swift-argument-parser's `ArrayParsingStrategy` and
/// `SingleValueParsingStrategy` name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parsing {
    /// One value per `--name`.
    Single,
    /// Values up to the next option: `--flow a b`.
    UpToNextOption,
    /// The next word whatever it looks like: `--launch-arg -crampetSkipLogin`.
    Unconditional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arg {
    pub kind: Kind,
    /// The long name without `--`, or a positional's name.
    pub name: &'static str,
    /// An option's value name: `--flow <id>`.
    pub value: &'static str,
    pub help: &'static str,
    pub required: bool,
    pub repeated: bool,
    pub parsing: Parsing,
    /// Shown as ` (default: x)`.
    pub default: Option<&'static str>,
    /// Shown as ` (values: a, b; default: x)`, and the only values an enum takes.
    pub values: &'static [&'static str],
}

impl Arg {
    const fn new(kind: Kind, name: &'static str, value: &'static str, help: &'static str) -> Self {
        Self {
            kind,
            name,
            value,
            help,
            required: false,
            repeated: false,
            parsing: Parsing::Single,
            default: None,
            values: &[],
        }
    }

    const fn positional(name: &'static str, help: &'static str) -> Self {
        Self::new(Kind::Positional, name, name, help).required()
    }

    const fn option(name: &'static str, value: &'static str, help: &'static str) -> Self {
        Self::new(Kind::Option, name, value, help)
    }

    const fn flag(name: &'static str, help: &'static str) -> Self {
        Self::new(Kind::Flag, name, "", help)
    }

    const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    const fn repeated(mut self, parsing: Parsing) -> Self {
        self.repeated = true;
        self.parsing = parsing;
        self
    }

    const fn unconditional(mut self) -> Self {
        self.parsing = Parsing::Unconditional;
        self
    }

    /// A default makes a positional optional.
    const fn default(mut self, value: &'static str) -> Self {
        self.default = Some(value);
        self.required = false;
        self
    }

    const fn values(mut self, values: &'static [&'static str]) -> Self {
        self.values = values;
        self
    }

    /// `<path>`, `--flow <id>`, `--ci`: how help and errors name it.
    pub fn label(&self) -> String {
        match self.kind {
            Kind::Positional => format!("<{}>", self.name),
            Kind::Option => format!("--{} <{}>", self.name, self.value),
            Kind::Flag => format!("--{}", self.name),
        }
    }
}

impl Spec {
    pub fn subcommand(&self, name: &str) -> Option<&'static Spec> {
        let subcommands: &'static [Spec] = self.subcommands;
        subcommands.iter().find(|spec| spec.name == name)
    }

    pub fn arg(&self, name: &str) -> Option<&'static Arg> {
        let args: &'static [Arg] = self.args;
        args.iter().find(|arg| arg.name == name)
    }
}

const PROJECT: Arg = Arg::option(
    "project",
    "project",
    "A folder in the project; its nearest ancestor holding .crampet is the root.",
)
.default(".");

const FOLDER: Arg = Arg::positional("path", "The app's folder: the repository root.").default(".");

const LOCALE: Arg = Arg::option(
    "locale",
    "locale",
    "The simulator's language and region, such as de_DE (default: crampet.yaml's, or en_US).",
);

pub static CRAMPET: Spec = Spec {
    name: "crampet",
    abstract_text: "Describe a user journey in plain English; get a deterministic, self-healing e2e test.",
    discussion: "",
    args: &[],
    subcommands: &[
        DOCTOR, INIT, INSPECT, BUILD, RUN, HEAL, PROPOSALS, SERVICES, BACKGROUND, ENV, AUTH,
        DEVICE, AUTHOR,
    ],
    default_subcommand: None,
};

const fn leaf(
    name: &'static str,
    abstract_text: &'static str,
    discussion: &'static str,
    args: &'static [Arg],
) -> Spec {
    Spec {
        name,
        abstract_text,
        discussion,
        args,
        subcommands: &[],
        default_subcommand: None,
    }
}

pub const DOCTOR: Spec = leaf(
    "doctor",
    "Check Xcode, simulators, the driver build, Claude Code and the agents' sign-in.",
    "Builds CrampetDriver from sources if this Xcode hasn't built it yet, or checks that the \
     selected Xcode built an installed one, and sends Claude one minimal request. Exits 2 when \
     something every run needs fails; warnings (!) don't change it. Claude Code and the sign-in \
     only matter to `crampet author` and healing, so their failures don't change it either.",
    &[Arg::flag(
        "clean",
        "Delete the simulators runs created when a model and OS had none, then check.",
    )],
);

pub const INIT: Spec = leaf(
    "init",
    "Make the app's folder a Crampet project: write .crampet/crampet.yaml.",
    "Inspects the folder (as `crampet inspect` does), then writes .crampet/crampet.yaml with a \
     new project id, the app to test and the simulator to run it on (model and iOS version), \
     an empty .crampet/flows/ and a .crampet/.gitignore. Commit .crampet/: the id names the \
     project on every clone and CI runner. Refuses a folder that's already a project.",
    &[
        FOLDER,
        Arg::option(
            "scheme",
            "scheme",
            "The scheme to test, when the folder has several apps.",
        ),
        Arg::option(
            "bundle-id",
            "bundle-id",
            "The bundle id to test, when a scheme builds several apps.",
        ),
        Arg::option(
            "device",
            "device",
            "The simulator model to pin, as Xcode names it (default: the newest iPhone).",
        ),
    ],
);

pub const INSPECT: Spec = leaf(
    "inspect",
    "Show what kind of app a folder holds and the apps its schemes build.",
    "Asks xcodebuild about every scheme, so it takes a few seconds. A project Crampet can't \
     test yet (React Native, Flutter, Android…) is reported, not an error.",
    &[FOLDER],
);

pub const BUILD: Spec = leaf(
    "build",
    "Build the app under test for the simulator.",
    "Xcode's incremental build decides what to rebuild, in a DerivedData Crampet keeps per \
     checkout, so a build with nothing to do takes about a second. The fingerprint is a hash \
     of the built app: it changes only when the app does, and a run records it.",
    &[
        Arg::option(
            "platform",
            "platform",
            "The platform whose target crampet.yaml names.",
        )
        .default("ios")
        .values(&["ios", "android", "web"]),
        Arg::flag(
            "force",
            "Build from clean: delete this checkout's build output first.",
        ),
        PROJECT,
    ],
);

pub const RUN: Spec = leaf(
    "run",
    "Run the project's flows on a simulator, without AI.",
    "Builds the app and CrampetDriver, boots the simulator crampet.yaml pins in the run's \
     locale, then runs each flow from a fresh launch and prints its steps as they finish. The \
     events and evidence (screenshots, snapshots, crash reports) are in the session's folder, \
     which the summary names. Ctrl-C cancels the run and stops the driver; a second Ctrl-C \
     quits at once. --junit also writes the results as JUnit XML once the run ends, \
     cancelled or not.\n\
     \n\
     --watch runs the flows again when a flow or crampet.yaml changes, or when you press \
     Enter, which is how to rerun after changing the app. It keeps the driver running in \
     between, so a rerun starts sooner; no other run can use the simulator meanwhile. Ctrl-C \
     ends it: 130 if it stops a run, 0 if it was waiting, whatever the last run did.\n\
     \n\
     After the run, unless its heal mode is off, each failure is healed with agents, as \
     `crampet heal` does: a verified repair is a proposal for `crampet proposals`. A run \
     never turns green by healing. With --watch, only --heal turns healing on.\n\
     \n\
     Exit codes: 0 every flow passed, flaky ones included (see --retries); 1 a flow failed; 2 \
     the run couldn't start or go on (the project, an environment, the build, the simulator, the \
     driver); 3 --heal auto applied repairs the flow files have to commit, and every flow that \
     failed passed with one; 130 cancelled.",
    &[
        Arg::option(
            "flow",
            "id",
            "Run the flows with these ids (with --tag: either).",
        )
        .repeated(Parsing::UpToNextOption),
        Arg::option("tag", "tag", "Run the flows with one of these tags.")
            .repeated(Parsing::UpToNextOption),
        Arg::option(
            "env",
            "name",
            "An environment crampet.yaml declares; its flows' values come from it.",
        ),
        Arg::option(
            "var",
            "NAME=value",
            "Give ${vars.NAME} this value, over the environment's.",
        )
        .repeated(Parsing::UpToNextOption),
        LOCALE,
        Arg::option(
            "device-id",
            "udid",
            "Run on this simulator instead of the model crampet.yaml pins.",
        ),
        Arg::option(
            "heal",
            "mode",
            "What to do with failures: nothing, propose repairs, or also apply those \
             healing.autoApply allows (default: crampet.yaml's healing.mode, which --ci doesn't \
             take auto from).",
        )
        .values(&["off", "propose", "auto"]),
        Arg::option(
            "retries",
            "n",
            "Run a failed flow again up to n times; one that then passes is flaky (default: \
             crampet.yaml's, or 0).",
        ),
        Arg::flag("ci", "Record the run as one CI started."),
        Arg::flag(
            "watch",
            "Run again on each change to a flow or crampet.yaml, or on Enter, until Ctrl-C.",
        ),
        Arg::flag(
            "no-recording",
            "Don't record the screen: less CPU, and the replay shows each step's snapshot instead.",
        ),
        Arg::option(
            "artifacts-dir",
            "dir",
            "Write the session's folder here, for CI to upload, instead of Crampet's store.",
        ),
        Arg::option(
            "junit",
            "path",
            "Also write the run's results here as JUnit XML, one testcase per flow.",
        ),
        PROJECT,
    ],
);

pub const HEAL: Spec = leaf(
    "heal",
    "Repair the failures of a run that's over, with agents.",
    "Runs each failed flow again, finds out why it failed and, when the app changed, asks an \
     agent for a repair and verifies it. A repair is a proposal, which `crampet proposals` \
     accepts or rejects: no flow file changes before that, unless the run's heal mode was auto \
     and healing.autoApply allows it. The run doesn't keep its --var values, so give them \
     again. Agents run on the user's Claude login unless `crampet auth` says otherwise. Ctrl-C \
     stops the heal.\n\
     \n\
     Exit codes: 0 every failure got a proposal or needs no repair; 1 one didn't; 2 a heal \
     couldn't start; 3 every repair was applied and every failed flow passed with one; 130 \
     cancelled.",
    &[
        Arg::positional("run-id", "The run, as `crampet run` names it."),
        Arg::option(
            "var",
            "NAME=value",
            "Give ${vars.NAME} this value, over the environment's.",
        )
        .repeated(Parsing::UpToNextOption),
        Arg::option(
            "device-id",
            "udid",
            "Run on this simulator instead of the model crampet.yaml pins.",
        ),
        PROJECT,
    ],
);

pub const PROPOSALS: Spec = Spec {
    name: "proposals",
    abstract_text: "Review the repairs healing proposed, and accept or reject them.",
    discussion: "Accepting writes the repaired flow files, which you commit. A proposal whose \
                 flow file has changed since is superseded, and can't be accepted.",
    args: &[],
    subcommands: &[
        PROPOSALS_LIST,
        PROPOSALS_SHOW,
        PROPOSALS_ACCEPT,
        PROPOSALS_REJECT,
    ],
    default_subcommand: Some("list"),
};

const PROPOSAL_ID: Arg = Arg::positional("id", "The proposal, as `crampet proposals` lists it.");

pub const PROPOSALS_LIST: Spec = leaf(
    "list",
    "List the project's proposals, newest first.",
    "",
    &[PROJECT],
);

pub const PROPOSALS_SHOW: Spec = leaf(
    "show",
    "Show a proposal's diff, triage, checks and pictures.",
    "",
    &[PROPOSAL_ID, PROJECT],
);

pub const PROPOSALS_ACCEPT: Spec = leaf(
    "accept",
    "Write the proposal's flow files.",
    "",
    &[PROPOSAL_ID, PROJECT],
);

pub const PROPOSALS_REJECT: Spec = leaf(
    "reject",
    "Reject the proposal; no flow file changes.",
    "",
    &[PROPOSAL_ID, PROJECT],
);

pub const SERVICES: Spec = Spec {
    name: "services",
    abstract_text: "Show and change which iOS services the project's simulator goes without.",
    discussion: "Siri, widgets, News and the rest start with every simulator and slow its first \
                 minutes, the run in them included. Turned off, the project's flows run on a \
                 simulator Crampet makes for that; yours are never changed. A flow that needs a \
                 service that's off fails, so keep those your app uses. Saved in crampet.yaml, \
                 for your team and CI, which loses its comments.",
    args: &[],
    subcommands: &[
        SERVICES_LIST,
        SERVICES_FAST,
        SERVICES_ON,
        SERVICES_OFF,
        SERVICES_RESET,
    ],
    default_subcommand: Some("list"),
};

pub const SERVICES_LIST: Spec = leaf(
    "list",
    "List the services, whether each is on and what an app needs it for.",
    "",
    &[PROJECT],
);

pub const SERVICES_FAST: Spec = leaf(
    "fast",
    "Turn every service off, except those you keep.",
    "",
    &[
        Arg::option("keep", "service", "Keep these services on.").repeated(Parsing::UpToNextOption),
        PROJECT,
    ],
);

pub const SERVICES_ON: Spec = leaf("on", "Turn services on.", "", &[NAMED_SERVICES, PROJECT]);

pub const SERVICES_OFF: Spec = leaf("off", "Turn services off.", "", &[NAMED_SERVICES, PROJECT]);

const NAMED_SERVICES: Arg = Arg::positional(
    "services",
    "The services' names, as `crampet services` lists them.",
)
.repeated(Parsing::Single);

pub const SERVICES_RESET: Spec = leaf(
    "reset",
    "Turn every service on, and run on your own simulator again.",
    "",
    &[PROJECT],
);

pub const BACKGROUND: Spec = Spec {
    name: "background",
    abstract_text: "Show and change whether the simulator stays ready between commands.",
    discussion: "After `crampet run` or `crampet device`, a background process keeps the test driver \
                 running, so the next command starts in about half the time. It stops by itself after \
                 10 minutes without one. `run --ci` never uses it. The setting is this machine's, \
                 and the app's too.",
    args: &[],
    subcommands: &[
        leaf(
            "status",
            "Say whether it's on, and which simulators are ready.",
            "",
            &[],
        ),
        leaf(
            "on",
            "Keep the simulator ready between runs, as at first.",
            "",
            &[],
        ),
        leaf(
            "off",
            "Start every run from scratch, and stop the background process.",
            "",
            &[],
        ),
        leaf(
            "stop",
            "Stop the background process now; the next run starts another.",
            "A run in progress ends first.",
            &[],
        ),
        leaf(
            "serve",
            "Be the background process. Commands start it themselves.",
            "",
            &[],
        ),
    ],
    default_subcommand: Some("status"),
};

pub const ENV: Spec = Spec {
    name: "env",
    abstract_text: "Import and list an environment's variables and secrets (names only, never values).",
    discussion: "crampet.yaml declares each environment's vars and secrets. A run with --env <name> \
                 reads ${vars.NAME} from the env var NAME, then .crampet/env/<name>.env, and \
                 ${secrets.NAME} from SECRET_NAME, then the same file. The file is gitignored.",
    args: &[],
    subcommands: &[ENV_IMPORT, ENV_LIST],
    default_subcommand: None,
};

pub const ENV_IMPORT: Spec = leaf(
    "import",
    "Add a dotenv file's entries to .crampet/env/<name>.env.",
    "Entries are named as a pipeline's env vars: NAME=value for a variable, SECRET_NAME=value \
     for a secret, each declared for the environment in crampet.yaml. Names already there are \
     replaced. Prints the names imported, never their values.",
    &[
        Arg::positional("file", "A dotenv file: NAME=value lines."),
        Arg::option(
            "env",
            "env",
            "The environment, as crampet.yaml declares it.",
        )
        .required(),
        PROJECT,
    ],
);

pub const ENV_LIST: Spec = leaf(
    "list",
    "List what a run can use and where each value comes from, never the values.",
    "",
    &[
        Arg::option(
            "env",
            "env",
            "The environment; without it, only SECRET_<NAME> env vars.",
        ),
        PROJECT,
    ],
);

pub const AUTH: Spec = Spec {
    name: "auth",
    abstract_text: "Show and change how agents sign in: variables, an API key or a Claude login.",
    discussion: "Agents use the first that's set up: Bedrock or Vertex, or ANTHROPIC_API_KEY, among \
                 the agent variables; then the API key the app saved in the Keychain; then the \
                 Claude login in the config directory, by default your own ~/.claude. Runs \
                 without agents need none of it.",
    args: &[],
    subcommands: &[
        AUTH_STATUS,
        AUTH_LOGIN,
        AUTH_LOGOUT,
        AUTH_CONFIG_DIR,
        AUTH_ENV,
    ],
    default_subcommand: Some("status"),
};

pub const AUTH_STATUS: Spec = leaf(
    "status",
    "Show what agents would sign in with, in order.",
    "",
    &[Arg::flag(
        "check",
        "Also send one minimal request with it, as `crampet doctor` does.",
    )],
);

pub const AUTH_LOGIN: Spec = leaf(
    "login",
    "Sign in with your Claude account, in the browser, into the config directory.",
    "",
    &[],
);

pub const AUTH_LOGOUT: Spec = leaf(
    "logout",
    "Sign out of the Claude login in the config directory.",
    "With the default ~/.claude, that's your own `claude` login too.",
    &[],
);

pub const AUTH_CONFIG_DIR: Spec = leaf(
    "config-dir",
    "Show or choose the CLAUDE_CONFIG_DIR agents run with.",
    "By default agents use your own ~/.claude, its login, hooks, CLAUDE.md and plugins. \
     Another directory has a login of its own (`crampet auth login`) and none of your setup.",
    &[
        Arg {
            required: false,
            ..Arg::positional("directory", "The directory to use.")
        },
        Arg::flag("default", "Go back to your own ~/.claude."),
        Arg::flag(
            "isolated",
            "Use Crampet's own directory, which keeps your setup out of the agents.",
        ),
    ],
);

pub const AUTH_ENV: Spec = Spec {
    name: "env",
    abstract_text: "List, set and remove the agents' variables.",
    discussion: "Agents get the auth variables your login shell exports (ANTHROPIC_API_KEY, \
                 Bedrock's and Vertex's), then the ones set here, which win; a variable set for \
                 one command wins over both. A secret's value goes to the Keychain and is never \
                 shown.",
    args: &[],
    subcommands: &[AUTH_ENV_LIST, AUTH_ENV_SET, AUTH_ENV_UNSET],
    default_subcommand: Some("list"),
};

pub const AUTH_ENV_LIST: Spec = leaf(
    "list",
    "List the agents' variables and where each comes from.",
    "",
    &[],
);

pub const AUTH_ENV_SET: Spec = leaf(
    "set",
    "Set agent variables: NAME=value, or NAME --secret to type a secret's value.",
    "",
    &[
        Arg::positional("assignments", "NAME=value, or NAME with --secret.")
            .repeated(Parsing::Single),
        Arg::flag(
            "secret",
            "Keep the value in the Keychain; without a value, it's asked for, unechoed.",
        ),
    ],
);

pub const AUTH_ENV_UNSET: Spec = leaf(
    "unset",
    "Remove agent variables set with `crampet auth env set`.",
    "",
    &[Arg::positional("names", "The variables' names.").repeated(Parsing::Single)],
);

pub const DEVICE: Spec = leaf(
    "device",
    "Drive the app on a simulator by hand with the agent's device tools.",
    "Builds the app and CrampetDriver, boots the simulator crampet.yaml pins, installs and \
     launches the app, then reads one tool call per line and prints the result as an agent \
     would see it:\n\
     \n  observe\
     \n  tap {\"ref\":\"e3\"}\
     \n  scroll direction=down\
     \n  screenshot            (saved to a file; its path is printed)\
     \n  tools                 (the tools)\
     \n  help tap              (a tool's arguments)\
     \n  quit\n\
     \n\
     Arguments are a JSON object or name=value pairs. Refs come from the latest screen the \
     session showed and stay valid across calls. Input can be piped, one call per line. \
     Ctrl-C stops the driver and exits; the simulator stays booted.\n\
     \n\
     Exit codes: 0 quit; 2 the session couldn't start; 130 interrupted.",
    &[
        Arg::option(
            "env",
            "name",
            "An environment crampet.yaml declares; fill_secret reads its secrets.",
        ),
        LOCALE,
        Arg::option(
            "device-id",
            "udid",
            "Use this simulator instead of the model crampet.yaml pins.",
        ),
        Arg::option(
            "launch-arg",
            "arg",
            "Pass this argument to the app on every launch, such as -crampetSkipLogin.",
        )
        .repeated(Parsing::Single)
        .unconditional(),
        PROJECT,
    ],
);

pub const AUTHOR: Spec = leaf(
    "author",
    "Author a flow from a journey in words, with an agent on a simulator.",
    "The Planner turns the intent into a plan to approve. Crampet then builds the app and \
     CrampetDriver, boots the simulator crampet.yaml pins, launches the app from a clean \
     install and runs the flows the plan reuses; the Operator walks the plan through \
     Crampet's device tools, asking when it needs to. Approve the recording, and the flow \
     is written from it without AI, polished by the Synthesiser pass, and run once from a \
     clean launch; then it's saved to .crampet/flows if you say so.\n\
     \n\
     At each prompt, y approves, other text is your answer or what to change, and q quits \
     without saving. Input can be piped, one reply per line. Ctrl-C cancels the session and \
     stops the driver. The session's events, trace.json and evidence are in its folder, \
     which the header names. Agents run on the user's Claude login unless `crampet auth` \
     says otherwise; `crampet doctor` checks it.\n\
     \n\
     Exit codes: 0 the flow was saved; 1 the session failed or ended without saving; 2 it \
     couldn't start (the project, an environment, the device, claude); 130 interrupted.",
    &[
        Arg::positional("intent", "The user journey, in words."),
        Arg::option(
            "env",
            "name",
            "An environment crampet.yaml declares; the plan's variables and secrets come from it.",
        ),
        LOCALE,
        Arg::option(
            "device-id",
            "udid",
            "Use this simulator instead of the model crampet.yaml pins.",
        ),
        Arg::option(
            "launch-arg",
            "arg",
            "Pass this argument to the app on every launch, the flow's included.",
        )
        .repeated(Parsing::Single)
        .unconditional(),
        Arg::option(
            "flow-id",
            "id",
            "Save the flow with this id (default: authored.<the intent's first words>).",
        ),
        Arg::option(
            "model",
            "model",
            "The model for every agent, or for one role as role=model (planner, operator, \
             synthesizer): an alias such as sonnet, or a model id.",
        )
        .repeated(Parsing::Single),
        PROJECT,
    ],
);
