use super::failed_command::is_terminal;
use crate::{Source, Suggestion};

/// Use only the app ID when the context engine is unavailable and no title rule matched.
pub fn app_suggestion(app_id: &str) -> Option<Suggestion> {
    let app = app_id.rsplit('.').next()?.to_ascii_lowercase();
    let (kind, label, task) = match app.as_str() {
        "firefox" | "chromium" | "chrome" | "google-chrome" | "brave-browser" | "vivaldi"
        | "zen" => (
            "browser.summarize",
            "Summarize this page",
            "Summarize the visible page in the focused browser tab. Do not follow links or change the page.",
        ),
        "code" | "code-oss" | "zed" | "cursor" | "kate" | "gedit" | "texteditor" => (
            "editor.explain",
            "Explain this file",
            "Explain the visible part of the file in the focused editor. Do not edit it.",
        ),
        _ if is_terminal(app_id) => (
            "terminal.explain",
            "Explain the terminal output",
            "Explain the latest visible output in the focused terminal. Do not type or run any commands.",
        ),
        _ => return None,
    };
    Some(Suggestion {
        label: label.into(),
        task: task.into(),
        secrets: Vec::new(),
        source: Source::Rule,
        kind: kind.into(),
        score: 0.5,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognized_apps_offer_read_only_tasks_without_a_title() {
        for (app, kind) in [
            ("com.google.Chrome", "browser.summarize"),
            ("dev.zed.Zed", "editor.explain"),
            ("PaneFlow", "terminal.explain"),
        ] {
            assert_eq!(
                app_suggestion(app).map(|pill| pill.kind).as_deref(),
                Some(kind)
            );
        }
        assert!(app_suggestion("other").is_none());
    }
}
