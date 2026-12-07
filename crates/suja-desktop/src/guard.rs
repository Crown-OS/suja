//! Which actions need the user's yes before they run. The rules are fixed in code, so text in a
//! window or a web page cannot change them, and the task agent cannot answer for the user.

use crownos_computer_use_protocol::WindowInfo;
use crownos_ui_elements::Element;

use crate::utils::words::{first_phrase, normalize};

/// Button and link names that send, buy, delete or otherwise do what cannot be taken back.
const CONSEQUENTIAL_NAMES: &[&str] = &[
    "send",
    "send now",
    "submit",
    "post",
    "publish",
    "reply",
    "reply all",
    "forward",
    "comment",
    "tweet",
    "share",
    "buy",
    "buy now",
    "purchase",
    "pay",
    "pay now",
    "checkout",
    "check out",
    "place order",
    "order now",
    "confirm order",
    "confirm purchase",
    "subscribe",
    "donate",
    "transfer",
    "delete",
    "delete forever",
    "remove",
    "erase",
    "trash",
    "move to trash",
    "discard",
    "uninstall",
    "format",
    "wipe",
    "factory reset",
    "reset",
    "clear",
    "clear data",
    "clear history",
    "empty trash",
    "revoke",
    "deactivate",
    "close account",
    "sign out",
    "log out",
    "logout",
    "merge",
    "deploy",
    "approve",
    "accept",
    "agree",
    "i agree",
    "invite",
    "block",
    "report",
];

/// Words that mark security settings and the controls that change them.
const SECURITY_WORDS: &[&str] = &[
    "security",
    "privacy",
    "password",
    "passwords",
    "passkey",
    "passkeys",
    "firewall",
    "encryption",
    "two factor",
    "2fa",
    "authentication",
    "permissions",
    "permission",
    "lock screen",
    "screen lock",
    "secrets",
    "vault",
    "certificate",
    "certificates",
    "recovery",
    "sudo",
    "administrator",
];

/// Roles of controls that change a setting when they are used.
const CHANGING_ROLES: &[&str] = &[
    "switch",
    "check_box",
    "checkbox",
    "toggle_button",
    "radio",
    "radio_button",
    "combo_box",
    "combobox",
    "slider",
    "spin_button",
    "button",
    "push_button",
    "option",
    "menu_item",
];

/// Fields where Enter only finds or goes somewhere.
const SAFE_FIELD_WORDS: &[&str] = &[
    "search", "address", "url", "location", "find", "filter", "go to", "query", "omnibox",
];

const MESSAGE_WORDS: &[&str] = &[
    "message", "reply", "comment", "chat", "compose", "post", "tweet", "email", "mail", "write",
];

const TERMINAL_APPS: &[&str] = &[
    "terminal",
    "konsole",
    "alacritty",
    "kitty",
    "foot",
    "wezterm",
    "ghostty",
    "paneflow",
    "xterm",
    "tilix",
    "terminator",
    "warp",
    "rio",
];

const MESSAGING_APPS: &[&str] = &[
    "thunderbird",
    "geary",
    "evolution",
    "mail",
    "gmail",
    "outlook",
    "telegram",
    "discord",
    "signal",
    "slack",
    "element",
    "whatsapp",
    "teams",
    "messages",
    "messenger",
    "fractal",
    "zulip",
    "mattermost",
];

const BROWSER_APPS: &[&str] = &[
    "chrome", "chromium", "brave", "firefox", "vivaldi", "opera", "edge", "browser",
];

const CLOSING_KEYS: &[&str] = &["ctrl w", "ctrl q", "alt f4", "ctrl shift w", "ctrl shift q"];

/// What the task agent is about to do.
pub enum Intent<'a> {
    Click(&'a Element),
    /// Text typed into a field, and whether Enter follows it.
    Type {
        field: &'a Element,
        submit: bool,
    },
    /// Keys pressed while `field` (when known) has the focus.
    Keys {
        keys: &'a str,
        field: Option<&'a Element>,
    },
}

/// The question to ask the user first, or `None` when the action may run.
pub fn consent_question(intent: &Intent<'_>, window: &WindowInfo) -> Option<String> {
    let place = window_name(window);
    let window_text = format!("{} {}", window.app_id, window.title);
    let in_security = first_phrase(&window.title, SECURITY_WORDS).is_some();
    match intent {
        Intent::Click(element) => {
            let changes = CHANGING_ROLES.contains(&element.role.as_str())
                || (element.role.is_empty() && !element.actions.is_empty());
            if changes && (in_security || first_phrase(&element.name, SECURITY_WORDS).is_some()) {
                return Some(format!(
                    "This changes a security setting. Should I use \"{}\" in {place}?",
                    element.name
                ));
            }
            first_phrase(&element.name, CONSEQUENTIAL_NAMES)
                .map(|_| format!("Should I click \"{}\" in {place}?", element.name))
        }
        Intent::Type { field, submit } => {
            if is_app(&window_text, TERMINAL_APPS) {
                return Some(format!(
                    "Should I type a command into the terminal {place}?"
                ));
            }
            if in_security {
                return Some(format!(
                    "This changes a security setting. Should I type into \"{}\" in {place}?",
                    field.name
                ));
            }
            (*submit)
                .then(|| submit_question(Some(field), window, &place))
                .flatten()
        }
        Intent::Keys { keys, field } => {
            let keys = normalize(keys);
            if CLOSING_KEYS.contains(&keys.as_str()) {
                return Some(format!(
                    "Pressing {keys} can close {place} and lose unsaved work. Should I do it?"
                ));
            }
            if keys == "shift delete" || (keys == "delete" && field.is_none()) {
                return Some(format!(
                    "Should I press Delete in {place}? It can delete items."
                ));
            }
            if keys.ends_with("enter") || keys.ends_with("return") {
                if is_app(&window_text, TERMINAL_APPS) {
                    return Some(format!("Should I run the command in the terminal {place}?"));
                }
                return submit_question(*field, window, &place);
            }
            None
        }
    }
}

