//! The simulator suites, in one binary: each one more is another link.

#![cfg(target_os = "macos")]

mod authoring;
mod build;
mod evals;
mod fixture;
mod heal;
mod heal_evals;
mod kept_driver;
mod promotion;
mod variant;
