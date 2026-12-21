use crownos_computer_use_protocol::STOPPED_MESSAGE;

#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("{STOPPED_MESSAGE}")]
    Stopped,
    #[error(
        "The user resumed. The held step was discarded. Check the current window before continuing."
    )]
    Interrupted,
    #[error("crownos-computer-use is not available: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Daemon(String),
    #[error("the vision model failed: {0}")]
    Vision(String),
}

impl From<crownos_ipc::Error> for DesktopError {
    fn from(error: crownos_ipc::Error) -> Self {
        match error {
            crownos_ipc::Error::Remote(remote) => Self::Daemon(remote.message),
            other => Self::Unavailable(other.to_string()),
        }
    }
}
