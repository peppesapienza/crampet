//! `crampet-parity`: measures a crampet binary against the baseline in contracts/baseline
//! (#291). `scripts/parity/compare.sh` runs it; contracts/baseline/README.md says what's compared.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crampet_parity::cases::{Case, help_cases};
use crampet_parity::diff::diff;
use crampet_parity::golden::golden;
use crampet_parity::tolerance::{Median, Unit};
use crampet_parity::{Layout, tolerance};

const USAGE: &str = "\
Measures a crampet binary against the baseline in contracts/baseline/ (#291): reruns the
CLI cases (and, with --e2e, the soak) with it and diffs. See contracts/baseline/README.md.

  scripts/parity/compare.sh --cli target/debug/crampet
  scripts/parity/compare.sh --cli <crampet> --e2e --device-id <udid> [--runs 20]   # macOS only
  scripts/parity/compare.sh --cli <crampet> --out <dir>    # keep the outputs (default .build/parity/compare)

Exits 0 when nothing differs, 1 on a difference, 2 when it couldn't compare. Times compare within
a tolerance: a median is a difference only when it's slower than the baseline's by more than
20% and 1 s; faster is reported, not failed. Failed soak runs are allowed up to the baseline's
rate plus one, and each is listed.";

/// Couldn't compare: exit 2 with this message.
struct Fatal(String);

impl<T: ToString> From<T> for Fatal {
    fn from(message: T) -> Self {
        Self(message.to_string())
    }
}

#[derive(Debug, Default)]
struct Options {
    cli: Option<PathBuf>,
    e2e: bool,
    runs: Option<u64>,
    device: Option<String>,
    out: Option<PathBuf>,
}

fn main() -> ExitCode {
    match compare() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(1),
        Err(Fatal(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

fn options() -> Result<Option<Options>, Fatal> {
    let mut options = Options::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |what: &str| {
            args.next()
                .ok_or_else(|| Fatal(format!("{} needs {what}", arg.to_string_lossy())))
        };
        match arg.to_str() {
            Some("--cli") => options.cli = Some(value("a path")?.into()),
            Some("--e2e") => options.e2e = true,
            Some("--runs") => {
                let runs = value("a number")?;
                options.runs = Some(
                    runs.to_string_lossy()
                        .parse()
                        .map_err(|_| "--runs needs a number")?,
                );
            }
            Some("--device-id") => {
                options.device = Some(value("a udid")?.to_string_lossy().into_owned());
            }
            Some("--out") => options.out = Some(value("a folder")?.into()),
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(None);
            }
            _ => {
                return Err(Fatal(format!(
                    "unknown option '{}' (see --help)",
                    arg.to_string_lossy()
                )));
            }
        }
    }
    Ok(Some(options))
}

/// The binary `--cli` names, absolute, since each case runs in its own folder. On Windows a path
/// without `.exe` finds the one with it, so the README's command works there.
fn executable(cli: &Path) -> Result<PathBuf, Fatal> {
    let not = || Fatal(format!("--cli {} isn't an executable", cli.display()));
    let mut path = cli.to_owned();
    if !path.is_file() && !std::env::consts::EXE_SUFFIX.is_empty() {
        path.as_mut_os_string().push(std::env::consts::EXE_SUFFIX);
    }
    let metadata = std::fs::metadata(&path).map_err(|_| not())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(not());
        }
    }
    if !metadata.is_file() {
        return Err(not());
    }
    Ok(std::path::absolute(path)?)
}

/// Prints the `PASS`, `DIFF`, `NOTE` and `SKIP` lines and counts the differences.
#[derive(Debug, Default)]
struct Report {
    differences: usize,
}

impl Report {
    fn pass(line: &str) {
        println!("PASS  {line}");
    }

    fn diff(&mut self, line: &str) {
        println!("DIFF  {line}");
        self.differences += 1;
    }

