//! A run session as `JUnit` XML, which CI systems read. One testcase per flow
//! the run selected or skipped, rendered from `RunProgress::verdicts` like `crampet run`'s
//! summary (D51), so it says only what the log says and can be written again for a past session.
//! Behaviour: docs/08-interfaces.md §4.

use std::fs;
use std::path::Path;
use std::time::Duration;

use crampet_execution::{RunResultStatus, Trigger};
use crampet_primitives::error::Code;
use crampet_primitives::wire::iso8601;
use crampet_primitives::{CrampetError, Keyword};

use crate::progress::{ProgressFlow, RunProgress, Verdict};
use crate::request::SessionFiles;
use crate::session_event::{FlowRecord, SessionState};

#[derive(Debug, Clone, PartialEq)]
pub struct JunitReport {
    pub progress: RunProgress,
    /// Where the evidence paths point.
    pub folder: SessionFiles,
    pub hostname: String,
}

impl JunitReport {
    pub fn new(progress: RunProgress, folder: SessionFiles) -> Self {
        Self::with_hostname(progress, folder, local_hostname())
    }

    pub fn with_hostname(progress: RunProgress, folder: SessionFiles, hostname: String) -> Self {
        Self {
            progress,
            folder,
            hostname,
        }
    }

    pub fn xml(&self) -> String {
        let cases = self.test_cases();
        let count = |element| {
            cases
                .iter()
                .filter(|case| case.verdict.element() == Some(element))
                .count()
        };
        let counts = format!(
            " tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\"",
            cases.len(),
            count(Element::Failure),
            count(Element::Error),
            count(Element::Skipped)
        );
        let time = self.progress.duration().unwrap_or_else(|| {
            cases
                .iter()
                .map(|case| case.duration.unwrap_or_default())
                .sum()
        });
        // The strict JUnit XSD takes a UTC timestamp without a zone, no attributes on
        // `testsuites`, and requires `hostname`, `id`, `package`, `system-out` and `system-err`
        // on a suite in it.
        let timestamp = self.progress.started_at.map_or_else(String::new, |at| {
            let stamp = iso8601::format(at);
            format!(" timestamp=\"{}\"", stamp.trim_end_matches('Z'))
        });
        let suite = format!("name=\"crampet\"{counts} time=\"{}\"", junit_seconds(time));
        let host = format!(
            " hostname=\"{}\" id=\"0\" package=\"crampet\"",
            attribute_escaped(&self.hostname)
        );
        let mut lines = vec![
            r#"<?xml version="1.0" encoding="UTF-8"?>"#.to_owned(),
            "<testsuites>".to_owned(),
            format!("  <testsuite {suite}{timestamp}{host}>"),
            "    <properties>".to_owned(),
        ];
        lines.extend(self.properties().iter().map(|(name, value)| {
            format!(
                "      <property name=\"{}\" value=\"{}\"/>",
                attribute_escaped(name),
                attribute_escaped(value)
            )
        }));
        lines.push("    </properties>".to_owned());
        lines.extend(cases.iter().flat_map(TestCase::lines));
        lines.push("    <system-out/>".to_owned());
        match &self.progress.error {
            Some(error) if self.progress.state == Some(SessionState::Error) => lines.push(format!(
                "    <system-err>{}</system-err>",
                text_escaped(&error.lines().join("\n"))
            )),
            _ => lines.push("    <system-err/>".to_owned()),
        }
        lines.extend(["  </testsuite>", "</testsuites>", ""].map(str::to_owned));
        lines.join("\n")
    }

