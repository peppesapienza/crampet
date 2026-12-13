use std::time::Instant;

use crampet_primitives::{CrampetError, Platform};
use crampet_projects::{Build, Project};

use crate::{Engine, elapsed_ms};

impl Engine {
    /// Builds the app `project` names for `platform` from the checkout's sources: the platform's
    /// incremental build (D47) unless `force`, which builds from clean. Fails with `INVALID_ARGS`
    /// when the checkout's folder no longer holds `.crampet`, `UNSUPPORTED` when `crampet.yaml`
    /// has no target for `platform`, `BUILD_FAILED` with the build log's path in the hint, and
    /// `TOOLCHAIN_MISSING` without the platform's tools.
    pub async fn build(
        &self,
        project: &Project,
        platform: Platform,
        force: bool,
    ) -> Result<Build, CrampetError> {
        let project = &Self::reload(project)?;
        let target = project.config.targets.target(platform)?;
        let adapters = self.adapters().on(platform)?;
        tracing::info!(platform = ?platform, force, "build started");
        let started = Instant::now();
        let build = adapters
            .builds
            .build(&target, project.id(), &project.root, force)
            .await?;
        tracing::info!(
            platform = ?platform,
            fingerprint = %build.fingerprint,
            elapsed_ms = elapsed_ms(started),
            "build finished"
        );
        Ok(build)
    }
}
