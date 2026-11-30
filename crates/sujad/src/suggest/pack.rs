//! The context pack that sujad builds itself while the context engine does
//! not serve `context_pack`: the focused window only.

use suja_context::FocusedWindow;
use suja_suggest::{ContextPack, Focus, document_and_project};

pub fn local_pack(focused: Option<&FocusedWindow>) -> ContextPack {
    let focus = focused.map(|window| {
        let (document, project) = if window.sensitive {
            (None, None)
        } else {
            document_and_project(&window.title)
        };
        Focus {
            app_id: window.app_id.clone(),
            title: if window.sensitive {
                String::new()
            } else {
                window.title.clone()
            },
            document,
            project,
            url: None,
        }
    });
    ContextPack {
        focus,
        ..ContextPack::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(title: &str, sensitive: bool) -> FocusedWindow {
        FocusedWindow {
            app_id: "code".into(),
            title: title.into(),
            fullscreen: false,
            sensitive,
        }
    }

    #[test]
    fn the_title_gives_the_document_and_the_project() {
        let pack = local_pack(Some(&window(".env - app - Visual Studio Code", false)));
        assert_eq!(pack.document(), Some(".env"));
        assert_eq!(
            pack.focus.and_then(|focus| focus.project).as_deref(),
            Some("app")
        );
    }

    #[test]
    fn a_sensitive_window_gives_only_its_app() {
        let pack = local_pack(Some(&window("Bank — Private Browsing", true)));
        let focus = pack.focus.unwrap_or_default();
        assert_eq!(focus.app_id, "code");
        assert!(focus.title.is_empty() && focus.document.is_none());
    }
}
