//! How the domain reads on screen: the Swift `+Presentation` extensions (`SessionSummary`,
//! `RunViewState`, `RunResult`, `FlowRow`, `Evidence`, `Route`) and the Foundation formats they
//! use. Pure, so each is tested without a window.
//!
//! Dates are written in UTC, as `en_US` writes them: Foundation formats in the user's locale and
//! time zone, which needs a dependency the rebuild hasn't taken (listed in #311's report).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_design_system::Icon;
use crampet_design_system::{SelectorGrade, StatusTone};
use crampet_engine::progress::{ProgressFlow, ProgressStep};
use crampet_engine::session_event::LogLevel;
use crampet_engine::{RunOutcome, SessionState, SessionSummary};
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
/// units that aren't zero, so a run left behind reads `1d 1h` rather than `1,461m`
/// (`ElapsedTime.swift`).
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

// Dates

/// `now`, `4m`, `2h`, `3d`, then the date: a sidebar row's age, as the prototype writes it.
pub fn age(date: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(date).unwrap_or_default().as_secs();
    match seconds {
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        86_400..604_800 => format!("{}d", seconds / 86_400),
        _ => {
            let civil = Civil::of(date);
            format!("{} {}", MONTHS[civil.month - 1], civil.day)
        }
    }
}

/// `2 minutes ago`, `yesterday`, `last week`: `.relative(presentation: .named)`, with
/// `abbreviated` its `unitsStyle: .abbreviated` (`2 mins ago`). Foundation counts days by the
/// calendar; this counts them by 24 hours.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "seconds and days, positive and far below 2^52"
)]
pub fn relative(date: SystemTime, now: SystemTime, abbreviated: bool) -> String {
    let (seconds, future) = match now.duration_since(date) {
        Ok(past) => (past.as_secs_f64(), false),
        Err(ahead) => (ahead.duration().as_secs_f64(), true),
    };
    let round = |value: f64| value.round().max(1.0) as u64;
    let (count, unit, short, last) = if seconds < 59.5 {
        (seconds.round() as u64, "second", "sec", None)
    } else if seconds < 3570. {
        (round(seconds / 60.), "minute", "min", None)
    } else if seconds < 84_600. {
        (round(seconds / 3600.), "hour", "hr", None)
    } else {
        let days = round(seconds / 86_400.);
        if days < 7 {
            (days, "day", "day", Some(("yesterday", "tomorrow")))
        } else if days < 28 {
            (
                round(days as f64 / 7.),
                "week",
                "wk",
                Some(("last week", "next week")),
            )
        } else if days < 365 {
            (
                round(days as f64 / 30.),
                "month",
                "mo",
                Some(("last month", "next month")),
            )
        } else {
            (
                round(days as f64 / 365.),
                "year",
                "yr",
                Some(("last year", "next year")),
            )
        }
    };
    if count == 1
        && let Some((past, ahead)) = last
    {
        let named = if future { ahead } else { past };
        return match (abbreviated, unit) {
            (true, "week") => named.replace("week", "wk"),
            (true, "month") => named.replace("month", "mo"),
            (true, "year") => named.replace("year", "yr"),
            _ => named.to_owned(),
        };
    }
    let unit = if abbreviated { short } else { unit };
    // Foundation's abbreviations take an `s` too, but `mo` doesn't.
    let plural = if count == 1 || unit == "mo" { "" } else { "s" };
    if future {
        format!("in {count} {unit}{plural}")
    } else {
        format!("{count} {unit}{plural} ago")
    }
}

/// `Dec 12, 2026 at 1:40 AM`: `formatted(date: .abbreviated, time: .shortened)`.
pub fn date_time(date: SystemTime) -> String {
    let c = Civil::of(date);
    let (hour, meridiem) = match c.hour {
        0 => (12, "AM"),
        1..12 => (c.hour, "AM"),
        12 => (12, "PM"),
        _ => (c.hour - 12, "PM"),
    };
    format!(
        "{} {}, {} at {hour}:{:02} {meridiem}",
        MONTHS[c.month - 1],
        c.day,
        c.year,
        c.minute
    )
}

/// `14:03:07`: a log line's time.
pub fn clock(date: SystemTime) -> String {
    let c = Civil::of(date);
    format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A UTC date's fields (Howard Hinnant's `civil_from_days`).
#[derive(Debug, PartialEq, Eq)]
struct Civil {
    year: i64,
    month: usize,
    day: u32,
    hour: u64,
    minute: u64,
    second: u64,
}

impl Civil {
    fn of(date: SystemTime) -> Self {
        let seconds = date
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let (days, rest) = (
            i64::try_from(seconds / 86_400).unwrap_or(0),
            seconds % 86_400,
        );
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Self {
            year,
            month: usize::try_from(month).unwrap_or(1),
            day: u32::try_from(day).unwrap_or(1),
            hour: rest / 3600,
            minute: rest % 3600 / 60,
            second: rest % 60,
        }
    }
}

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

