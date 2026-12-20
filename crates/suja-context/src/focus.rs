use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;

use crownos_protocols::context::v1::client::crownos_context_manager_v1::{
    self, CrownosContextManagerV1, Scope,
};
use crownos_protocols::context::v1::client::crownos_context_window_v1::{
    self, CrownosContextWindowV1,
};
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child};

use crate::error::ContextError;

/// Version 2 lets many clients bind the context manager, each with its own
/// scope. Version 1 is for the context engine only.
const CONTEXT_MANAGER_VERSION: u32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusedWindow {
    pub app_id: String,
    pub title: String,
    pub fullscreen: bool,
    /// A password field is active, a private-browsing or exclusion rule
    /// matched, or the app or the context engine asked to keep it private.
    pub sensitive: bool,
}

const FULLSCREEN: u32 = 1;

fn bits<T: Into<u32>>(value: WEnum<T>) -> u32 {
    match value {
        WEnum::Value(flags) => flags.into(),
        WEnum::Unknown(bits) => bits,
    }
}

/// The window description that the compositor sends before `done`.
#[derive(Default)]
struct PendingWindow(Mutex<FocusedWindow>);

impl PendingWindow {
    fn update(&self, change: impl FnOnce(&mut FocusedWindow)) {
        if let Ok(mut window) = self.0.lock() {
            change(&mut window);
        }
    }

    fn snapshot(&self) -> FocusedWindow {
        self.0
            .lock()
            .map(|window| window.clone())
            .unwrap_or_default()
    }
}

#[derive(Default)]
struct Windows {
    open: HashMap<ObjectId, FocusedWindow>,
    focused: Option<ObjectId>,
    titles_allowed: bool,
    revoked: bool,
}

impl Windows {
    fn focused_window(&self) -> Option<FocusedWindow> {
        let mut window = self.open.get(self.focused.as_ref()?)?.clone();
        if !self.titles_allowed || window.sensitive {
            window.title.clear();
        }
        Some(window)
    }
}

#[derive(Default)]
struct Snapshot {
    focused: Option<FocusedWindow>,
    revoked: bool,
}

/// Follows the focused window through `crownos_context_v1`. The compositor
/// sends titles only when the user granted suja the text scope; without it,
/// the title stays empty.
#[derive(Clone)]
pub struct FocusWatcher {
    snapshot: Arc<Mutex<Snapshot>>,
}

impl FocusWatcher {
    pub fn start() -> Result<Self, ContextError> {
        let watcher = Self {
            snapshot: Arc::default(),
        };
        watcher.connect()?;
        Ok(watcher)
    }

    fn connect(&self) -> Result<(), ContextError> {
        let connection =
            Connection::connect_to_env().map_err(|e| ContextError::Wayland(e.to_string()))?;
        let (globals, mut queue) = registry_queue_init::<Windows>(&connection)
            .map_err(|e| ContextError::Wayland(e.to_string()))?;
        globals
            .bind::<CrownosContextManagerV1, _, _>(
                &queue.handle(),
                CONTEXT_MANAGER_VERSION..=CONTEXT_MANAGER_VERSION,
                (),
            )
            .map_err(|_| {
                ContextError::Wayland("compositor does not offer crownos_context_manager_v1".into())
            })?;
        connection
            .flush()
            .map_err(|e| ContextError::Wayland(e.to_string()))?;
        let shared = self.snapshot.clone();
        thread::Builder::new()
            .name("suja-focus".into())
            .spawn(move || {
                let mut windows = Windows::default();
                loop {
                    let closed = queue.blocking_dispatch(&mut windows).is_err();
                    if closed {
                        tracing::info!("focus watcher: compositor connection closed");
                        windows = Windows::default();
                    }
                    if let Ok(mut snapshot) = shared.lock() {
                        snapshot.focused = windows.focused_window();
                        snapshot.revoked = windows.revoked;
                    }
                    if closed || windows.revoked {
                        return;
                    }
                }
            })
            .map_err(|e| ContextError::Wayland(e.to_string()))?;
        Ok(())
    }

    pub fn current(&self) -> Option<FocusedWindow> {
        self.snapshot.lock().ok()?.focused.clone()
    }

    pub fn revoked(&self) -> bool {
        self.snapshot.lock().is_ok_and(|snapshot| snapshot.revoked)
    }

    /// A revoked manager is inert. Bind a new one only on an explicit request.
    pub fn request_access(&self) -> Result<(), ContextError> {
        if let Ok(mut snapshot) = self.snapshot.lock()
            && snapshot.revoked
        {
            self.connect()?;
            snapshot.revoked = false;
        }
        Ok(())
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Windows {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<CrownosContextManagerV1, ()> for Windows {
    fn event(
        windows: &mut Self,
        _: &CrownosContextManagerV1,
        event: crownos_context_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use crownos_context_manager_v1::Event;
        match event {
            Event::Scope { scope } => {
                windows.titles_allowed = bits(scope) & Scope::Text.bits() != 0
            }
            Event::Focus { window, .. } => windows.focused = window.map(|window| window.id()),
            Event::Revoked { .. } => {
                tracing::info!("Suja does not have window access");
                *windows = Windows {
                    revoked: true,
                    ..Windows::default()
                };
            }
            _ => {}
        }
    }

    event_created_child!(Windows, CrownosContextManagerV1, [
        crownos_context_manager_v1::EVT_WINDOW_OPCODE => (CrownosContextWindowV1, PendingWindow::default()),
    ]);
}

impl Dispatch<CrownosContextWindowV1, PendingWindow> for Windows {
    fn event(
        windows: &mut Self,
        window: &CrownosContextWindowV1,
        event: crownos_context_window_v1::Event,
        pending: &PendingWindow,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use crownos_context_window_v1::Event;
        match event {
            Event::AppId { app_id } => pending.update(|record| record.app_id = app_id),
            Event::Title { title } => pending.update(|record| record.title = title),
            Event::State { state } => {
                pending.update(|record| record.fullscreen = bits(state) & FULLSCREEN != 0);
            }
            Event::Sensitivity { sensitivity } => {
                pending.update(|record| record.sensitive = bits(sensitivity) != 0);
            }
            Event::Done => {
                windows.open.insert(window.id(), pending.snapshot());
            }
            Event::Closed => {
                windows.open.remove(&window.id());
                window.destroy();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn losing_title_access_hides_the_previous_title() {
        let id = ObjectId::null();
        let window = FocusedWindow {
            app_id: "firefox".into(),
            title: "Pull Request #12".into(),
            ..FocusedWindow::default()
        };
        let mut windows = Windows {
            open: HashMap::from([(id.clone(), window.clone())]),
            focused: Some(id),
            titles_allowed: true,
            ..Windows::default()
        };
        assert_eq!(windows.focused_window(), Some(window));
        windows.titles_allowed = false;
        let current = windows.focused_window().unwrap_or_default();
        assert_eq!(current.app_id, "firefox");
        assert!(current.title.is_empty());
    }
}
