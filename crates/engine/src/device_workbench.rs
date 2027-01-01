//! A device session without an agent
//! (docs/08-interfaces.md §4, `crampet device`). The same preparation as a run, then the device
//! tools an agent gets, called from outside. `crampet mcp` (#60) serves these same tools over MCP.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crampet_agent_tools::{
    AgentTool, DeviceTools, DeviceToolsOptions, LifecycleRelauncher, SecretScope, ToolImage,
};
use crampet_device::{DeviceId, DeviceInfo, DeviceLocale, DeviceSession};
use crampet_persistence::SessionStore;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction, SessionId};
use crampet_projects::{Project, SecretProvider};
use crampet_secrets::ProjectSecrets;

use crate::Engine;
use crate::contexts::device_spec;
use crate::device_preparation::Preparation;
use crate::kept_drivers::ReusableDriver;
use crate::request::KeepsDriver;

/// What `Engine::open_device` asks for: which simulator, in which locale, with which secrets, and
/// how the app starts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceRequest {
    /// A simulator to use, by id, instead of the model `crampet.yaml` pins.
    pub device: Option<DeviceId>,
    /// `None` for `crampet.yaml`'s (D29).
    pub locale: Option<DeviceLocale>,
    /// An environment `crampet.yaml` declares: where `fill_secret` finds its secrets (D40).
    pub environment: Option<String>,
    /// Passed to the app on every launch, such as the fixture's `-crampetSkipLogin`.
    pub launch_arguments: Vec<String>,
    /// `InProcess` isn't offered: nothing would use the driver again.
    pub keeps_driver: KeepsDriver,
}

/// What a device tool returned, as the agent would see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceToolResult {
    pub text: String,
    /// Where the picture the tool returned was saved, if it returned one.
    pub image: Option<PathBuf>,
    pub is_error: bool,
}

/// A tool an agent can call, as `crampet device` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorkbenchTool {
    pub name: String,
    pub description: String,
    /// JSON Schema of its arguments.
    pub input_schema: String,
}

/// The device tools of docs/06-agents.md §2 on a live device, called by name from outside an
/// agent: the tool layer is the one an agent gets (guards, redaction and refs included), so what
/// a call returns is what an agent would have seen. Refs live in the session, so they hold from
/// one call to the next for as long as it is open.
pub struct DeviceWorkbench {
    pub device: DeviceInfo,
    pub app_id: String,
    pub driver_log: PathBuf,
    /// Where pictures from `screenshot` are saved.
    pub folder: PathBuf,
    pub tools: Vec<WorkbenchTool>,
    by_name: HashMap<String, AgentTool>,
    scope: SecretScope,
    driver: ReusableDriver,
    pictures: Mutex<u32>,
    /// Calls that didn't return: under way, or dropped halfway.
    unfinished: AtomicUsize,
}

impl fmt::Debug for DeviceWorkbench {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceWorkbench")
            .field("device", &self.device.id)
            .field("app_id", &self.app_id)
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

impl DeviceWorkbench {
    fn new(
        device: DeviceInfo,
        app_id: String,
        driver: ReusableDriver,
        driver_log: PathBuf,
        folder: PathBuf,
        tools: Vec<AgentTool>,
        scope: SecretScope,
    ) -> Self {
        Self {
            device,
            app_id,
            driver_log,
            folder,
            tools: tools
                .iter()
                .map(|tool| WorkbenchTool {
                    name: tool.name.clone(),
                    description: tool.description.clone(),
                    input_schema: tool.input_schema_text(),
                })
                .collect(),
            by_name: tools
                .into_iter()
                .map(|tool| (tool.name.clone(), tool))
                .collect(),
            scope,
            driver,
            pictures: Mutex::new(0),
            unfinished: AtomicUsize::new(0),
        }
    }

    /// Calls the tool `name` with `arguments`, a JSON object as text (empty for none). A refusal
    /// (a stale ref, an element that isn't there) is an error result, as it is for an agent.
    /// `INVALID_ARGS` for an unknown tool or arguments that aren't a JSON object;
    /// `STORAGE_FAILED` when a picture can't be saved.
    pub async fn call(
        &self,
        name: &str,
        arguments: &str,
    ) -> Result<DeviceToolResult, CrampetError> {
        let Some(tool) = self.by_name.get(name) else {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("There is no tool `{name}`"),
            )
            .with_hint(format!("The tools are {}", self.names())));
        };
        self.unfinished.fetch_add(1, Ordering::SeqCst);
        let output = tool.call_text(arguments).await;
        self.unfinished.fetch_sub(1, Ordering::SeqCst);
        let output = output?;
        // As `AgentToolServer` does (boundary 7): the tools don't redact, and the scope is read
        // after the call because `fill_secret` adds to it while it runs.
        let image = output
            .image
            .as_ref()
            .map(|image| self.save(image))
            .transpose()?;
        Ok(DeviceToolResult {
            text: self.scope.redaction().redacting(&output.text),
            image,
            is_error: output.is_error,
        })
    }

    /// Stops the driver, or leaves it to the background service that started it, unless a call was
    /// dropped halfway: the driver may still be at it. The simulator stays booted, as after a run.
    pub async fn stop(&self) {
        match &self.driver.lease {
            Some(lease) if self.unfinished.load(Ordering::SeqCst) == 0 => lease.release(true).await,
            _ => self.driver.running.stop().await,
        }
    }

    fn names(&self) -> String {
        self.tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn save(&self, image: &ToolImage) -> Result<PathBuf, CrampetError> {
        let number = {
            let mut pictures = self.pictures.lock().unwrap_or_else(PoisonError::into_inner);
            *pictures += 1;
            *pictures
        };
        let extension = match image.mime_type.as_str() {
            "image/jpeg" => "jpg",
            "image/png" => "png",
            _ => "bin",
        };
        let file = self
            .folder
            .join(format!("screenshot-{number:03}.{extension}"));
        fs::create_dir_all(&self.folder)
            .and_then(|()| fs::write(&file, &image.data))
            .map_err(|error| {
                CrampetError::new(
                    Code::StorageFailed,
                    format!("Couldn't save the screenshot to {}", file.display()),
                )
                .with_hint(error.to_string())
            })?;
        Ok(file)
    }
}

