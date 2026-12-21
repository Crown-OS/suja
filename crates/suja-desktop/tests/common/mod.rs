//! A fake computer-use daemon for the task tests: one Settings window with three elements.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crownos_computer_use_protocol::computer_use::{self, Handler};
use crownos_computer_use_protocol::{ActOutcome, PauseState, Screenshot, WindowInfo, WindowState};
use crownos_ipc::adapter::tokio::serve;
use crownos_ipc::{RemoteError, ServiceBuilder};
use crownos_ui_elements::{
    Action, Bounds, Element, ElementRef, Snapshot, SnapshotId, Source, WindowHandle,
};

pub const WINDOW: &str = "settings-1";

/// What the fake daemon was asked, and what it answers next.
#[derive(Default)]
pub struct DaemonState {
    pub connections: u32,
    pub tasks: Vec<String>,
    pub ended: u32,
    pub acts: Vec<(String, Action)>,
    pub snapshots: u32,
    /// Answers to the next `act` calls before the normal `Done`.
    pub act_answers: VecDeque<ActOutcome>,
    pub pause_answers: VecDeque<PauseState>,
    /// The page that a click on Wallpaper opened.
    pub wallpaper_page: bool,
    pub private: bool,
    /// `make_hidden` and `make_visible` calls, in order.
    pub moves: Vec<String>,
    /// The text in the search field, as a toolkit that reads it back shows it.
    pub search_text: Option<String>,
    /// The search field takes no typed text, as a browser that ignores the agent's keyboard.
    pub drops_typing: bool,
}

struct FakeDaemon<'a> {
    state: &'a Mutex<DaemonState>,
}

fn element(snapshot: u32, index: u32, role: &str, name: &str) -> Element {
    Element {
        reference: ElementRef {
            snapshot: SnapshotId(snapshot),
            index,
        },
        role: role.into(),
        name: name.into(),
        value: None,
        bounds: Bounds::new(0, 0, 100, 20),
        actions: vec!["click".into()],
        secure: false,
        source: Source::Atspi,
        source_id: format!("e{index}"),
        depth: 0,
    }
}

fn settings_window() -> WindowInfo {
    WindowInfo {
        identifier: WINDOW.into(),
        app_id: "org.crownos.Settings".into(),
        title: "Settings".into(),
        pid: 42,
        bounds: Bounds::new(0, 0, 800, 600),
        output: "HEADLESS-1".into(),
        workspace: "1".into(),
        state: WindowState {
            activated: true,
            ..WindowState::default()
        },
        browser_tab: false,
    }
}