    /// Writes `xml` to `file`, creating its folder.
    pub fn write(&self, file: &Path) -> Result<(), CrampetError> {
        let written = (|| {
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            // Atomically, as `Data.write(options: .atomic)` does.
            let partial = file.with_extension("xml.partial");
            fs::write(&partial, self.xml())?;
            fs::rename(&partial, file)
        })();
        written.map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!(
                    "Couldn't write the JUnit report to {}: {error}",
                    file.display()
                ),
            )
        })
    }

    /// Where and what the run ran against, once the device was ready, and the session's folder.
    fn properties(&self) -> Vec<(String, String)> {
        let mut properties = Vec::new();
        if let Some(run) = &self.progress.run {
            let setup = &run.setup;
            properties.push(("device".to_owned(), setup.device_name.clone()));
            properties.push((
                "os".to_owned(),
                format!("{} {}", setup.os_name, setup.os_version),
            ));
            properties.push(("locale".to_owned(), setup.locale.to_string()));
            if !setup.services_off.is_empty() {
                let off: Vec<&str> = setup.services_off.iter().map(|s| s.as_str()).collect();
                properties.push(("servicesOff".to_owned(), off.join(" ")));
            }
            if let Some(build) = &setup.build {
                properties.push(("app".to_owned(), build.clone()));
            }
            if let Some(environment) = &setup.environment {
                properties.push(("environment".to_owned(), environment.clone()));
            }
            properties.push(("trigger".to_owned(), trigger(setup.trigger).to_owned()));
        }
        // A folder, written as the Swift build writes a directory's URL: ending in its separator.
        let mut session = self.folder.path.display().to_string();
        if !session.ends_with(std::path::MAIN_SEPARATOR) {
            session.push(std::path::MAIN_SEPARATOR);
        }
        properties.push(("session".to_owned(), session));
        properties
    }

    fn test_cases(&self) -> Vec<TestCase> {
        self.progress
            .verdicts()
            .into_iter()
            .map(|verdict| match verdict {
                Verdict::Finished(flow, result) => self.finished(&flow, &result),
                Verdict::Stopped(flow) => self.stopped(&flow),
                Verdict::Skipped(restriction) => TestCase {
                    name: restriction.flow.to_string(),
                    duration: None,
                    verdict: CaseVerdict::Skipped(restriction.to_string()),
                },
                Verdict::NotRun(id) => TestCase {
                    name: id.to_string(),
                    duration: None,
                    verdict: self.not_run(),
                },
            })
            .collect()
    }

    fn stopped(&self, flow: &ProgressFlow) -> TestCase {
        let step = flow.steps.last();
        let at = step.map_or_else(String::new, |step| format!(" at {}", step.path));
        let mut details: Vec<String> = step
            .map(|step| format!("{}: {}", step.path, step.intent))
            .into_iter()
            .collect();
        if let Some(error) = &self.progress.error {
            details.extend(error.lines());
        }
        details.extend(evidence_lines(&flow.evidence_in(&self.folder)));
        TestCase {
            name: flow.id.to_string(),
            duration: None,
            verdict: CaseVerdict::Problem(
                Element::Error,
                Problem {
                    kind: self.session_ending(),
                    message: format!("stopped{at} before it finished"),
                    details: details.join("\n"),
                },
            ),
        }
    }

    fn finished(&self, flow: &ProgressFlow, result: &FlowRecord) -> TestCase {
        let duration = Some(Duration::from_millis(
            u64::try_from(result.duration_ms).unwrap_or(0),
        ));
        let verdict = match result.status {
            RunResultStatus::Passed => CaseVerdict::Passed,
            RunResultStatus::Flaky => CaseVerdict::Flaky(
                flow.earlier
                    .iter()
                    .filter_map(|attempt| Some(self.problem(attempt, attempt.result.as_ref()?)))
                    .collect(),
            ),
            RunResultStatus::Failed => {
                CaseVerdict::Problem(Element::Failure, self.problem(flow, result))
            }
            RunResultStatus::Error => {
                CaseVerdict::Problem(Element::Error, self.problem(flow, result))
            }
        };
        TestCase {
            name: flow.id.to_string(),
            duration,
            verdict,
        }
    }

    /// Why an attempt that didn't pass stopped, and where its evidence is.
    fn problem(&self, flow: &ProgressFlow, result: &FlowRecord) -> Problem {
        let mut details = Vec::new();
        if let Some(path) = &result.stopped_at {
            details.push(match flow.intent(path) {
                Some(intent) => format!("{path}: {intent}"),
                None => path.to_string(),
            });
        }
        if let Some(error) = &result.error {
            details.extend(error.lines());
        }
        if let Some(app_state) = result.app_state
            && app_state != crampet_device::AppState::Foreground
        {
            details.push(format!("app: {}", app_state.as_str()));
        }
        details.extend(evidence_lines(&flow.evidence_in(&self.folder)));
        let kind = result.error.as_ref().map_or_else(
            || status(result.status).to_owned(),
            |error| error.code.as_str().to_owned(),
        );
        let message = [
            result.stopped_at.as_ref().map(|path| format!("at {path}")),
            result.error.as_ref().map(|error| error.message.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(": ");
        let message = if !message.is_empty() {
            message
        } else if result.status == RunResultStatus::Failed {
            "failed".to_owned()
        } else {
            "couldn't go on".to_owned()
        };
        Problem {
            kind,
            message,
            details: details.join("\n"),
        }
    }

    /// A flow the run didn't get to: skipped when someone cancelled the run, else an error, so
    /// CI doesn't read a broken build as a green run.
    fn not_run(&self) -> CaseVerdict {
        if self.progress.state == Some(SessionState::Cancelled) {
            return CaseVerdict::Skipped("not run: the run was cancelled".to_owned());
        }
        let error = self.progress.error.as_ref();
        CaseVerdict::Problem(
            Element::Error,
            Problem {
                kind: self.session_ending(),
                message: format!(
                    "not run: {}",
                    error.map_or("the run ended early", |error| error.message.as_str())
                ),
                details: error.map_or_default(|error| error.lines().join("\n")),
            },
        )
    }

    /// The type of a stopped or unrun flow's error: the session's error code, else how it ended.
    fn session_ending(&self) -> String {
        if let Some(error) = &self.progress.error {
            error.code.as_str().to_owned()
        } else if let Some(state) = self.progress.state {
            state.as_str().to_owned()
        } else {
            "ended".to_owned()
        }
    }
}

fn evidence_lines(evidence: &[String]) -> Vec<String> {
    if evidence.is_empty() {
        return Vec::new();
    }
    std::iter::once("evidence:".to_owned())
        .chain(evidence.iter().map(|path| format!("  {path}")))
        .collect()
}

fn status(status: RunResultStatus) -> &'static str {
    match status {
        RunResultStatus::Passed => "passed",
        RunResultStatus::Failed => "failed",
        RunResultStatus::Error => "error",
        RunResultStatus::Flaky => "flaky",
    }
}

