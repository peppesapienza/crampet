//! `DoctorModel.swift`.

use std::collections::HashMap;
use std::sync::Arc;

use crampet_engine::DoctorReport;
use crampet_engine::doctor::{Check, Item};

use super::{DoctorChecks, Doctoring};

/// The doctor panel's state. A check builds the driver if it isn't built and sends Claude one
/// request, so it takes seconds; the checks show as they finish.
#[derive(Debug)]
pub struct DoctorModel {
    /// The report once every check is in.
    report: Option<DoctorReport>,
    is_checking: bool,
    /// The checks that have finished, by item, in a run or after it.
    finished: HashMap<Item, Check>,
    host: Arc<dyn Doctoring>,
}

impl DoctorModel {
    pub fn new(doctor: Arc<dyn Doctoring>) -> Self {
        Self {
            report: None,
            is_checking: false,
            finished: HashMap::new(),
            host: doctor,
        }
    }

    pub fn report(&self) -> Option<&DoctorReport> {
        self.report.as_ref()
    }

    pub fn is_checking(&self) -> bool {
        self.is_checking
    }

    pub fn finished(&self) -> &HashMap<Item, Check> {
        &self.finished
    }

    /// Checks unless a report is there or a check is running: the window runs it each time it
    /// appears.
    pub async fn check_if_needed(&mut self) {
        if self.report.is_none() && !self.is_checking {
            self.recheck().await;
        }
    }

    /// Checks again. Dropping it leaves no report: a stopped check (the window closed) says
    /// nothing about this machine.
    pub async fn recheck(&mut self) {
        let mut checks = self.start();
        while let Some(check) = checks.next().await {
            self.record(check);
        }
        self.complete();
    }

    /// `recheck`'s start, for a view that shows the checks as they finish.
    pub fn start(&mut self) -> DoctorChecks {
        self.is_checking = true;
        self.report = None;
        self.finished.clear();
        self.host.doctor()
    }

    pub fn record(&mut self, check: Check) {
        self.finished.insert(check.item, check);
    }

    pub fn complete(&mut self) {
        self.is_checking = false;
        self.report = Some(DoctorReport::unordered(self.finished.values().cloned()));
    }
}