impl Handler for FakeDaemon<'_> {
    fn hello(&mut self, _agent: String, _color: u32, _agent_pid: u32) -> Result<u32, RemoteError> {
        self.state.lock().map_err(poisoned)?.connections += 1;
        Ok(0x24_83_ff)
    }

    fn begin_task(&mut self, title: String) -> Result<String, RemoteError> {
        self.state.lock().map_err(poisoned)?.tasks.push(title);
        Ok("agent-1".into())
    }

    fn end_task(&mut self) -> Result<(), RemoteError> {
        self.state.lock().map_err(poisoned)?.ended += 1;
        Ok(())
    }

    fn pause_state(&mut self, _agent_pid: u32) -> Result<PauseState, RemoteError> {
        let mut state = self.state.lock().map_err(poisoned)?;
        Ok(state
            .pause_answers
            .pop_front()
            .unwrap_or(PauseState::Running))
    }

    fn list_windows(&mut self) -> Result<Vec<WindowInfo>, RemoteError> {
        let mut window = settings_window();
        window.state.agent_workspace = self.state.lock().map_err(poisoned)?.private;
        if self.state.lock().map_err(poisoned)?.wallpaper_page {
            window.title = "Wallpaper - Settings".into();
        }
        Ok(vec![window])
    }

    fn snapshot(&mut self, window: String, _interactive: bool) -> Result<Snapshot, RemoteError> {
        let mut state = self.state.lock().map_err(poisoned)?;
        state.snapshots += 1;
        let id = state.snapshots;
        let mut search = element(id, 3, "text_field", "Search settings");
        search.value.clone_from(&state.search_text);
        Ok(Snapshot {
            id: SnapshotId(id),
            window: WindowHandle(window),
            source: Source::Atspi,
            elements: if state.wallpaper_page {
                vec![
                    element(id, 1, "list_item", "Wallpaper"),
                    element(id, 2, "button", "Delete wallpaper"),
                    search,
                    element(id, 4, "heading", "Choose a wallpaper"),
                    element(id, 5, "button", "Forest"),
                ]
            } else {
                vec![
                    element(id, 1, "list_item", "Wallpaper"),
                    element(id, 2, "button", "Delete wallpaper"),
                    search,
                ]
            },
        })
    }

    fn find(
        &mut self,
        _window: String,
        _role: Option<String>,
        _name: Option<String>,
        _text: Option<String>,
    ) -> Result<Vec<Element>, RemoteError> {
        Ok(Vec::new())
    }

    fn act(&mut self, reference: String, action: Action) -> Result<ActOutcome, RemoteError> {
        let mut state = self.state.lock().map_err(poisoned)?;
        if let Some(answer) = state.act_answers.pop_front() {
            return Ok(answer);
        }
        if let Action::SetValue { value: text } | Action::TypeText { text } = &action {
            state.search_text = Some(if state.drops_typing {
                String::new()
            } else {
                text.clone()
            });
        }
        if reference.ends_with(":e1") && action == Action::Click {
            state.wallpaper_page = true;
        }
        state.acts.push((reference, action));
        Ok(ActOutcome::Done)
    }

    fn type_secret(
        &mut self,
        _reference: String,
        _name: String,
    ) -> Result<ActOutcome, RemoteError> {
        Ok(ActOutcome::Failed("no vault".into()))
    }

    fn fill_login(
        &mut self,
        _username_reference: String,
        _password_reference: String,
        _username_name: String,
        _password_name: String,
    ) -> Result<ActOutcome, RemoteError> {
        Ok(ActOutcome::Failed("no vault".into()))
    }

    fn screenshot(&mut self, _window: String, _sink: OwnedFd) -> Result<Screenshot, RemoteError> {
        Err(RemoteError::handler("no screen"))
    }

    fn focus(&mut self, _window: String) -> Result<(), RemoteError> {
        Ok(())
    }

    fn close(&mut self, _window: String) -> Result<(), RemoteError> {
        Ok(())
    }

    fn make_visible(&mut self, window: String) -> Result<(), RemoteError> {
        self.state.lock().map_err(poisoned)?.private = false;
        self.state
            .lock()
            .map_err(poisoned)?
            .moves
            .push(format!("visible {window}"));
        Ok(())
    }

    fn make_hidden(&mut self, window: String) -> Result<(), RemoteError> {
        self.state
            .lock()
            .map_err(poisoned)?
            .moves
            .push(format!("hidden {window}"));
        Ok(())
    }

    fn launch(&mut self, _command: Vec<String>, _headless: bool) -> Result<u32, RemoteError> {
        Ok(7)
    }

    fn agent_workspace(&mut self) -> Result<String, RemoteError> {
        Ok("agent-1".into())
    }

    fn open_url(&mut self, _url: String) -> Result<WindowInfo, RemoteError> {
        self.state.lock().map_err(poisoned)?.private = true;
        let mut window = settings_window();
        window.state.agent_workspace = true;
        Ok(window)
    }
}

fn poisoned<T>(_: T) -> RemoteError {
    RemoteError::handler("poisoned")
}

/// Starts a fake daemon in its own directory and gives the directory and its state.
pub fn fake_daemon() -> (PathBuf, Arc<Mutex<DaemonState>>) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "suja-desktop-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let state = Arc::new(Mutex::new(DaemonState::default()));
    let (ready, bound) = std::sync::mpsc::channel();
    let (thread_dir, thread_state) = (dir.clone(), state.clone());
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(async move {
            let Ok(mut server) = ServiceBuilder::new(computer_use::SERVICE)
                .directory(&thread_dir)
                .build()
            else {
                return;
            };
            let _ = ready.send(());
            let _ = serve(&mut server, |server, peer, message| {
                let mut daemon = FakeDaemon {
                    state: &thread_state,
                };
                computer_use::dispatch(&mut daemon, server, peer, message)?;
                Ok(true)
            })
            .await;
        });
    });
    assert!(
        bound.recv_timeout(Duration::from_secs(5)).is_ok(),
        "the fake daemon did not bind"
    );
    (dir, state)
}
