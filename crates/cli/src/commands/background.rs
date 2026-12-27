//! `crampet background`: the service that keeps the simulator ready between commands (ADR-0020).

use crampet_engine::{BackgroundStatus, Engine};
use crampet_primitives::CrampetError;

use super::engine;
use crate::interrupt::Interrupt;
use crate::spec::Spec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundCommand {
    Status,
    On,
    Off,
    Stop,
    Serve,
}

impl BackgroundCommand {
    pub fn new(spec: &Spec) -> Self {
        match spec.name {
            "on" => Self::On,
            "off" => Self::Off,
            "stop" => Self::Stop,
            "serve" => Self::Serve,
            _ => Self::Status,
        }
    }

    pub async fn execute(self, interrupt: Interrupt) -> Result<u8, CrampetError> {
        let engine = engine()?;
        match self {
            Self::Status => {
                let is_on = engine.keeps_simulator_ready()?;
                for line in status_lines(is_on, engine.background_status().await.as_ref()) {
                    println!("{line}");
                }
            }
            Self::On => {
                engine.set_keeps_simulator_ready(true)?;
                println!("On: the simulator stays ready after a run, for the next one.");
            }
            Self::Off => {
                engine.set_keeps_simulator_ready(false)?;
                engine.stop_background().await;
                println!("Off: each run starts from scratch, in the app too.");
            }
            Self::Stop => println!("{}", stopped(engine.stop_background().await.as_ref())),
            Self::Serve => {
                let mut ended = interrupt.or_terminated();
                engine.serve_background(ended.pressed()).await?;
            }
        }
        Ok(0)
    }
}

pub fn status_lines(is_on: bool, status: Option<&BackgroundStatus>) -> Vec<String> {
    let mut lines = vec![if is_on {
        "On: the simulator stays ready after a run, for the next one.".to_owned()
    } else {
        "Off: each run starts from scratch. `crampet background on` turns it on.".to_owned()
    }];
    let Some(status) = status else {
        lines.push("Not running.".to_owned());
        return lines;
    };
    lines.push(format!("Running (process {}).", status.pid));
    if status.in_use > 0 {
        lines.push(format!("  Simulators in use: {}", status.in_use));
    }
    for kept in &status.kept {
        let minutes = kept.stops_in.as_secs().div_ceil(60);
        lines.push(format!(
            "  Ready: simulator {}, for {minutes} more min",
            kept.device
        ));
    }
    lines
}

fn stopped(status: Option<&BackgroundStatus>) -> &'static str {
    match status {
        None => "Not running.",
        Some(status) if status.in_use > 0 => "It stops once the run in progress ends.",
        Some(_) => "Stopped.",
    }
}

/// Once per service: the command that started it says that something stays behind. On stderr, as it
/// isn't the command's result.
pub(super) async fn say_if_started(engine: &Engine) {
    if engine.started_background()
        && let Some(status) = engine.background_status().await
        && !status.kept.is_empty()
    {
        eprintln!(
            "The simulator stays ready for 10 minutes, so the next run starts faster. \
             `crampet background` says more."
        );
    }
}