fn trigger(trigger: Trigger) -> &'static str {
    match trigger {
        Trigger::Cli => "cli",
        Trigger::App => "app",
        Trigger::Ci => "ci",
    }
}

/// The element a testcase holds, named as `JUnit` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    Failure,
    Error,
    Skipped,
}

impl Element {
    fn as_str(self) -> &'static str {
        match self {
            Element::Failure => "failure",
            Element::Error => "error",
            Element::Skipped => "skipped",
        }
    }
}

enum CaseVerdict {
    Passed,
    /// Passed, after these attempts failed (D85).
    Flaky(Vec<Problem>),
    /// A `failure` or an `error`.
    Problem(Element, Problem),
    Skipped(String),
}

struct Problem {
    kind: String,
    message: String,
    details: String,
}

impl Problem {
    fn line(&self, element: &str) -> String {
        format!(
            "      <{element} message=\"{}\" type=\"{}\">{}</{element}>",
            attribute_escaped(&self.message),
            attribute_escaped(&self.kind),
            text_escaped(&self.details)
        )
    }
}

impl CaseVerdict {
    fn element(&self) -> Option<Element> {
        match self {
            CaseVerdict::Passed | CaseVerdict::Flaky(_) => None,
            CaseVerdict::Problem(element, _) => Some(*element),
            CaseVerdict::Skipped(_) => Some(Element::Skipped),
        }
    }
}

struct TestCase {
    name: String,
    /// `None` for a flow that didn't finish.
    duration: Option<Duration>,
    verdict: CaseVerdict,
}

impl TestCase {
    fn lines(&self) -> Vec<String> {
        let time = self.duration.map_or_else(String::new, |duration| {
            format!(" time=\"{}\"", junit_seconds(duration))
        });
        let open = format!(
            "    <testcase name=\"{}\" classname=\"crampet\"{time}",
            attribute_escaped(&self.name)
        );
        match &self.verdict {
            CaseVerdict::Passed => vec![open + "/>"],
            CaseVerdict::Skipped(message) => vec![
                open + ">",
                format!(
                    "      <skipped message=\"{}\"/>",
                    attribute_escaped(message)
                ),
                "    </testcase>".to_owned(),
            ],
            CaseVerdict::Flaky(failures) => std::iter::once(open + ">")
                .chain(failures.iter().map(|failure| failure.line("flakyFailure")))
                .chain(["    </testcase>".to_owned()])
                .collect(),
            CaseVerdict::Problem(element, problem) => vec![
                open + ">",
                problem.line(element.as_str()),
                "    </testcase>".to_owned(),
            ],
        }
    }
}

/// Seconds with milliseconds, `12.000`.
fn junit_seconds(duration: Duration) -> String {
    let milliseconds = duration.as_millis();
    format!("{}.{:03}", milliseconds / 1000, milliseconds % 1000)
}

/// Escaped for an element's text. Characters XML 1.0 can't hold at all, even as references
/// (most controls, such as an ANSI escape in a driver's message), become U+FFFD.
fn text_escaped(text: &str) -> String {
    escaping_xml(text, |character| match character {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        _ => None,
    })
}

/// Escaped for a double-quoted attribute; line breaks and tabs as references, which attribute
/// value normalisation would otherwise turn into spaces.
fn attribute_escaped(text: &str) -> String {
    escaping_xml(text, |character| match character {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        '"' => Some("&quot;"),
        '\'' => Some("&apos;"),
        '\n' => Some("&#10;"),
        '\r' => Some("&#13;"),
        '\t' => Some("&#9;"),
        _ => None,
    })
}

fn escaping_xml(text: &str, reference: impl Fn(char) -> Option<&'static str>) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if let Some(reference) = reference(character) {
            escaped.push_str(reference);
        } else if is_xml_character(character) {
            escaped.push(character);
        } else {
            escaped.push('\u{FFFD}');
        }
    }
    escaped
}

/// XML 1.0's `Char` production (surrogates aren't `char`s).
fn is_xml_character(character: char) -> bool {
    matches!(u32::from(character), 0x9 | 0xA | 0xD | 0x20..=0xFFFD | 0x1_0000..=0x10_FFFF)
}

/// This machine's name, from `gethostname` as the Swift build reads it: a DNS lookup can take
/// seconds.
pub fn local_hostname() -> String {
    #[cfg(unix)]
    {
        let name = rustix::system::uname();
        let name = name.nodename().to_string_lossy().into_owned();
        if name.is_empty() {
            "localhost".to_owned()
        } else {
            name
        }
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".to_owned())
    }
}