/// What ran, as the prototype names a session: the flow, or how many; the start time before any
/// has finished.
pub fn session_title(summary: &SessionSummary) -> String {
    match summary.flows.as_slice() {
        [] => date_time(summary.started_at),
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

fn failed_count(summary: &SessionSummary) -> usize {
    summary.flows.len() - passed_count(summary)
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
        SessionState::Completed => match (passed_count(summary), failed_count(summary)) {
            (0, 0) => "No flows".to_owned(),
            (passed, 0) => format!("{passed} passed"),
            (0, failed) => format!("{failed} failed"),
            (passed, failed) => format!("{passed} passed, {failed} failed"),
        },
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
        SessionState::Completed if failed_count(summary) == 0 => StatusTone::Pass,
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
        SessionState::Completed => match failed_count(summary) {
            0 => "Passed".to_owned(),
            failed => format!("{failed} failed"),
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
    }
}

pub fn result_tone(status: RunResultStatus) -> StatusTone {
    match status {
        RunResultStatus::Passed => StatusTone::Pass,
        RunResultStatus::Failed | RunResultStatus::Error => StatusTone::Fail,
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
    match &flow.result {
        Some(result) => result_title(result.status),
        None if flow.is_stopped => "Stopped",
        None => "Running",
    }
}

pub fn flow_tone(flow: &ProgressFlow) -> StatusTone {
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

/// The kind's glyph, standing in for its SF Symbol.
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

/// The route's glyph, standing in for its SF Symbol.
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
        for (ms, text) in cases {
            assert_eq!(brief(Duration::from_millis(ms)), text, "{ms} ms");
        }
    }

    #[test]
    fn elapsed_keeps_the_first_two_units_that_arent_zero() {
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
        for (s, text) in cases {
            assert_eq!(elapsed(Duration::from_secs(s)), text, "{s} s");
        }
    }

    #[test]
    fn byte_counts_read_as_foundations_file_style() {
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
        for (bytes, text) in cases {
            assert_eq!(byte_count(bytes), text, "{bytes} bytes");
        }
    }

    #[test]
    fn ages_count_up_then_give_the_date() {
        let now = UNIX_EPOCH + Duration::from_mins(29_950_000);
        let ago = |s| now - Duration::from_secs(s);
        assert_eq!(age(ago(59), now), "now");
        assert_eq!(age(ago(4 * 60), now), "4m");
        assert_eq!(age(ago(2 * 3600), now), "2h");
        assert_eq!(age(ago(3 * 86_400), now), "3d");
        assert_eq!(age(ago(30 * 86_400), now), "Nov 11");
        assert_eq!(age(now + Duration::from_secs(5), now), "now");
    }

    #[test]
    fn relative_dates_name_the_nearest_unit() {
        let now = UNIX_EPOCH + Duration::from_mins(29_950_000);
        let ago = |s| now - Duration::from_secs(s);
        let cases = [
            (10, "10 seconds ago", "10 secs ago"),
            (60, "1 minute ago", "1 min ago"),
            (125, "2 minutes ago", "2 mins ago"),
            (3599, "1 hour ago", "1 hr ago"),
            (7200, "2 hours ago", "2 hrs ago"),
            (86_399, "yesterday", "yesterday"),
            (172_800, "2 days ago", "2 days ago"),
            (604_800, "last week", "last wk"),
            (1_209_600, "2 weeks ago", "2 wks ago"),
            (2_592_000, "last month", "last mo"),
            (31_536_000, "last year", "last yr"),
            (63_072_000, "2 years ago", "2 yrs ago"),
        ];
        for (seconds, named, abbreviated) in cases {
            assert_eq!(relative(ago(seconds), now, false), named, "{seconds} s");
            assert_eq!(
                relative(ago(seconds), now, true),
                abbreviated,
                "{seconds} s"
            );
        }
        assert_eq!(
            relative(now + Duration::from_secs(5), now, false),
            "in 5 seconds"
        );
    }

    #[test]
    fn dates_read_in_utc() {
        let date = UNIX_EPOCH + Duration::from_mins(29_950_000);
        assert_eq!(date_time(date), "Dec 11, 2026 at 2:40 PM");
        assert_eq!(clock(date), "14:40:00");
        assert_eq!(date_time(UNIX_EPOCH), "Jan 1, 1970 at 12:00 AM");
        let leap = UNIX_EPOCH + Duration::from_hours(264_384);
        assert_eq!(date_time(leap), "Feb 29, 2000 at 12:00 AM");
    }

    #[test]
    fn likenesses_say_why_an_element_is_near() {
        let title = |key, kind| likeness_title(Likeness::new(key, kind));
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
