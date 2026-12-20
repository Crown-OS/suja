//! Suja's own connection to the computer-use daemon. A paused task waits here until the user
//! gives the workspace back; a stop ends it with `DesktopError::Stopped`.

use std::fs::File;
use std::io::{Read as _, Seek as _};
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::time::Duration;

use crownos_computer_use_protocol::computer_use as proto;
use crownos_computer_use_protocol::{ActOutcome, PauseState, WindowInfo, error_code};
use crownos_ipc::MethodMsg;
use crownos_ipc::adapter::tokio::AsyncClient;
use crownos_ui_elements::{Action, Snapshot};
use rustix::fs::{MemfdFlags, memfd_create};
use tokio::sync::Mutex;

use crate::error::DesktopError;

const PAUSE_POLL: Duration = Duration::from_secs(1);

pub struct ComputerUse {
    client: Mutex<Option<AsyncClient>>,
    agent: String,
    agent_pid: u32,
    /// The daemon's socket directory; `None` is `$XDG_RUNTIME_DIR/crownos`.
    socket_dir: Option<PathBuf>,
}

impl ComputerUse {
    /// Connects at the first request, as the agent `agent` of this process.
    pub fn new(agent: impl Into<String>) -> Self {
        Self {
            client: Mutex::new(None),
            agent: agent.into(),
            agent_pid: std::process::id(),
            socket_dir: None,
        }
    }

    /// A connection to the daemon whose socket is in `socket_dir`.
    pub fn in_socket_dir(agent: impl Into<String>, socket_dir: impl Into<PathBuf>) -> Self {
        Self {
            socket_dir: Some(socket_dir.into()),
            ..Self::new(agent)
        }
    }

    async fn send<M: MethodMsg>(
        &self,
        args: &M::Args,
        fds: Vec<OwnedFd>,
    ) -> Result<M::Reply, crownos_ipc::Error> {
        let mut client = self.client.lock().await;
        let connected = match client.take() {
            Some(open) if !open.client().is_closed() => client.insert(open),
            _ => client.insert(self.introduce().await?),
        };
        connected.call::<M>(args, fds).await
    }

    async fn introduce(&self) -> Result<AsyncClient, crownos_ipc::Error> {
        let mut client = match &self.socket_dir {
            Some(dir) => AsyncClient::connect_in(dir, proto::SERVICE)?,
            None => AsyncClient::connect(proto::SERVICE)?,
        };
        client
            .call::<proto::hello>(
                &proto::hello {
                    agent: self.agent.clone(),
                    color: 0,
                    agent_pid: self.agent_pid,
                },
                Vec::new(),
            )
            .await?;
        Ok(client)
    }

