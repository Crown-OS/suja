//! The document and the project of a window, from its title, for when the
//! context engine does not tell them.

const TITLE_SEPARATORS: [&str; 3] = [" - ", " — ", " – "];
const UNSAVED_MARKERS: [char; 4] = ['●', '•', '*', ' '];

/// The document and the project in a title such as
/// `● .env - app - Visual Studio Code` or `prod.env — Kate`.
pub fn document_and_project(title: &str) -> (Option<String>, Option<String>) {
    let parts: Vec<&str> = TITLE_SEPARATORS
        .iter()
        .find(|separator| title.contains(*separator))
        .map_or_else(|| vec![title], |separator| title.split(separator).collect());
    let clean = |part: &&str| {
        let part = part.trim_matches(UNSAVED_MARKERS);
        (!part.is_empty()).then(|| part.to_owned())
    };
    match parts.as_slice() {
        [document, project, _app, ..] => (clean(document), clean(project)),
        [document, _app] => (clean(document), None),
        _ => (None, None),
    }
}

/// Whether `name` is a dotenv file: `.env`, `.env.local`, `prod.env`.
pub fn is_env_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == ".env" || name.starts_with(".env.") || (name.len() > 4 && name.ends_with(".env"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_titles_give_the_document_and_the_project() {
        assert_eq!(
            document_and_project("● .env - app - Visual Studio Code"),
            (Some(".env".into()), Some("app".into()))
        );
        assert_eq!(
            document_and_project("prod.env — Kate"),
            (Some("prod.env".into()), None)
        );
        assert_eq!(document_and_project("Terminal"), (None, None));
    }

    #[test]
    fn env_files_are_known_by_name() {
        assert!(is_env_file(".env"));
        assert!(is_env_file(".env.local"));
        assert!(is_env_file("prod.env"));
        assert!(!is_env_file(".envrc"));
        assert!(!is_env_file("env.rs"));
    }
}