fn submit_question(field: Option<&Element>, window: &WindowInfo, place: &str) -> Option<String> {
    let window_text = format!("{} {}", window.app_id, window.title);
    let field_name = field.map(|field| field.name.as_str()).unwrap_or_default();
    if first_phrase(field_name, SAFE_FIELD_WORDS).is_some() {
        return None;
    }
    if is_app(&window_text, MESSAGING_APPS) || first_phrase(field_name, MESSAGE_WORDS).is_some() {
        return Some(format!("Should I send what I typed in {place}?"));
    }
    (is_app(&window_text, BROWSER_APPS) || window.browser_tab)
        .then(|| format!("Should I submit the form in {place}?"))
}

fn is_app(text: &str, apps: &[&str]) -> bool {
    let text = normalize(text);
    apps.iter()
        .any(|app| text.split(' ').any(|word| word == *app))
}

fn window_name(window: &WindowInfo) -> String {
    if window.title.is_empty() {
        window.app_id.clone()
    } else {
        format!("\"{}\"", window.title)
    }
}

#[cfg(test)]
mod tests {
    use crownos_ui_elements::{Bounds, ElementRef, SnapshotId, Source};

    use super::*;

    fn element(role: &str, name: &str) -> Element {
        Element {
            reference: ElementRef {
                snapshot: SnapshotId(1),
                index: 1,
            },
            role: role.into(),
            name: name.into(),
            value: None,
            bounds: Bounds::default(),
            actions: Vec::new(),
            secure: false,
            source: Source::Atspi,
            source_id: String::new(),
            depth: 0,
        }
    }

    fn window(app_id: &str, title: &str) -> WindowInfo {
        WindowInfo {
            identifier: "w".into(),
            app_id: app_id.into(),
            title: title.into(),
            pid: 0,
            bounds: Bounds::default(),
            output: String::new(),
            workspace: String::new(),
            state: Default::default(),
            browser_tab: false,
        }
    }

    #[test]
    fn sending_buying_and_deleting_need_a_yes() {
        let mail = window("google-chrome", "Inbox - Gmail - Google Chrome");
        for name in ["Send", "Place order", "Delete forever", "Buy now"] {
            assert!(consent_question(&Intent::Click(&element("button", name)), &mail).is_some());
        }
        assert!(
            consent_question(&Intent::Click(&element("link", "Sender settings")), &mail).is_none()
        );
    }

    #[test]
    fn opening_settings_pages_is_free_but_changing_security_is_not() {
        let settings = window("org.crownos.Settings", "Settings");
        assert!(
            consent_question(
                &Intent::Click(&element("list_item", "Privacy & Security")),
                &settings
            )
            .is_none()
        );
        assert!(
            consent_question(
                &Intent::Click(&element("list_item", "Wallpaper")),
                &settings
            )
            .is_none()
        );
        assert!(
            consent_question(&Intent::Click(&element("switch", "Firewall")), &settings).is_some()
        );
        let security = window("org.crownos.Settings", "Security - Settings");
        assert!(
            consent_question(&Intent::Click(&element("switch", "Bluetooth")), &security).is_some()
        );
    }

    #[test]
    fn enter_submits_forms_and_messages_but_not_searches() {
        let browser = window("google-chrome", "Dashboard - Google Chrome");
        let search = element("text_field", "Address and search bar");
        let form = element("text_field", "Email");
        let submit = |field| Intent::Type {
            field,
            submit: true,
        };
        assert!(consent_question(&submit(&search), &browser).is_none());
        assert!(consent_question(&submit(&form), &browser).is_some());
        let files = window("org.crownos.Files", "Files");
        assert!(consent_question(&submit(&element("text_field", "Name")), &files).is_none());
        let keys = Intent::Keys {
            keys: "Ctrl+Enter",
            field: Some(&element("text_field", "Message")),
        };
        assert!(consent_question(&keys, &files).is_some());
    }

    #[test]
    fn terminals_and_closing_keys_need_a_yes() {
        let terminal = window("paneflow", "Paneflow");
        let field = element("terminal", "");
        assert!(
            consent_question(
                &Intent::Type {
                    field: &field,
                    submit: false
                },
                &terminal
            )
            .is_some()
        );
        let files = window("org.crownos.Files", "Files");
        assert!(
            consent_question(
                &Intent::Keys {
                    keys: "Ctrl+Q",
                    field: None
                },
                &files
            )
            .is_some()
        );
        assert!(
            consent_question(
                &Intent::Keys {
                    keys: "Ctrl+L",
                    field: None
                },
                &files
            )
            .is_none()
        );
        assert!(
            consent_question(
                &Intent::Keys {
                    keys: "Delete",
                    field: None
                },
                &files
            )
            .is_some()
        );
    }
}