    /// A check this host can't make: printed, so a skip is never a silent pass.
    fn skip(line: &str) {
        println!("SKIP  {line}");
    }

    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only a Mac has a baseline to compare a soak with")
    )]
    fn note(line: &str) {
        println!("NOTE  {line}");
    }

    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only a Mac has a baseline to compare a soak with")
    )]
    fn median(&mut self, what: &str, now: &str, baseline: &str, unit: Unit) {
        let unit_symbol = unit.symbol();
        match Median::compare(now, baseline, unit) {
            Median::Within => Self::pass(&format!(
                "{what}: median {now} {unit_symbol} (baseline {baseline} {unit_symbol})"
            )),
            Median::Faster => Self::note(&format!(
                "{what}: median {now} {unit_symbol}, faster than the baseline's {baseline} \
                 {unit_symbol}"
            )),
            Median::Slower => self.diff(&format!(
                "{what}: median {now} {unit_symbol}, slower than the baseline's {baseline} \
                 {unit_symbol} by more than {}%",
                tolerance::PERCENT
            )),
        }
    }
}

fn read(path: &Path) -> Result<String, Fatal> {
    std::fs::read_to_string(path).map_err(|error| Fatal(format!("{}: {error}", path.display())))
}

/// Writes `after` to `path`, and `diff_path` when it differs from `before`; true when the same.
fn same(before: &str, after: &str, before_path: &Path, path: &Path, diff_path: &Path) -> bool {
    match diff(
        &before_path.display().to_string(),
        before,
        &path.display().to_string(),
        after,
    ) {
        None => true,
        Some(text) => {
            let _ = std::fs::write(diff_path, text);
            false
        }
    }
}

fn compare() -> Result<usize, Fatal> {
    let Some(options) = options()? else {
        return Ok(0);
    };
    let cli = options
        .cli
        .as_deref()
        .ok_or("pass --cli <path to a crampet binary>")?;
    let cli = executable(cli)?;
    if options.e2e && options.device.is_none() {
        return Err("--e2e needs --device-id <udid>: a simulator no other session uses".into());
    }
    let layout = Layout::current()?;
    let baseline = layout.baseline();
    if !baseline.join("cli").is_dir() {
        return Err(format!("no baseline in {}", baseline.display()).into());
    }
    let out = options
        .out
        .clone()
        .unwrap_or_else(|| layout.root.join(".build/parity/compare"));
    let out = std::path::absolute(out)?;
    if out.exists() {
        std::fs::remove_dir_all(&out)?;
    }
    std::fs::create_dir_all(out.join("cli"))?;
    let mut report = Report::default();
    check_golden(&layout, &out, &mut report)?;
    check_cli(&layout, &cli, &out, &mut report)?;

    if options.e2e {
        soak(&layout, &cli, &options, &out, &mut report)?;
    }

    println!();
    if report.differences > 0 {
        println!(
            "{} difference(s); outputs in {}",
            report.differences,
            out.display()
        );
    } else {
        println!("no differences; outputs in {}", out.display());
    }
    Ok(report.differences)
}
/// Golden files: the tree still holds what the baseline was captured from. A difference here
/// means the baseline is stale (regenerate it), not that the binary is wrong.
fn check_golden(layout: &Layout, out: &Path, report: &mut Report) -> Result<(), Fatal> {
    let baseline = layout.baseline();
    let hashes = golden(layout)?;
    let golden_path = out.join("golden.tsv");
    std::fs::write(&golden_path, &hashes)?;
    let baseline_golden = baseline.join("golden.tsv");
    if same(
        &read(&baseline_golden)?,
        &hashes,
        &baseline_golden,
        &golden_path,
        &out.join("golden.diff"),
    ) {
        Report::pass(&format!(
            "golden files: {} unchanged",
            hashes.lines().count() - 1
        ));
    } else {
        report.diff(&format!(
            "golden files changed since the baseline (stale baseline?): {}",
            out.join("golden.diff").display()
        ));
    }
    Ok(())
}

