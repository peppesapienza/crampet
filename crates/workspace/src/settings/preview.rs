use std::path::{Path, PathBuf};

use async_trait::async_trait;
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::{Account, AgentVariable, ClaudeExecutable, Login, VariableSource};
use crampet_primitives::CrampetError;
use crampet_projects::Project;
use crampet_projects::config::{AgentProgram, AgentRole, ServicesChange};

use super::{AgentAccess, ProjectConfiguring};

/// An `AgentAccess` for previews: signed in with a Claude account in `~/.claude`, one variable
/// set, every action a no-op.
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviewAgentAccess;

#[async_trait]
impl AgentAccess for PreviewAgentAccess {
    async fn agent_sign_in(
        &self,
        _previous: Option<&AgentSignIn>,
        _refreshing_shell: bool,
    ) -> AgentSignIn {
        AgentSignIn {
            claude_path: None,
            claude: Ok(ClaudeExecutable {
                executable: PathBuf::from("/Users/me/.local/bin/claude"),
                version: Some("2.1.289".to_owned()),
            }),
            config_directory: None,
            has_stored_key: false,
            api_key: None,
            cloud_provider: None,
            signing_variable: None,
            login: Login::SignedIn(Account {
                email: Some("you@example.com".to_owned()),
                plan: Some("Claude Max".to_owned()),
            }),
            variables: vec![AgentVariable {
                name: "AWS_PROFILE".to_owned(),
                value: Some("crampet-dev".to_owned()),
                is_secret: false,
                source: VariableSource::LoginShell,
            }],
            keychain_problem: None,
        }
    }

    async fn save_api_key(&self, _key: &str) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn remove_api_key(&self) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn set_claude_path(&self, _path: Option<&Path>) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn set_claude_config_directory(
        &self,
        _directory: Option<&Path>,
    ) -> Result<(), CrampetError> {
        Ok(())
    }

    fn isolated_claude_config_directory(&self) -> Option<PathBuf> {
        Some(PathBuf::from(
            "/Users/me/Library/Application Support/Crampet/claude",
        ))
    }

    async fn set_agent_variable(
        &self,
        _name: &str,
        _value: &str,
        _is_secret: bool,
    ) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn remove_agent_variable(&self, _name: &str) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn claude_login_command(&self) -> Result<String, CrampetError> {
        Ok("'/Users/me/.local/bin/claude' auth login".to_owned())
    }

    async fn sign_in_with_claude(&self) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn sign_out_of_claude(&self) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn test_agent_sign_in(&self) -> Result<(), CrampetError> {
        Ok(())
    }
}

#[async_trait]
impl ProjectConfiguring for PreviewAgentAccess {
    async fn set_agent(
        &self,
        _role: AgentRole,
        _program: Option<AgentProgram>,
        _model: Option<&str>,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        Ok(project.clone())
    }

    async fn set_services(
        &self,
        change: &ServicesChange,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        let config = project.config.with_services(change)?;
        Ok(Project::new(project.root.clone(), config))
    }
}
