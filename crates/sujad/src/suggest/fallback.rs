use suja_context::FocusedWindow;
use suja_suggest::{Source, Suggestion};

const REQUEST_ACCESS: &str = "suja.request_window_access";

pub fn requests_access(pill: &Suggestion) -> bool {
    pill.source == Source::Rule && pill.kind == REQUEST_ACCESS
}

pub fn suggest(window: Option<&FocusedWindow>, revoked: bool) -> Option<Suggestion> {
    if revoked {
        return Some(Suggestion {
            label: "Request window access".into(),
            task: String::new(),
            secrets: Vec::new(),
            source: Source::Rule,
            kind: REQUEST_ACCESS.into(),
            score: 1.0,
        });
    }
    let window = window.filter(|window| !window.sensitive)?;
    suja_suggest::app_suggestion(&window.app_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_refusal_offers_to_request_window_access() {
        assert!(suggest(None, false).is_none());
        assert!(suggest(None, true).as_ref().is_some_and(requests_access));
    }

    #[test]
    fn private_windows_get_no_app_suggestions() {
        let window = FocusedWindow {
            app_id: "firefox".into(),
            sensitive: true,
            ..FocusedWindow::default()
        };
        assert!(suggest(Some(&window), false).is_none());
    }
}
