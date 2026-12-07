//! The installed applications, from their desktop entries.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::utils::exec_line::command_words;
use crate::utils::words::{has_phrase, normalize};

/// Words that people put in front of an app's name and that no app name needs.
const FILLER_WORDS: &[&str] = &["my", "the", "app", "application", "program", "a"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopApp {
    /// The file name without `.desktop`.
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub keywords: String,
    pub categories: String,
    pub exec: String,
    pub wm_class: String,
}

impl DesktopApp {
    pub fn command(&self) -> Vec<String> {
        command_words(&self.exec)
    }

    /// Whether a window with this Wayland app id belongs to the app.
    pub fn owns_window(&self, app_id: &str) -> bool {
        let app_id = app_id.to_lowercase();
        let id = self.id.to_lowercase();
        let program = self
            .command()
            .first()
            .and_then(|program| {
                Path::new(program)
                    .file_name()?
                    .to_str()
                    .map(str::to_lowercase)
            })
            .unwrap_or_default();
        !app_id.is_empty()
            && (app_id == id
                || id.rsplit('.').next() == Some(app_id.as_str())
                || app_id == self.wm_class.to_lowercase()
                || app_id == program)
    }
}

/// Every app with a visible desktop entry. An entry in the user's directory hides the system
/// one with the same id.
pub fn installed_apps() -> Vec<DesktopApp> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for directory in application_dirs() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(id) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".desktop"))
            else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            if let Some(app) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| parse_entry(id, &text))
            {
                apps.push(app);
            }
        }
    }
    apps
}

fn application_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    dirs.extend(system.split(':').map(PathBuf::from));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    dirs.into_iter()
        .map(|dir| dir.join("applications"))
        .collect()
}

fn parse_entry(id: &str, text: &str) -> Option<DesktopApp> {
    let mut app = DesktopApp {
        id: id.to_owned(),
        name: String::new(),
        generic_name: String::new(),
        keywords: String::new(),
        categories: String::new(),
        exec: String::new(),
        wm_class: String::new(),
    };
    let mut in_entry = false;
    let mut is_application = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_entry) else {
            continue;
        };
        let value = value.trim().to_owned();
        match key.trim() {
            "Type" => is_application = value == "Application",
            "NoDisplay" | "Hidden" if value == "true" => return None,
            "Name" => app.name = value,
            "GenericName" => app.generic_name = value,
            "Keywords" => app.keywords = value,
            "Categories" => app.categories = value,
            "Exec" => app.exec = value,
            "StartupWMClass" => app.wm_class = value,
            _ => {}
        }
    }
    (is_application && !app.name.is_empty() && !app.exec.is_empty()).then_some(app)
}

/// The app that `query` names best, preferring the default browser among browsers.
pub fn find_app<'a>(apps: &'a [DesktopApp], query: &str) -> Option<&'a DesktopApp> {
    let query = normalize(query)
        .split(' ')
        .filter(|word| !FILLER_WORDS.contains(word))
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return None;
    }
    let default_browser = default_browser_id();
    apps.iter()
        .filter_map(|app| {
            let score = match_score(app, &query)?;
            let preferred = default_browser.as_deref() == Some(app.id.as_str());
            Some((score, preferred, app))
        })
        .max_by_key(|(score, preferred, _)| (*score, *preferred))
        .map(|(_, _, app)| app)
}

fn match_score(app: &DesktopApp, query: &str) -> Option<u8> {
    let name = normalize(&app.name);
    let id = normalize(&app.id);
    let categories = normalize(&app.categories.replace("WebBrowser", "Web Browser"));
    if name == query {
        Some(100)
    } else if id == query || id.ends_with(&format!(" {query}")) {
        Some(90)
    } else if name.starts_with(&format!("{query} ")) {
        Some(80)
    } else if has_phrase(&name, query) {
        Some(70)
    } else if has_phrase(&normalize(&app.generic_name), query) {
        Some(60)
    } else if has_phrase(&normalize(&app.keywords), query) {
        Some(50)
    } else if has_phrase(&categories, query) {
        Some(40)
    } else {
        None
    }
}

/// The desktop id that opens web links, from the user's `mimeapps.list`.
fn default_browser_id() -> Option<String> {
    let text = std::fs::read_to_string(dirs::config_dir()?.join("mimeapps.list")).ok()?;
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("x-scheme-handler/https="))?;
    let first = line.split(';').next()?.trim();
    first.strip_suffix(".desktop").map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, generic_name: &str, categories: &str) -> DesktopApp {
        DesktopApp {
            id: id.into(),
            name: name.into(),
            generic_name: generic_name.into(),
            keywords: String::new(),
            categories: categories.into(),
            exec: format!("/usr/bin/{id} %U"),
            wm_class: String::new(),
        }
    }

    #[test]
    fn an_entry_parses_and_hidden_ones_are_skipped() {
        let text = "[Desktop Entry]\nType=Application\nName=Files\nName[de]=Dateien\nExec=crownos-files %U\nStartupWMClass=org.crownos.Files\n[Desktop Action new]\nName=New window\nExec=other";
        let parsed = parse_entry("org.crownos.Files", text);
        assert!(
            matches!(parsed, Some(ref app) if app.name == "Files" && app.exec == "crownos-files %U")
        );
        assert!(
            parse_entry(
                "x",
                "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true"
            )
            .is_none()
        );
    }

    #[test]
    fn names_beat_generic_names_and_categories() {
        let apps = [
            app(
                "google-chrome",
                "Google Chrome",
                "Web Browser",
                "Network;WebBrowser;",
            ),
            app("crownos-settings", "Settings", "", "Settings;"),
            app("org.crownos.Files", "Files", "File Manager", ""),
        ];
        assert_eq!(
            find_app(&apps, "Settings").map(|app| app.id.as_str()),
            Some("crownos-settings")
        );
        assert_eq!(
            find_app(&apps, "my browser").map(|app| app.id.as_str()),
            Some("google-chrome")
        );
        assert_eq!(
            find_app(&apps, "chrome").map(|app| app.id.as_str()),
            Some("google-chrome")
        );
        assert_eq!(
            find_app(&apps, "the files app").map(|app| app.id.as_str()),
            Some("org.crownos.Files")
        );
        assert!(find_app(&apps, "spreadsheet").is_none());
    }

    #[test]
    fn a_window_belongs_to_its_app() {
        let chrome = app("google-chrome", "Google Chrome", "", "");
        assert!(chrome.owns_window("google-chrome"));
        assert!(!chrome.owns_window("paneflow"));
        let files = app("org.crownos.Files", "Files", "", "");
        assert!(files.owns_window("org.crownos.Files"));
    }
}
