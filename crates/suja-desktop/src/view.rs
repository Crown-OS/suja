//! Windows and elements as short text for a small model.

use std::collections::HashSet;
use std::fmt::Write as _;

use crownos_computer_use_protocol::WindowInfo;
use crownos_ui_elements::{Element, Snapshot};

use crate::utils::words::normalize;

const VALUE_CHARS: usize = 80;
const CANDIDATES_SHOWN: usize = 5;
const CONTROL_NAMES_SHOWN: usize = 40;
/// What `changes_text` says when an action left the window as it was.
pub const NOTHING_CHANGED: &str = "Nothing in the window changed.";

pub fn window_line(window: &WindowInfo) -> String {
    let mut line = format!(
        "{} app={} title={:?}",
        window.identifier, window.app_id, window.title
    );
    if window.state.activated {
        line.push_str(" [focused]");
    }
    if window.state.minimized {
        line.push_str(" [minimized]");
    }
    if window.state.agent_workspace {
        line.push_str(" [agent workspace]");
    }
    if window.browser_tab {
        line.push_str(" [agent browser tab]");
    }
    line
}

pub fn windows_text(windows: &[WindowInfo]) -> String {
    if windows.is_empty() {
        return "No windows are open.".to_owned();
    }
    windows
        .iter()
        .map(window_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The role, or for an app that gives no roles, whether the element takes an action.
pub fn element_kind(element: &Element) -> &str {
    match (element.role.as_str(), element.actions.is_empty()) {
        ("", true) => "text",
        ("", false) => "control",
        (role, _) => role,
    }
}

/// The kind and the name, such as `button "Send"`.
pub fn element_label(element: &Element) -> String {
    format!("{} {:?}", element_kind(element), element.name)
}

fn element_line(element: &Element) -> String {
    let mut line = format!("{} {}", element.reference, element_kind(element));
    if !element.name.is_empty() {
        let _ = write!(line, " {:?}", element.name);
    }
    match (&element.value, element.secure) {
        (_, true) => line.push_str(" [secure]"),
        (Some(value), false) if !value.is_empty() => {
            let shown: String = value.chars().take(VALUE_CHARS).collect();
            let _ = write!(line, " = {shown:?}");
        }
        _ => {}
    }
    line
}

fn is_worth_showing(element: &Element) -> bool {
    !element.name.trim().is_empty()
        || element
            .value
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        || matches!(
            element.role.as_str(),
            "text_field" | "entry" | "textbox" | "searchbox" | "password_text"
        )
}

/// The elements of the snapshot, at most `limit` lines; with `filter`, only those whose role,
/// name or value hold all its words.
pub fn snapshot_text(snapshot: &Snapshot, filter: Option<&str>, limit: usize) -> String {
    let filter = filter.map(normalize).filter(|filter| !filter.is_empty());
    let shown: Vec<&Element> = snapshot
        .elements
        .iter()
        .filter(|element| is_worth_showing(element))
        .filter(|element| {
            filter.as_deref().is_none_or(|filter| {
                let text = normalize(&format!(
                    "{} {} {}",
                    element.role,
                    element.name,
                    element.value.as_deref().unwrap_or_default()
                ));
                filter.split(' ').all(|word| text.contains(word))
            })
        })
        .collect();
    if shown.is_empty() {
        return match filter {
            Some(filter) => format!("No element matches {filter:?}."),
            None => "The window shows no elements that can be read. Use look to see it.".to_owned(),
        };
    }
    let mut text: String = shown
        .iter()
        .take(limit)
        .map(|element| element_line(element))
        .collect::<Vec<_>>()
        .join("\n");
    if shown.len() > limit {
        let _ = write!(
            text,
            "\n... {} more elements. Use read_window with a filter to find others.",
            shown.len() - limit
        );
    }
    text
}

/// The elements of `after` that `before` did not show, at most `limit` lines. Tells a model
/// what an action changed without the parts of the window that stayed the same.
pub fn changes_text(before: &Snapshot, after: &Snapshot, limit: usize) -> String {
    let key = |element: &Element| {
        (
            element.role.clone(),
            element.name.clone(),
            element.value.clone(),
        )
    };
    let old: HashSet<_> = before.elements.iter().map(key).collect();
    let new: Vec<String> = after
        .elements
        .iter()
        .filter(|element| is_worth_showing(element) && !old.contains(&key(element)))
        .map(element_line)
        .collect();
    if new.is_empty() {
        return NOTHING_CHANGED.to_owned();
    }
    let mut text = format!(
        "New or changed in the window:\n{}",
        new[..new.len().min(limit)].join("\n")
    );
    if new.len() > limit {
        let _ = write!(
            text,
            "\n... {} more. Use read_window to see them.",
            new.len() - limit
        );
    }
    text
}

/// The names of the elements that take an action, such as `Wi-Fi, Bluetooth, Appearance`.
pub fn control_names(snapshot: &Snapshot) -> String {
    let mut seen = HashSet::new();
    snapshot
        .elements
        .iter()
        .filter(|element| !element.actions.is_empty() && !element.name.trim().is_empty())
        .map(|element| element.name.trim())
        .filter(|name| seen.insert(*name))
        .take(CONTROL_NAMES_SHOWN)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The window's search field, if it has one.
fn search_field(snapshot: &Snapshot) -> Option<&Element> {
    snapshot.elements.iter().find(|element| {
        !element.actions.is_empty()
            && (element.role.contains("search") || normalize(&element.name).starts_with("search"))
    })
}

/// The element that `target` names: a ref such as `@s3:e7`, or the name the user sees.
pub fn find_element<'a>(snapshot: &'a Snapshot, target: &str) -> Result<&'a Element, String> {
    let target = target.trim();
    if target.starts_with('@') {
        let target = target.split_whitespace().next().unwrap_or(target);
        return snapshot
            .elements
            .iter()
            .find(|element| element.reference.to_string() == target)
            .ok_or_else(|| {
                format!("{target} is not in the latest view; use a ref from the latest read_window")
            });
    }
    let wanted = normalize(target);
    let exact: Vec<&Element> = snapshot
        .elements
        .iter()
        .filter(|element| normalize(&element.name) == wanted)
        .collect();
    let candidates = if exact.is_empty() {
        snapshot
            .elements
            .iter()
            .filter(|element| !wanted.is_empty() && normalize(&element.name).contains(&wanted))
            .collect()
    } else {
        exact
    };
    match candidates.as_slice() {
        [] => {
            let mut refusal = format!("no element is named {target:?}.");
            if let Some(search) = search_field(snapshot) {
                let _ = write!(
                    refusal,
                    " To find it, type_text {target:?} into {:?} ({}).",
                    search.name, search.reference
                );
            }
            let _ = write!(
                refusal,
                " The controls in the window are: {}",
                control_names(snapshot)
            );
            Err(refusal)
        }
        [only] => Ok(only),
        [first, ..] if candidates.iter().all(|element| element.name == first.name) => {
            Ok(candidates
                .iter()
                .find(|element| !element.actions.is_empty())
                .unwrap_or(first))
        }
        several => Err(format!(
            "{} elements match {target:?}; use one of these refs:\n{}",
            several.len(),
            several
                .iter()
                .take(CANDIDATES_SHOWN)
                .map(|element| element_line(element))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

#[cfg(test)]
mod tests {
    use crownos_ui_elements::{Bounds, ElementRef, SnapshotId, Source, WindowHandle};

    use super::*;

    fn element(index: u32, role: &str, name: &str) -> Element {
        Element {
            reference: ElementRef {
                snapshot: SnapshotId(3),
                index,
            },
            role: role.into(),
            name: name.into(),
            value: None,
            bounds: Bounds::new(0, 0, 10, 10),
            actions: vec!["click".into()],
            secure: false,
            source: Source::Atspi,
            source_id: String::new(),
            depth: 0,
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            id: SnapshotId(3),
            window: WindowHandle("w".into()),
            source: Source::Atspi,
            elements: vec![
                element(1, "button", "Send"),
                element(2, "button", "Send later"),
                element(3, "list_item", "Wallpaper"),
                element(4, "button", ""),
            ],
        }
    }

    #[test]
    fn an_exact_name_wins_over_a_longer_one() {
        let snapshot = snapshot();
        assert_eq!(
            find_element(&snapshot, "send").map(|e| e.name.as_str()),
            Ok("Send")
        );
        assert_eq!(
            find_element(&snapshot, "@s3:e3").map(|e| e.name.as_str()),
            Ok("Wallpaper")
        );
        assert!(find_element(&snapshot, "@s2:e3").is_err());
        assert_eq!(
            find_element(&snapshot, "@s3:e1 button \"Send\"").map(|e| e.name.as_str()),
            Ok("Send")
        );
        assert_eq!(
            find_element(&snapshot, "Delete").map(|e| e.name.as_str()),
            Err("no element is named \"Delete\". The controls in the window are: Send, Send later, Wallpaper".to_owned())
        );
    }

    #[test]
    fn the_view_is_short_and_skips_nameless_elements() {
        let snapshot = snapshot();
        let text = snapshot_text(&snapshot, None, 2);
        assert!(text.starts_with("@s3:e1 button \"Send\""));
        assert!(text.contains("1 more elements"));
        assert_eq!(
            snapshot_text(&snapshot, Some("wall"), 10),
            "@s3:e3 list_item \"Wallpaper\""
        );
    }

    #[test]
    fn an_action_shows_only_what_changed() {
        let before = snapshot();
        let mut after = snapshot();
        after
            .elements
            .push(element(5, "heading", "Choose a wallpaper"));
        assert_eq!(
            changes_text(&before, &after, 10),
            "New or changed in the window:\n@s3:e5 heading \"Choose a wallpaper\""
        );
        assert_eq!(
            changes_text(&before, &before, 10),
            "Nothing in the window changed."
        );
    }

    #[test]
    fn a_missing_name_points_to_the_search_field() {
        let mut snapshot = snapshot();
        snapshot.elements.push(element(8, "", "Search settings"));
        let refusal = find_element(&snapshot, "Wallpaper paper")
            .err()
            .unwrap_or_default();
        assert!(
            refusal.contains("type_text \"Wallpaper paper\" into \"Search settings\" (@s3:e8)"),
            "{refusal}"
        );
    }

    #[test]
    fn an_element_without_a_role_is_text_or_a_control() {
        let mut label = element(6, "", "Wallpaper");
        label.actions.clear();
        let mut snapshot = snapshot();
        snapshot.elements = vec![label.clone(), element(7, "", "Wallpaper")];
        assert_eq!(element_label(&label), "text \"Wallpaper\"");
        assert_eq!(
            find_element(&snapshot, "Wallpaper").map(element_label),
            Ok("control \"Wallpaper\"".to_owned())
        );
    }
}
