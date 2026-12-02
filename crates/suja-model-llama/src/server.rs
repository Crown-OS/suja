//! The llama-server process of the local model. sujad starts it, waits until it has loaded
//! the model, and stops it when the backend drops or sujad stops.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio::time::{Instant, sleep, timeout_at};

use crate::backend::LlamaBackendOptions;
use crate::error::LlmError;

/// The server of the `llama-cpp` package.
const PROGRAM: &str = "llama-server";
/// Under the runtime directory of the user.
const SOCKET_DIRECTORY: &str = "suja";
/// A local base model and a local expert can run at the same time, so each server gets a
/// socket of its own.
static NEXT_SERVER: AtomicU64 = AtomicU64::new(0);
/// A large model on the CPU loads slowly from a cold disk.
const START_TIMEOUT: Duration = Duration::from_secs(300);
const HEALTH_INTERVAL: Duration = Duration::from_millis(250);
/// llama-server answers `GET /health` with 200 when the model is loaded, and 503 before.
const HEALTH_URL: &str = "http://localhost/health";
/// Requests go one at a time, so the one slot keeps the prompt cache of the last request.
const SLOTS: &str = "1";
const KV_CACHE_TYPE: &str = "q8_0";

pub struct LlamaServer {
    child: Child,
    socket: PathBuf,
}

impl LlamaServer {
    pub async fn start(options: &LlamaBackendOptions) -> Result<Self, LlmError> {
        let socket = socket_path()?;
        prepare_socket(&socket).await?;
        let child = spawn(&arguments(options, &socket))?;
        let mut server = Self { child, socket };
        server.wait_until_ready().await?;
        tracing::info!(socket = %server.socket.display(), "llama-server ready");
        Ok(server)
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    async fn wait_until_ready(&mut self) -> Result<(), LlmError> {
        let client = reqwest::Client::builder()
            .unix_socket(self.socket.as_path())
            .build()
            .map_err(|error| LlmError::Server(error.to_string()))?;
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Some(status) = self
                .child
                .try_wait()
                .map_err(|error| LlmError::Server(error.to_string()))?
            {
                return Err(LlmError::Server(format!(
                    "stopped before the model was ready ({status})"
                )));
            }
            let not_ready = || {
                LlmError::Server(format!(
                    "the model was not ready after {} s",
                    START_TIMEOUT.as_secs()
                ))
            };
            match timeout_at(deadline, is_healthy(&client)).await {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(_) => return Err(not_ready()),
            }
            if Instant::now() > deadline {
                return Err(not_ready());
            }
            sleep(HEALTH_INTERVAL).await;
        }
    }
}

impl Drop for LlamaServer {
    fn drop(&mut self) {
        if let Err(error) = self.child.start_kill() {
            tracing::warn!(%error, "cannot stop llama-server");
        }
        let _ = std::fs::remove_file(&self.socket);
    }
}

async fn is_healthy(client: &reqwest::Client) -> bool {
    client
        .get(HEALTH_URL)
        .send()
        .await
        .is_ok_and(|response| response.status().is_success())
}

fn socket_path() -> Result<PathBuf, LlmError> {
    let runtime =
        dirs::runtime_dir().ok_or_else(|| LlmError::Server("XDG_RUNTIME_DIR is not set".into()))?;
    Ok(runtime.join(SOCKET_DIRECTORY).join(socket_name(
        std::process::id(),
        NEXT_SERVER.fetch_add(1, Ordering::Relaxed),
    )))
}

fn socket_name(process: u32, server: u64) -> String {
    format!("llama-server-{process}-{server}.sock")
}

/// Makes the folder of the socket and removes a socket that a killed server left.
async fn prepare_socket(socket: &Path) -> Result<(), LlmError> {
    if let Some(directory) = socket.parent() {
        tokio::fs::create_dir_all(directory)
            .await
            .map_err(|error| LlmError::Server(error.to_string()))?;
    }
    match tokio::fs::remove_file(socket).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(LlmError::Server(format!("{}: {error}", socket.display())))
        }
        _ => Ok(()),
    }
}

fn arguments(options: &LlamaBackendOptions, socket: &Path) -> Vec<OsString> {
    let sampling = options.sampling;
    [
        ("--model", options.model_path.as_os_str().to_owned()),
        ("--host", socket.as_os_str().to_owned()),
        ("--ctx-size", options.context_tokens.to_string().into()),
        ("--n-gpu-layers", options.gpu_layers.to_string().into()),
        ("--parallel", SLOTS.into()),
        ("--cache-type-k", KV_CACHE_TYPE.into()),
        ("--cache-type-v", KV_CACHE_TYPE.into()),
        ("--temp", sampling.temperature.to_string().into()),
        ("--top-p", sampling.top_p.to_string().into()),
        ("--seed", sampling.seed.to_string().into()),
    ]
    .into_iter()
    .flat_map(|(flag, value)| [OsString::from(flag), value])
    .chain(["--jinja", "--no-webui"].map(OsString::from))
    .collect()
}

/// Starts llama-server. The kernel stops it with SIGTERM when the thread that started it
/// ends; a tokio worker thread lives as long as its runtime.
fn spawn(arguments: &[OsString]) -> Result<Child, LlmError> {
    let parent = std::process::id();
    let mut command = Command::new(PROGRAM);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true);
    // SAFETY: the closure runs in the child between fork and exec. It only calls prctl and
    // getppid, which are async-signal-safe, and allocates nothing.
    unsafe {
        command.as_std_mut().pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => {
            LlmError::Server("llama-server is not installed (package llama-cpp)".into())
        }
        _ => LlmError::Server(error.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sampling::SamplingOptions;

    #[test]
    fn each_server_of_one_process_gets_its_own_socket() {
        assert_ne!(socket_name(42, 0), socket_name(42, 1));
        assert_ne!(socket_name(42, 0), socket_name(43, 0));
    }

    #[test]
    fn the_server_gets_the_model_the_socket_and_the_options() {
        let options = LlamaBackendOptions {
            model_path: "/models/qwen.gguf".into(),
            gpu_layers: 1000,
            context_tokens: 8192,
            sampling: SamplingOptions::default(),
        };
        let arguments: Vec<String> =
            arguments(&options, Path::new("/run/user/1000/suja/llama-server.sock"))
                .iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect();
        let value_of = |flag: &str| {
            arguments
                .iter()
                .position(|argument| argument == flag)
                .and_then(|index| arguments.get(index + 1))
                .map(String::as_str)
        };
        assert_eq!(value_of("--model"), Some("/models/qwen.gguf"));
        assert_eq!(
            value_of("--host"),
            Some("/run/user/1000/suja/llama-server.sock")
        );
        assert_eq!(value_of("--ctx-size"), Some("8192"));
        assert_eq!(value_of("--n-gpu-layers"), Some("1000"));
        assert_eq!(value_of("--temp"), Some("0.15"));
        assert!(arguments.iter().any(|argument| argument == "--jinja"));
    }
}
