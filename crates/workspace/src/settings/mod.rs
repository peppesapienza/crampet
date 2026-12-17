//! `Workspace/Settings`: how agents authenticate, and which agent each role uses.

mod preview;
mod sign_in;
mod simulator;

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use crampet_engine::sign_in::AgentSignIn;
use crampet_primitives::CrampetError;
use crampet_projects::Project;
use crampet_projects::config::{AgentProgram, AgentRole, ServicesChange};

pub use preview::PreviewAgentAccess;
pub use sign_in::{AgentSignInModel, SignInCancel, TestOutcome};
pub use simulator::{SimulatorSetting, SimulatorSettingModel};

/// How agents authenticate, as the Agents screen drives it (ADR-0017): Engine's methods of the
/// same names.
#[async_trait]
pub trait AgentAccess: Send + Sync + std::fmt::Debug {
    async fn agent_sign_in(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn;
    async fn save_api_key(&self, key: &str) -> Result<(), CrampetError>;
    async fn remove_api_key(&self) -> Result<(), CrampetError>;
    async fn set_claude_path(&self, path: Option<&Path>) -> Result<(), CrampetError>;
    async fn set_claude_config_directory(
        &self,
        directory: Option<&Path>,
    ) -> Result<(), CrampetError>;
    /// The directory to suggest for keeping the user's own setup out of the agents; `None` where
    /// the machine has no data directory.
    fn isolated_claude_config_directory(&self) -> Option<PathBuf>;
    async fn set_agent_variable(
        &self,
        name: &str,
        value: &str,
        is_secret: bool,
    ) -> Result<(), CrampetError>;
    async fn remove_agent_variable(&self, name: &str) -> Result<(), CrampetError>;
    async fn claude_login_command(&self) -> Result<String, CrampetError>;
    async fn sign_in_with_claude(&self) -> Result<(), CrampetError>;
    async fn sign_out_of_claude(&self) -> Result<(), CrampetError>;
    async fn test_agent_sign_in(&self) -> Result<(), CrampetError>;
}

/// What the app changes in a project's `crampet.yaml`.
#[async_trait]
pub trait ProjectConfiguring: Send + Sync + std::fmt::Debug {
    /// `Engine::set_agent` (#308): returns the project with the new config.
    async fn set_agent(
        &self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
        project: &Project,
    ) -> Result<Project, CrampetError>;

    /// `Engine::set_services` (D84): returns the project with the new config.
    async fn set_services(
        &self,
        change: &ServicesChange,
        project: &Project,
    ) -> Result<Project, CrampetError>;
}
