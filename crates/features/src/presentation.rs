//! How the domain reads on screen: the words, tones and formats for sessions, runs, results,
//! flows, evidence and routes. Pure, so each is tested without a window.
//!
//! Dates are written in UTC, as `en_US` writes them: the user's locale and time zone need a
//! dependency the app hasn't taken (listed in #311's report).

use std::time::Duration;

use crampet_design_system::Icon;
use crampet_design_system::{SelectorGrade, StatusTone};
use crampet_engine::progress::{ProgressFlow, ProgressStep};
use crampet_engine::session_event::LogLevel;
use crampet_engine::session_event::SessionState;
use crampet_engine::{RunOutcome, SessionSummary};

use crampet_execution::{
    HealMode, Likeness, LikenessKey, LikenessKind, RunResultStatus, StepPath, StepStatus, Trigger,
};
use crampet_flows::Grade;
use crampet_workspace::evidence::EvidenceItemKind;
use crampet_workspace::runs::RunViewState;
use crampet_workspace::window::{AgentPage, Route};

// Durations

/// `1.2s`, `2m 5.0s`, `2.0m`: a step's or flow's time at a glance, as Foundation's
/// `.units([.minutes, .seconds], width: .narrow, fractionalPart: .show(length: 1))` writes it.
/// The fraction rounds half to even, and a zero seconds part is dropped onto the minutes.
pub fn brief(duration: Duration) -> String {
    let tenths = round_half_even(duration.as_millis(), 100);
    let (minutes, rest) = (tenths / 600, tenths % 600);
    if minutes == 0 {
        format!("{}.{}s", rest / 10, rest % 10)
    } else if rest == 0 {
        format!("{minutes}.0m")
    } else {
        format!("{minutes}m {}.{}s", rest / 10, rest % 10)
    }
}

/// [`brief`] for the milliseconds a step or flow record holds.
pub fn brief_ms(milliseconds: i64) -> String {
    brief(Duration::from_millis(
        u64::try_from(milliseconds).unwrap_or(0),
    ))
}