    /// Sends the request again after a pause; the daemon does nothing with a held request.
    async fn request<M: MethodMsg>(
        &self,
        args: &M::Args,
        fds: &[OwnedFd],
    ) -> Result<M::Reply, DesktopError> {
        loop {
            let copies = fds
                .iter()
                .map(OwnedFd::try_clone)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| DesktopError::Unavailable(error.to_string()))?;
            match self.send::<M>(args, copies).await {
                Err(crownos_ipc::Error::Remote(remote)) if remote.code == error_code::PAUSED => {
                    self.wait_while_paused().await?;
                }
                Err(crownos_ipc::Error::Remote(remote)) if remote.code == error_code::STOPPED => {
                    return Err(DesktopError::Stopped);
                }
                reply => return Ok(reply?),
            }
        }
    }

    async fn wait_while_paused(&self) -> Result<(), DesktopError> {
        tracing::info!("the user took over; waiting until they hand the workspace back");
        loop {
            tokio::time::sleep(PAUSE_POLL).await;
            let state = self
                .send::<proto::pause_state>(
                    &proto::pause_state {
                        agent_pid: self.agent_pid,
                    },
                    Vec::new(),
                )
                .await?;
            match state {
                PauseState::Paused => {}
                PauseState::Running => return Ok(()),
                PauseState::Stopped => return Err(DesktopError::Stopped),
            }
        }
    }

    async fn act_request<M: MethodMsg<Reply = ActOutcome>>(
        &self,
        args: &M::Args,
    ) -> Result<ActOutcome, DesktopError> {
        loop {
            match self.request::<M>(args, &[]).await? {
                ActOutcome::Paused => self.wait_while_paused().await?,
                ActOutcome::Stopped(_) => return Err(DesktopError::Stopped),
                outcome => return Ok(outcome),
            }
        }
    }

    pub async fn begin_task(&self, title: &str) -> Result<String, DesktopError> {
        self.request::<proto::begin_task>(
            &proto::begin_task {
                title: title.to_owned(),
            },
            &[],
        )
        .await
    }

    pub async fn end_task(&self) -> Result<(), DesktopError> {
        self.request::<proto::end_task>(&proto::end_task {}, &[])
            .await
    }

    /// The daemon refuses reads on a stopped connection until another begin_task.
    pub(crate) async fn disconnect_after_stop(&self) {
        self.client.lock().await.take();
    }

    pub async fn list_windows(&self) -> Result<Vec<WindowInfo>, DesktopError> {
        self.request::<proto::list_windows>(&proto::list_windows {}, &[])
            .await
    }

    pub async fn snapshot(&self, window: &str) -> Result<Snapshot, DesktopError> {
        self.request::<proto::snapshot>(
            &proto::snapshot {
                window: window.to_owned(),
                interactive_only: false,
            },
            &[],
        )
        .await
    }

    pub async fn act(&self, reference: &str, action: Action) -> Result<ActOutcome, DesktopError> {
        self.act_request::<proto::act>(&proto::act {
            reference: reference.to_owned(),
            action,
        })
        .await
    }

    pub async fn type_secret(
        &self,
        reference: &str,
        name: &str,
    ) -> Result<ActOutcome, DesktopError> {
        self.act_request::<proto::type_secret>(&proto::type_secret {
            reference: reference.to_owned(),
            name: name.to_owned(),
        })
        .await
    }

    pub async fn make_hidden(&self, window: &str) -> Result<(), DesktopError> {
        self.request::<proto::make_hidden>(
            &proto::make_hidden {
                window: window.to_owned(),
            },
            &[],
        )
        .await
    }

    pub async fn make_visible(&self, window: &str) -> Result<(), DesktopError> {
        self.request::<proto::make_visible>(
            &proto::make_visible {
                window: window.to_owned(),
            },
            &[],
        )
        .await
    }

    pub async fn focus(&self, window: &str) -> Result<(), DesktopError> {
        self.request::<proto::focus>(
            &proto::focus {
                window: window.to_owned(),
            },
            &[],
        )
        .await
    }

    /// Starts a program on the user's screen and gives its process id.
    pub async fn launch(&self, command: Vec<String>) -> Result<u32, DesktopError> {
        self.request::<proto::launch>(
            &proto::launch {
                command,
                headless: false,
            },
            &[],
        )
        .await
    }

    pub async fn open_url(&self, url: &str) -> Result<WindowInfo, DesktopError> {
        self.request::<proto::open_url>(
            &proto::open_url {
                url: url.to_owned(),
            },
            &[],
        )
        .await
    }

    /// The window as PNG bytes.
    pub async fn screenshot(&self, window: &str) -> Result<Vec<u8>, DesktopError> {
        let io_error = |error: std::io::Error| DesktopError::Unavailable(error.to_string());
        let sink = memfd_create("suja-screenshot", MemfdFlags::CLOEXEC)
            .map_err(|errno| io_error(errno.into()))?;
        let mut file = File::from(sink.try_clone().map_err(io_error)?);
        let info = self
            .request::<proto::screenshot>(
                &proto::screenshot {
                    window: window.to_owned(),
                },
                &[sink],
            )
            .await?;
        let mut png = Vec::with_capacity(usize::try_from(info.png_bytes).unwrap_or_default());
        file.rewind().map_err(io_error)?;
        file.read_to_end(&mut png).map_err(io_error)?;
        Ok(png)
    }
}
