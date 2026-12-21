use std::time::{Duration, Instant};

use crownos_computer_use_protocol::WindowInfo;
use reqwest::Url;

use super::DesktopSession;
use crate::apps::{DesktopApp, find_app, installed_apps};
use crate::error::DesktopError;
use crate::step::StepOutcome;
use crate::view::window_line;

const WINDOW_WAIT: Duration = Duration::from_secs(12);
const BROWSER_WAIT: Duration = Duration::from_secs(4);
const POLL: Duration = Duration::from_millis(250);
const BROWSER_QUERY: &str = "web browser";

impl DesktopSession {
    fn app(&mut self, name: &str) -> Option<DesktopApp> {
        let apps = self.apps.get_or_insert_with(installed_apps);
        find_app(apps, name).cloned()
    }

    /// The user's own windows of `app`: not tabs of the agent browser, not on an agent workspace.
    fn user_windows<'a>(app: &DesktopApp, windows: &'a [WindowInfo]) -> Vec<&'a WindowInfo> {
        windows
            .iter()
            .filter(|window| {
                !window.browser_tab
                    && !window.state.agent_workspace
                    && app.owns_window(&window.app_id)
            })
            .collect()
    }

    pub(super) async fn open_app(
        &mut self,
        name: Option<&str>,
        private: bool,
    ) -> Result<StepOutcome, DesktopError> {
        let Some(name) = name else {
            return Ok(StepOutcome::failed("Say which app to open."));
        };
        let Some(app) = self.app(name) else {
            return Ok(StepOutcome::failed(format!(
                "No installed app is called {name:?}. Try another name."
            )));
        };
        let windows = self.windows().await?;
        if !private
            && let Some(window) = Self::user_windows(&app, &windows)
                .into_iter()
                .max_by_key(|window| window.state.activated)
                .cloned()
        {
            self.client.focus(&window.identifier).await?;
            self.current = Some(window.identifier.clone());
            let observation = self.observe(&window.identifier).await?;
            return Ok(StepOutcome::changed(
                format!("{} was open; focused {}.", app.name, window.identifier),
                observation,
            ));
        }
        self.begin_action().await?;
        let process = self.client.launch_on(app.command(), private).await?;
        let Some(window) = self
            .wait_for_window(&app, Some(process), WINDOW_WAIT, &windows)
            .await?
        else {
            return Ok(StepOutcome::failed(format!(
                "Started {} (process {process}), but no window showed in {} seconds.",
                app.name,
                WINDOW_WAIT.as_secs()
            )));
        };
        if private {
            if !window.state.agent_workspace || u32::try_from(window.pid).ok() != Some(process) {
                return Ok(StepOutcome::failed(
                    "The app did not open a confirmed private window. Check list_windows before acting.",
                ));
            }
            self.private_windows.insert(window.identifier.clone());
        }
        self.current = Some(window.identifier.clone());
        let observation = self.observe(&window.identifier).await?;
        Ok(StepOutcome::changed(
            format!("Opened {}: {}.", app.name, window_line(&window)),
            observation,
        ))
    }

    /// A window of `app` that was not in `before`, or with a new title.
    async fn wait_for_window(
        &mut self,
        app: &DesktopApp,
        process: Option<u32>,
        limit: Duration,
        before: &[WindowInfo],
    ) -> Result<Option<WindowInfo>, DesktopError> {
        let started = Instant::now();
        let mut listener = self.client.window_events().await;
        while started.elapsed() < limit {
            let windows = self.windows().await?;
            let changed = windows.iter().find(|window| {
                let ours = app.owns_window(&window.app_id)
                    || process
                        .is_some_and(|process| u32::try_from(window.pid).ok() == Some(process));
                let old = before
                    .iter()
                    .find(|old| old.identifier == window.identifier);
                ours && !window.browser_tab && old.is_none_or(|old| old.title != window.title)
            });
            if let Some(window) = changed {
                return Ok(Some(window.clone()));
            }
            let wait = POLL.min(limit.saturating_sub(started.elapsed()));
            if let Some(events) = listener.as_mut() {
                if let Ok(Err(_)) = tokio::time::timeout(
                    wait,
                    events
                        .next_event::<crownos_computer_use_protocol::computer_use::WindowOpened>(),
                )
                .await
                {
                    listener = None;
                }
            } else {
                tokio::time::sleep(wait).await;
            }
        }
        Ok(None)
    }

    pub(super) async fn open_url(
        &mut self,
        url: &str,
        agent_browser: bool,
    ) -> Result<StepOutcome, DesktopError> {
        let Some(url) = web_address(url) else {
            return Ok(StepOutcome::failed(format!(
                "{url:?} is not a web address. Only http and https addresses open."
            )));
        };
        if agent_browser {
            self.begin_action().await?;
            let tab = self.client.open_url(&url).await?;
            if !tab.state.agent_workspace {
                return Ok(StepOutcome::failed(
                    "The browser did not confirm private placement.",
                ));
            }
            self.private_windows.insert(tab.identifier.clone());
            self.current = Some(tab.identifier.clone());
            let observation = self.observe(&tab.identifier).await?;
            return Ok(StepOutcome::changed(
                format!("Opened {url} in the agent browser: {}.", window_line(&tab)),
                observation,
            ));
        }
        let Some(browser) = self.app(BROWSER_QUERY) else {
            return Ok(StepOutcome::failed("No web browser is installed."));
        };
        let windows = self.windows().await?;
        let mut command = browser.command();
        command.push(url.clone());
        self.client.launch(command).await?;
        let opened = self
            .wait_for_window(&browser, None, BROWSER_WAIT, &windows)
            .await?;
        let window = match opened {
            Some(window) => window,
            None => match Self::user_windows(&browser, &self.windows().await?)
                .into_iter()
                .max_by_key(|window| window.state.activated)
            {
                Some(window) => window.clone(),
                None => {
                    return Ok(StepOutcome::failed(format!(
                        "Asked {} to open {url}, but no browser window showed.",
                        browser.name
                    )));
                }
            },
        };
        self.current = Some(window.identifier.clone());
        let observation = self.observe(&window.identifier).await?;
        Ok(StepOutcome::changed(
            format!(
                "Opened {url} in a new tab of the user's {} ({}).",
                browser.name,
                window_line(&window)
            ),
            observation,
        ))
    }
}

/// `url` as an http or https address; a bare host name gets https.
fn web_address(url: &str) -> Option<String> {
    let url = url.trim();
    let with_scheme = if url.contains("://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    };
    Url::parse(&with_scheme)
        .ok()
        .filter(|parsed| matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::web_address;

    #[test]
    fn only_web_addresses_open() {
        assert_eq!(
            web_address("example.com/x").as_deref(),
            Some("https://example.com/x")
        );
        assert_eq!(
            web_address("http://localhost:3000").as_deref(),
            Some("http://localhost:3000/")
        );
        assert_eq!(web_address("file:///etc/passwd"), None);
        assert_eq!(web_address("javascript:alert(1)"), None);
        assert_eq!(web_address(""), None);
    }
}