/// The CLI: the same cases, and the same set of commands (a missing or extra subcommand shows as
/// a help case the baseline doesn't have).
fn check_cli(layout: &Layout, cli: &Path, out: &Path, report: &mut Report) -> Result<(), Fatal> {
    let baseline = layout.baseline();
    let cases_path = baseline.join("cli").join("cases.tsv");
    let cases = Case::parse_all(&read(&cases_path)?);
    let found = help_cases(cli)?;
    let lines = |cases: &mut dyn Iterator<Item = &Case>| {
        let mut lines: Vec<String> = cases.map(|case| format!("{}\n", case.line())).collect();
        lines.sort();
        lines.concat()
    };
    let expected = lines(
        &mut cases
            .iter()
            .filter(|case| case.name.starts_with("help") && !case.name.starts_with("help-via-")),
    );
    let actual = lines(&mut found.iter());
    let help_path = out.join("help-cases.tsv");
    // In the order the walk found them, as compare.sh leaves it.
    let walked: Vec<String> = found.iter().map(Case::line).collect();
    std::fs::write(&help_path, walked.join("\n") + "\n")?;
    if same(
        &expected,
        &actual,
        &cases_path,
        &help_path,
        &out.join("commands.diff"),
    ) {
        Report::pass(&format!("commands: the same {} help pages", found.len()));
    } else {
        report.diff(&format!(
            "commands differ: {}",
            out.join("commands.diff").display()
        ));
    }
    let mut failed = 0;
    let mut skipped = 0;
    for case in &cases {
        if let Some(reason) = case.host_dependency() {
            Report::skip(&format!("cli {}: {reason}", case.name));
            skipped += 1;
            continue;
        }
        let record = case.run(cli, layout)?;
        let path = out.join("cli").join(format!("{}.txt", case.name));
        std::fs::write(&path, &record)?;
        let baseline_case = baseline
            .join("cli")
            .join("cases")
            .join(format!("{}.txt", case.name));
        let before = std::fs::read_to_string(&baseline_case).unwrap_or_default();
        let diff_path = out.join("cli").join(format!("{}.diff", case.name));
        if !same(&before, &record, &baseline_case, &path, &diff_path) {
            report.diff(&format!("cli {}: {}", case.name, diff_path.display()));
            failed += 1;
        }
    }
    if failed == 0 {
        let compared = cases.len() - skipped;
        if skipped == 0 {
            Report::pass(&format!("cli: {compared} cases identical"));
        } else {
            Report::pass(&format!(
                "cli: {compared} cases identical, {skipped} skipped on this host"
            ));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn soak(
    _layout: &Layout,
    _cli: &Path,
    _options: &Options,
    _out: &Path,
    _report: &mut Report,
) -> Result<(), Fatal> {
    Err("--e2e needs macOS: the soak runs on an iOS simulator".into())
}

/// The run path: the soak against the baseline's, within the tolerances.
#[cfg(target_os = "macos")]
fn soak(
    layout: &Layout,
    cli: &Path,
    options: &Options,
    out: &Path,
    report: &mut Report,
) -> Result<(), Fatal> {
    let base = layout.baseline().join("run");
    if !base.join("summary.tsv").is_file() {
        return Err("the baseline has no run path".into());
    }
    let base_summary = read(&base.join("summary.tsv"))?;
    let runs = options.runs.unwrap_or_else(|| count("runs", &base_summary));
    let device = options.device.as_deref().unwrap_or_default();
    println!("running the soak ({runs} runs on {device})…");
    let log = out.join("soak.log");
    let work = out.join("run-work");
    let run_out = out.join("run");
    if let Err(message) =
        crampet_parity::run::capture(layout, cli, runs, device, &work, &run_out, &log)
    {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&log)
        {
            let _ = writeln!(file, "error: {message}");
        }
        return Err(format!("the soak didn't complete; see {}", log.display()).into());
    }
    let now = read(&run_out.join("summary.tsv"))?;
    let (now_runs, now_passed) = (count("runs", &now), count("passed", &now));
    let (base_runs, base_passed) = (count("runs", &base_summary), count("passed", &base_summary));
    // Failed runs: no more than the baseline's rate over as many runs, plus one. Each is listed
    // for a human to read.
    let allowed = tolerance::allowed_failures(now_runs, base_passed, base_runs);
    let line = format!(
        "soak: {now_passed}/{now_runs} runs passed (baseline {base_passed}/{base_runs}, up to \
         {allowed} failed allowed)"
    );
    if now_runs.saturating_sub(now_passed) <= allowed {
        Report::pass(&line);
    } else {
        report.diff(&format!("{line}: {}", run_out.join("soak.tsv").display()));
    }
    for row in read(&run_out.join("soak.tsv"))?.lines() {
        let mut cells = row.split('\t');
        let (run, code) = (
            cells.next().unwrap_or_default(),
            cells.next().unwrap_or("0"),
        );
        if code.trim().parse::<i64>().unwrap_or(0) != 0 {
            Report::note(&format!(
                "soak: run {run} exited {code}: {}",
                work.join("soak").join(format!("run-{run}.log")).display()
            ));
        }
    }
    let same_shape = value("same_shape", &now);
    if same_shape == value("passed", &now) {
        Report::pass("soak: every passed run wrote the same shape");
    } else {
        report.diff(&format!(
            "soak: only {same_shape}/{now_passed} passed runs wrote the first one's shape: {}",
            work.join("shape-*.txt").display()
        ));
    }
    soak_outputs(&base, &run_out, &now, &base_summary, report)
}

/// The shape, the report and the medians of a soak against the baseline's.
#[cfg(target_os = "macos")]
fn soak_outputs(
    base: &Path,
    run_out: &Path,
    now: &str,
    base_summary: &str,
    report: &mut Report,
) -> Result<(), Fatal> {
    for file in ["shape", "report"] {
        let before_path = base.join(format!("{file}.txt"));
        let after_path = run_out.join(format!("{file}.txt"));
        let diff_path = run_out.join(format!("{file}.diff"));
        if same(
            &read(&before_path)?,
            &read(&after_path)?,
            &before_path,
            &after_path,
            &diff_path,
        ) {
            Report::pass(&format!("run {file} identical"));
        } else {
            report.diff(&format!("run {file}: {}", diff_path.display()));
        }
    }
    report.median(
        "run wall time",
        &value("wall_s_median", now),
        &value("wall_s_median", base_summary),
        Unit::Seconds,
    );
    let base_flows = read(&base.join("flows.tsv"))?;
    let now_flows = read(&run_out.join("flows.tsv"))?;
    let ids = |text: &str| -> Vec<String> {
        text.lines()
            .map(|line| line.split('\t').next().unwrap_or_default().to_owned())
            .collect()
    };
    if ids(&base_flows) != ids(&now_flows) {
        report.diff(&format!(
            "the flows that ran differ: {}",
            run_out.join("flows.tsv").display()
        ));
    }
    let median = |text: &str, flow: &str| {
        text.lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .find(|cells| cells.first() == Some(&flow))
            .and_then(|cells| cells.get(3).map(|cell| (*cell).to_owned()))
    };
    for flow in ids(&now_flows).iter().filter(|flow| *flow != "flow") {
        if let (Some(now), Some(before)) = (median(&now_flows, flow), median(&base_flows, flow))
            && !before.is_empty()
        {
            report.median(&format!("flow {flow}"), &now, &before, Unit::Milliseconds);
        }
    }
    Ok(())
}

/// A `summary.tsv` value, as compare.sh's awk reads it.
#[cfg(target_os = "macos")]
fn value(key: &str, text: &str) -> String {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(k, _)| *k == key)
        .map_or_default(|(_, v)| v.split('\t').next().unwrap_or_default().to_owned())
}

#[cfg(target_os = "macos")]
fn count(key: &str, text: &str) -> u64 {
    value(key, text).parse().unwrap_or(0)
}