impl Engine {
    /// Prepares a device the way a run does (boots the simulator, builds and installs the app,
    /// starts the driver), launches the app and returns the device tools on it. The caller stops
    /// it with `DeviceWorkbench::stop`.
    ///
    /// Fails with `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid one, or the
    /// environment's file isn't dotenv; `INVALID_ARGS` for an environment the project doesn't
    /// declare; `UNSUPPORTED` for a platform Crampet can't run yet; `BUILD_FAILED`,
    /// `TOOLCHAIN_MISSING`, `DEVICE_NOT_FOUND`, `DRIVER_START_FAILED` and `APP_NOT_RUNNING` when
    /// the build, the simulator, the driver or the app's launch fails.
    #[expect(clippy::too_many_lines, reason = "one step after another, in order")]
    pub async fn open_device(
        &self,
        project: &Project,
        request: DeviceRequest,
    ) -> Result<DeviceWorkbench, CrampetError> {
        let project = &Self::reload(project)?;
        let Some(platform) = project.config.targets.platforms().first().copied() else {
            return Err(CrampetError::new(
                Code::ConfigInvalid,
                "crampet.yaml has no target to run",
            ));
        };
        let target = project.config.targets.target(platform)?;
        let app_id = target.app_id().to_owned();
        let adapters = self.adapters().on(platform)?.clone();
        let spec = device_spec(
            request.device.as_ref(),
            request.locale.as_ref(),
            &project.config.device,
        )?;
        let file = request
            .environment
            .as_deref()
            .map(|name| Self::environment_file(name, project))
            .transpose()?;
        let provider = ProjectSecrets::reading(file, self.environment());
        // Read once: what the driver's log hides is what `fill_secret` may type (D43).
        let secrets: BTreeMap<String, String> = provider
            .values()?
            .into_iter()
            .map(|(name, value)| (name, value.into_exposed()))
            .collect();
        let redaction = SecretRedaction::new(&secrets);

        let folder =
            SessionStore::new(&self.configuration().store).folder(&SessionId::new(), project.id());
        let artifacts = folder.artifacts();
        let log = artifacts.join("driver.log");
        create_folder(&artifacts)?;

        let prepared = self
            .prepare_device(
                Preparation {
                    project,
                    platform,
                    spec: &spec,
                    driver_log: &log,
                    redaction: &redaction,
                    keeper: None,
                    background: self.background_for(request.keeps_driver),
                    clears_state_of: None,
                },
                || Ok(()),
                || Ok(()),
                |_| {},
            )
            .await?;
        let driver = Arc::clone(&prepared.driver.running);
        let opened = async {
            adapters
                .devices
                .launch(
                    &app_id,
                    &prepared.info.id,
                    &request.launch_arguments,
                    &HashMap::new(),
                )
                .await?;
            let session = Arc::new(DeviceSession::with_timing(
                app_id.clone(),
                driver.ui(),
                self.adapters().timing,
            ));
            // A launch returns before the driver sees the app.
            session
                .wait_until_foreground(Duration::from_secs(15))
                .await?;
            let relauncher = LifecycleRelauncher::new(
                Arc::clone(&adapters.devices),
                prepared.info.id.clone(),
                app_id.clone(),
                prepared.build.artifact.clone(),
                request.launch_arguments.clone(),
                HashMap::new(),
            );
            let scope = SecretScope::default();
            let secrets: Arc<dyn SecretProvider> = Arc::new(provider);
            // No dangerous labels: a person types these calls, which is the confirmation they
            // ask for.
            let tools = DeviceTools::with_options(
                session,
                DeviceToolsOptions {
                    relauncher: Some(Arc::new(relauncher)),
                    secrets: Some(secrets),
                    scope: scope.clone(),
                    ..DeviceToolsOptions::default()
                },
            )
            .tools()?;
            Ok::<_, CrampetError>((tools, scope))
        }
        .await;
        match opened {
            Ok((tools, scope)) => Ok(DeviceWorkbench::new(
                prepared.info,
                app_id,
                prepared.driver,
                log,
                folder.path,
                tools,
                scope,
            )),
            Err(error) => {
                // Cleanup outlives a cancel, as in a run's.
                let stopping = Arc::clone(&driver);
                let _ = tokio::spawn(async move { stopping.stop().await }).await;
                Err(error)
            }
        }
    }
}

fn create_folder(folder: &Path) -> Result<(), CrampetError> {
    fs::create_dir_all(folder).map_err(|error| {
        CrampetError::new(
            Code::StorageFailed,
            format!("Couldn't create {}", folder.display()),
        )
        .with_hint(error.to_string())
    })
}