/// `59s`, `1h 5s`, `1d 1h`: how long a session has run, in whole seconds and its first two
/// units that aren't zero, so a run left behind reads `1d 1h` rather than `1,461m`.
pub fn elapsed(duration: Duration) -> String {
    let seconds = round_half_even(duration.as_millis(), 1000);
    let units: [(u128, &str); 4] = [(86_400, "d"), (3600, "h"), (60, "m"), (1, "s")];
    let shown: Vec<usize> = (0..units.len())
        .filter(|&i| {
            seconds % units.get(i.wrapping_sub(1)).map_or(u128::MAX, |u| u.0) / units[i].0 > 0
        })
        .take(2)
        .collect();
    let Some(&last) = shown.last() else {
        return "0s".to_owned();
    };
    // The last unit shown takes the rest, rounded: 2d 7h 33m reads `2d 8h`.
    shown
        .iter()
        .map(|&i| {
            let above = units.get(i.wrapping_sub(1)).map_or(u128::MAX, |u| u.0);
            let count = if i == last {
                round_half_even(seconds % above, units[i].0)
            } else {
                seconds % above / units[i].0
            };
            format!("{count}{}", units[i].1)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn round_half_even(value: u128, unit: u128) -> u128 {
    let (whole, rest) = (value / unit, value % unit);
    match (rest * 2).cmp(&unit) {
        std::cmp::Ordering::Less => whole,
        std::cmp::Ordering::Greater => whole + 1,
        std::cmp::Ordering::Equal => whole + whole % 2,
    }
}

// Dates: in the local time zone, as Foundation writes them (#317).

pub use crampet_design_system::dates::{age, clock, date_time, relative};

// Sizes

/// `512 bytes`, `20 kB`, `1.2 MB`, `1.23 GB`: `.byteCount(style: .file)` in `en_US`.
pub fn byte_count(bytes: u64) -> String {
    match bytes {
        0 => return "Zero kB".to_owned(),
        1 => return "1 byte".to_owned(),
        // Foundation moves to kB a byte early.
        2..999 => return format!("{bytes} bytes"),
        _ => {}
    }
    let units: [(u64, &str, u32); 4] = [
        (1_000, "kB", 0),
        (1_000_000, "MB", 1),
        (1_000_000_000, "GB", 2),
        (1_000_000_000_000, "TB", 2),
    ];
    let mut index = units
        .iter()
        .rposition(|(size, ..)| u128::from(bytes) * 1000 > 999 * u128::from(*size))
        .unwrap_or(0);
    loop {
        let (size, unit, decimals) = units[index];
        let scale = 10u128.pow(decimals);
        let scaled = round_half_even(u128::from(bytes) * scale, u128::from(size));
        if scaled >= 1000 * scale && index + 1 < units.len() {
            index += 1;
            continue;
        }
        let (whole, fraction) = (scaled / scale, scaled % scale);
        let fraction = if fraction == 0 {
            String::new()
        } else {
            let digits = format!("{fraction:0width$}", width = decimals as usize);
            format!(".{}", digits.trim_end_matches('0'))
        };
        return format!("{whole}{fraction} {unit}");
    }
}

// Sessions

/// What ran: the flow, or how many; the start time before any
/// has finished.
pub fn session_title(summary: &SessionSummary) -> String {
    match summary.flows.as_slice() {
        // The lists that show it say when beside it.
        [] if summary.state.is_terminal() => "No flows ran".to_owned(),
        [] => "Starting".to_owned(),
        [flow] => flow.id.to_string(),
        flows => format!("{} flows", flows.len()),
    }
}

fn passed_count(summary: &SessionSummary) -> usize {
    summary
        .flows
        .iter()
        .filter(|f| f.status == RunResultStatus::Passed)
        .count()
}

fn flaky_count(summary: &SessionSummary) -> usize {
    summary
        .flows
        .iter()
        .filter(|f| f.status == RunResultStatus::Flaky)
        .count()
}

fn failed_count(summary: &SessionSummary) -> usize {
    summary
        .flows
        .iter()
        .filter(|f| !f.status.has_passed())
        .count()
}

/// `Run · 5 passed, 1 failed`: the kind, then where it is or how it ended.
pub fn session_status_line(summary: &SessionSummary) -> String {
    let status = match summary.state {
        SessionState::Queued
        | SessionState::Building
        | SessionState::PreparingDevice
        | SessionState::Executing => "Running".to_owned(),
        SessionState::Error => "Error".to_owned(),
        SessionState::Cancelled => "Cancelled".to_owned(),
        SessionState::Abandoned => "Abandoned".to_owned(),
        SessionState::Completed => {
            let counts: Vec<String> = [
                (passed_count(summary), "passed"),
                (failed_count(summary), "failed"),
                (flaky_count(summary), "flaky"),
            ]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
            if counts.is_empty() {
                "No flows".to_owned()
            } else {
                counts.join(", ")
            }
        }
    };
    format!("Run · {status}")
}

pub fn session_tone(summary: &SessionSummary) -> StatusTone {
    match summary.state {
        SessionState::Queued
        | SessionState::Building
        | SessionState::PreparingDevice
        | SessionState::Executing => StatusTone::Running,
        SessionState::Cancelled => StatusTone::Neutral,
        SessionState::Abandoned => StatusTone::Attention,
        SessionState::Completed if failed_count(summary) == 0 => {
            if flaky_count(summary) == 0 {
                StatusTone::Pass
            } else {
                StatusTone::Attention
            }
        }
        SessionState::Completed | SessionState::Error => StatusTone::Fail,
    }
}

/// The Runs table's Result column: where a running session is, or how it ended.
pub fn session_result_title(summary: &SessionSummary) -> String {
    match summary.state {
        SessionState::Queued => "Queued".to_owned(),
        SessionState::Building => "Building".to_owned(),
        SessionState::PreparingDevice => "Preparing".to_owned(),
        SessionState::Executing => "Executing".to_owned(),
        SessionState::Error => "Error".to_owned(),
        SessionState::Cancelled => "Cancelled".to_owned(),
        SessionState::Abandoned => "Abandoned".to_owned(),
        SessionState::Completed => match (failed_count(summary), flaky_count(summary)) {
            (0, 0) => "Passed".to_owned(),
            (0, flaky) => format!("{flaky} flaky"),
            (failed, _) => format!("{failed} failed"),
        },
    }
}

/// The Runs table's Flows column: how many of the flows that finished passed, `5/6`.
pub fn session_flows_text(summary: &SessionSummary) -> String {
    if summary.flows.is_empty() {
        "–".to_owned()
    } else {
        format!("{}/{}", passed_count(summary), summary.flows.len())
    }
}

/// How long it ran, `None` while it does.
pub fn session_duration(summary: &SessionSummary) -> Option<Duration> {
    summary
        .ended_at
        .map(|end| end.duration_since(summary.started_at).unwrap_or_default())
}

// Runs

pub fn result_title(status: RunResultStatus) -> &'static str {
    match status {
        RunResultStatus::Passed => "Passed",
        RunResultStatus::Failed => "Failed",
        RunResultStatus::Error => "Error",
        RunResultStatus::Flaky => "Flaky",
    }
}

pub fn result_tone(status: RunResultStatus) -> StatusTone {
    match status {
        RunResultStatus::Passed => StatusTone::Pass,
        RunResultStatus::Failed | RunResultStatus::Error => StatusTone::Fail,
        RunResultStatus::Flaky => StatusTone::Attention,
    }
}

/// The phase while the session runs, then the run's verdict as the CLI gives it. A session whose
/// process died has no verdict: it says so.
pub fn run_status_title(run: &RunViewState) -> String {
    if run.phase() == SessionState::Abandoned {
        return "Abandoned".to_owned();
    }
    match run.outcome() {
        Some(RunOutcome::Passed) => "Passed".to_owned(),
        Some(RunOutcome::Failed) => format!("{} Failed", run.failed_flow_count()),
        Some(RunOutcome::Error) => "Error".to_owned(),
        Some(RunOutcome::Cancelled) => "Cancelled".to_owned(),
        None => match run.phase() {
            SessionState::Queued => "Queued",
            SessionState::Building => "Building",
            SessionState::PreparingDevice => "Preparing Device",
            SessionState::Executing => "Executing",
            // A session in a terminal phase always has an outcome.
            _ => "Ended",
        }
        .to_owned(),
    }
}

pub fn run_status_tone(run: &RunViewState) -> StatusTone {
    if run.phase() == SessionState::Abandoned {
        return StatusTone::Attention;
    }
    match run.outcome() {
        Some(RunOutcome::Passed) => StatusTone::Pass,
        Some(RunOutcome::Failed | RunOutcome::Error) => StatusTone::Fail,
        Some(RunOutcome::Cancelled) => StatusTone::Neutral,
        None if run.phase() == SessionState::Queued => StatusTone::Neutral,
        None => StatusTone::Running,
    }
}

/// What ran: the flow's name, or how many flows; `None` before one has started.
pub fn run_title(run: &RunViewState) -> Option<String> {
    match run.flows.as_slice() {
        [] => None,
        [flow] => Some(
            run.name(&flow.id)
                .map_or_else(|| flow.id.to_string(), str::to_owned),
        ),
        flows => Some(format!("{} flows", flows.len())),
    }
}

/// `From the CLI · env local · iPhone 17 · iOS 27.0 · en_US · heal off`, once the device is
/// ready; what's known before then.
pub fn run_setup_line(run: &RunViewState) -> String {
    let Some(started) = &run.run else {
        return run.started_at.map_or_else(
            || "Waiting for the log".to_owned(),
            |at| format!("Started {}", date_time(at)),
        );
    };
    let setup = &started.setup;
    let trigger = match setup.trigger {
        Trigger::Cli => "From the CLI",
        Trigger::App => "From the app",
        Trigger::Ci => "From CI",
    };
    let heal = match setup.heal_mode {
        HealMode::Off => "off",
        HealMode::Propose => "propose",
        HealMode::Auto => "auto",
    };
    [
        Some(trigger.to_owned()),
        setup.environment.as_ref().map(|env| format!("env {env}")),
        Some(setup.device_name.clone()),
        Some(format!("{} {}", setup.os_name, setup.os_version)),
        Some(setup.locale.to_string()),
        Some(format!("heal {heal}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// How far a session got through one phase of the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseMark {
    Done,
    /// The phase the session is in.
    Now,
    /// Where an error stopped it.
    Failed,
    /// Where a cancel stopped it, or its process died.
    Stopped,
    Pending,
}

/// The rail's phases, from Queued to Completed, each marked by how far the session got.
pub fn phase_marks(run: &RunViewState) -> Vec<(&'static str, PhaseMark)> {
    let phases = [
        (SessionState::Queued, "Queued"),
        (SessionState::Building, "Building"),
        (SessionState::PreparingDevice, "Preparing Device"),
        (SessionState::Executing, "Executing"),
    ];
    let reached = phases
        .iter()
        .position(|(state, _)| *state == run.reached_phase())
        .unwrap_or(0);
    let mut marks: Vec<(&'static str, PhaseMark)> = phases
        .iter()
        .enumerate()
        .map(|(index, (_, title))| {
            let mark = match index.cmp(&reached) {
                std::cmp::Ordering::Less => PhaseMark::Done,
                std::cmp::Ordering::Greater => PhaseMark::Pending,
                std::cmp::Ordering::Equal => match run.phase() {
                    SessionState::Completed => PhaseMark::Done,
                    SessionState::Error => PhaseMark::Failed,
                    SessionState::Cancelled | SessionState::Abandoned => PhaseMark::Stopped,
                    _ => PhaseMark::Now,
                },
            };
            (*title, mark)
        })
        .collect();
    let completed = if run.phase() == SessionState::Completed {
        PhaseMark::Done
    } else {
        PhaseMark::Pending
    };
    marks.push(("Completed", completed));
    marks
}

pub fn flow_status_title(flow: &ProgressFlow) -> &'static str {
    let flow = flow.decisive();
    match &flow.result {
        Some(result) => result_title(result.status),
        None if flow.is_stopped => "Stopped",
        None => "Running",
    }
}

pub fn flow_tone(flow: &ProgressFlow) -> StatusTone {
    let flow = flow.decisive();
    match &flow.result {
        Some(result) => result_tone(result.status),
        None if flow.is_stopped => StatusTone::Neutral,
        None => StatusTone::Running,
    }
}

pub fn step_tone(step: &ProgressStep) -> StatusTone {
    match step.result.as_ref().map(|r| r.status) {
        None if step.is_stopped => StatusTone::Neutral,
        None => StatusTone::Running,
        Some(StepStatus::Passed) => StatusTone::Pass,
        Some(StepStatus::Failed) => StatusTone::Fail,
        Some(StepStatus::Skipped) => StatusTone::Neutral,
    }
}

/// A log line's level as its colour's tone: debug recedes.
pub fn log_tone(level: LogLevel) -> Option<StatusTone> {
    match level {
        LogLevel::Debug => None,
        LogLevel::Info => Some(StatusTone::Running),
        LogLevel::Warning => Some(StatusTone::Attention),
        LogLevel::Error => Some(StatusTone::Fail),
    }
}

// Flows

/// What a selector of this grade finds an element by (docs/04-flow-format.md, Selectors).
pub fn grade_basis(grade: Grade) -> &'static str {
    match grade {
        Grade::A => "identifier",
        Grade::B => "role + label",
        Grade::C => "text only",
        Grade::D => "position",
        Grade::F => "coordinates",
    }
}

pub fn grade_badge(grade: Grade) -> SelectorGrade {
    match grade {
        Grade::A => SelectorGrade::A,
        Grade::B => SelectorGrade::B,
        Grade::C => SelectorGrade::C,
        Grade::D => SelectorGrade::D,
        Grade::F => SelectorGrade::F,
    }
}

// Evidence

pub fn evidence_kind_title(kind: EvidenceItemKind) -> &'static str {
    match kind {
        EvidenceItemKind::Snapshot => "Snapshots",
        EvidenceItemKind::Screenshot => "Screenshots",
        EvidenceItemKind::Log => "Logs",
        EvidenceItemKind::CrashReport => "Crash Reports",
        EvidenceItemKind::Other => "Other",
    }
}

/// The kind's icon.
pub fn evidence_kind_icon(kind: EvidenceItemKind) -> Icon {
    match kind {
        EvidenceItemKind::Snapshot => Icon::ListTree,
        EvidenceItemKind::Screenshot => Icon::Image,
        EvidenceItemKind::Log => Icon::Terminal,
        EvidenceItemKind::CrashReport => Icon::OctagonAlert,
        EvidenceItemKind::Other => Icon::File,
    }
}

/// `s3`, `s1 › s3` for a called flow's step.
pub fn step_title(path: &StepPath) -> String {
    path.ids
        .iter()
        .map(crampet_flows::StepId::as_str)
        .collect::<Vec<_>>()
        .join(" › ")
}

/// `label contains it`, as "Where it stopped" says why an element is near.
pub fn likeness_title(likeness: Likeness) -> String {
    let key = match likeness.key {
        Some(LikenessKey::Identifier) => "identifier",
        Some(LikenessKey::Label) => "label",
        Some(LikenessKey::Text) => "text",
        Some(LikenessKey::Value) => "value",
        None => "role",
    };
    match likeness.kind {
        LikenessKind::Equal => format!("same {key}"),
        LikenessKind::Contains => format!("{key} contains it"),
        LikenessKind::ContainedIn => format!("{key} is part of it"),
        LikenessKind::SharesWord => format!("{key} shares a word"),
        LikenessKind::Role => "same role".to_owned(),
    }
}

// Window

pub fn route_title(route: Route) -> &'static str {
    match route {
        Route::Overview => "Overview",
        Route::Author => "Author",
        Route::Flows => "Flows",
        Route::Runs => "Runs",
        Route::HealInbox => "Heal Inbox",
        Route::Environments => "Environments",
        Route::Agents => "Agents",
        Route::Session(_) => "Session",
    }
}

/// The route's icon.
pub fn route_icon(route: Route) -> Icon {
    match route {
        Route::Overview => Icon::LayoutGrid,
        Route::Author => Icon::Layers,
        Route::Flows => Icon::Waypoints,
        Route::Runs => Icon::CirclePlay,
        Route::HealInbox => Icon::Bandage,
        Route::Environments => Icon::SlidersHorizontal,
        Route::Agents => Icon::Sparkles,
        Route::Session(_) => Icon::CircleDotFilled,
    }
}

pub fn agent_page_title(page: AgentPage) -> &'static str {
    match page {
        AgentPage::ClaudeCode => "Claude Code",
    }
}

/// `~/Developer/…` rather than `/Users/name/Developer/…`, as `abbreviatingWithTildeInPath`.
pub fn abbreviating_with_tilde(path: &std::path::Path) -> String {
    let home = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned());
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brief_writes_tenths_and_drops_zero_seconds_as_foundation_does() {
        // Given durations and their text
        let cases = [
            (0, "0.0s"),
            (40, "0.0s"),
            (50, "0.0s"),
            (1_234, "1.2s"),
            (59_960, "1.0m"),
            (60_000, "1.0m"),
            (120_000, "2.0m"),
            (125_000, "2m 5.0s"),
            (3_725_500, "62m 5.5s"),
        ];

        // When / Then each is written so
        for (ms, text) in cases {
            assert_eq!(brief(Duration::from_millis(ms)), text, "{ms} ms");
        }
    }

    #[test]
    fn elapsed_keeps_the_first_two_units_that_arent_zero() {
        // Given durations and their text
        let cases = [
            (0, "0s"),
            (59, "59s"),
            (3600, "1h"),
            (3661, "1h 1m"),
            (3725, "1h 2m"),
            (3605, "1h 5s"),
            (86_405, "1d 5s"),
            (90_061, "1d 1h"),
            (200_000, "2d 8h"),
            (125, "2m 5s"),
        ];

        // When / Then each is written so
        for (s, text) in cases {
            assert_eq!(elapsed(Duration::from_secs(s)), text, "{s} s");
        }
    }

    #[test]
    fn byte_counts_read_as_foundations_file_style() {
        // Given sizes and their text
        let cases = [
            (0, "Zero kB"),
            (1, "1 byte"),
            (512, "512 bytes"),
            (998, "998 bytes"),
            (999, "1 kB"),
            (1_536, "2 kB"),
            (20_480, "20 kB"),
            (999_000, "999 kB"),
            (999_949, "1 MB"),
            (1_050_000, "1 MB"),
            (1_250_000, "1.2 MB"),
            (1_234_567, "1.2 MB"),
            (12_345_678, "12.3 MB"),
            (999_999_999, "1 GB"),
            (1_234_567_890, "1.23 GB"),
            (5_000_000_000, "5 GB"),
            (12_345_678_901, "12.35 GB"),
        ];

        // When / Then each is written so
        for (bytes, text) in cases {
            assert_eq!(byte_count(bytes), text, "{bytes} bytes");
        }
    }

    #[test]
    fn likenesses_say_why_an_element_is_near() {
        // Given each kind of likeness
        let title = |key, kind| likeness_title(Likeness::new(key, kind));

        // When / Then it says what matched
        assert_eq!(
            title(Some(LikenessKey::Label), LikenessKind::Contains),
            "label contains it"
        );
        assert_eq!(
            title(Some(LikenessKey::Identifier), LikenessKind::Equal),
            "same identifier"
        );
        assert_eq!(title(None, LikenessKind::Role), "same role");
        assert_eq!(
            title(Some(LikenessKey::Text), LikenessKind::SharesWord),
            "text shares a word"
        );
    }
}
