//! Routing: a request that only opens one app or one web address takes a fixed path with no
//! model call. Every other request goes to the task agent.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    OpenApp(String),
    OpenUrl(String),
    Agent,
}

const POLITE_WORDS: &[&str] = &[
    "please", "suja", "can", "could", "would", "you", "for", "me",
];
const OPEN_VERBS: &[&str] = &["open", "launch", "start", "show"];
const URL_VERBS: &[&str] = &["open", "go to", "visit", "browse to", "navigate to"];
const LEADING_WORDS: &[&str] = &["the", "my", "up"];
const TRAILING_WORDS: &[&str] = &["app", "application", "please", "for me", "now"];
const LONGEST_APP_NAME_WORDS: usize = 3;

pub fn guidance_request(task: &str) -> bool {
    let request = task.to_lowercase();
    let request = request
        .split_whitespace()
        .skip_while(|s| POLITE_WORDS.contains(s))
        .collect::<Vec<_>>()
        .join(" ");
    [
        "where ",
        "how do ",
        "how can ",
        "show me where ",
        "show me how ",
        "guide me ",
        "point out ",
        "highlight ",
    ]
    .iter()
    .any(|prefix| request.starts_with(prefix))
}

pub fn route(task: &str) -> Route {
    let request = task.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    if request.contains(" and ") || request.contains(" then ") || request.contains(',') {
        return Route::Agent;
    }
    let words: Vec<&str> = request
        .split_whitespace()
        .skip_while(|word| POLITE_WORDS.contains(word))
        .collect();
    let request = words.join(" ");
    if let Some(target) =
        after_verb(&request, URL_VERBS).filter(|target| looks_like_address(target))
    {
        return Route::OpenUrl(target.to_owned());
    }
    match after_verb(&request, OPEN_VERBS) {
        Some(name) if !looks_like_address(name) => {
            let name = trim_words(name);
            let count = name.split_whitespace().count();
            if (1..=LONGEST_APP_NAME_WORDS).contains(&count) {
                Route::OpenApp(name)
            } else {
                Route::Agent
            }
        }
        _ => Route::Agent,
    }
}

fn after_verb<'a>(request: &'a str, verbs: &[&str]) -> Option<&'a str> {
    verbs.iter().find_map(|verb| {
        request
            .strip_prefix(verb)
            .and_then(|rest| rest.strip_prefix(' '))
            .map(str::trim)
            .filter(|rest| !rest.is_empty())
    })
}

fn looks_like_address(text: &str) -> bool {
    !text.contains(' ')
        && (text.starts_with("http://")
            || text.starts_with("https://")
            || text.split('/').next().is_some_and(|host| {
                host.contains('.') && !host.starts_with('.') && !host.ends_with('.')
            }))
}

fn trim_words(name: &str) -> String {
    let mut name = name.trim();
    loop {
        let before = name;
        for word in LEADING_WORDS {
            if let Some(rest) = name
                .strip_prefix(word)
                .and_then(|rest| rest.strip_prefix(' '))
            {
                name = rest.trim();
            }
        }
        for word in TRAILING_WORDS {
            if let Some(rest) = name
                .strip_suffix(word)
                .and_then(|rest| rest.strip_suffix(' '))
            {
                name = rest.trim();
            }
        }
        if name == before {
            return name.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_app_or_one_address_takes_the_fixed_path() {
        assert_eq!(route("Open Settings."), Route::OpenApp("settings".into()));
        assert_eq!(
            route("please launch the files app"),
            Route::OpenApp("files".into())
        );
        assert_eq!(route("open my browser"), Route::OpenApp("browser".into()));
        assert_eq!(
            route("go to github.com/crown-os"),
            Route::OpenUrl("github.com/crown-os".into())
        );
        assert_eq!(
            route("open https://example.com"),
            Route::OpenUrl("https://example.com".into())
        );
    }

    #[test]
    fn everything_else_goes_to_the_agent() {
        assert_eq!(
            route("open Settings and change the wallpaper"),
            Route::Agent
        );
        assert_eq!(
            route("open my browser, then find the dashboard"),
            Route::Agent
        );
        assert_eq!(route("click the send button"), Route::Agent);
        assert_eq!(
            route("open the page about the quarterly project dashboard"),
            Route::Agent
        );
        assert_eq!(route("go to the dashboard"), Route::Agent);
    }
}
