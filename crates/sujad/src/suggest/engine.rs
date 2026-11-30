//! The visual context engine's `context_pack`, read as suja-suggest reads a
//! pack, and the user's choices sent back to it as preferences.

use std::time::Duration;

use context_protocol::{
    AssertionSource, ContextPack as EnginePack, MemoryAssertion, MemoryKind, PackFact, context,
};
use crownos_ipc::adapter::tokio::AsyncClient;
use suja_suggest::{
    ContextPack, EnvVariable, Focus, PredictedAction, PreferenceHint, ScreenState, ValueState,
    document_and_project, is_env_file,
};

/// A pack this size answers in a few milliseconds and holds more than the
/// rules read.
const PACK_BUDGET_TOKENS: u32 = 800;
/// Without an answer by then, the pills come from the focus alone.
const PACK_TIMEOUT: Duration = Duration::from_millis(80);
const REMEMBER_TIMEOUT: Duration = Duration::from_secs(2);
const ENV_VARIABLE_FACT: &str = "uses_env_var";

/// The engine's pack, or `None` when it is not running, has not granted
/// suja the context, or is late.
pub async fn engine_pack() -> Option<EnginePack> {
    let call = async {
        let mut engine = AsyncClient::connect(context_protocol::SERVICE).ok()?;
        engine
            .call::<context::context_pack>(
                &context::context_pack {
                    budget_tokens: PACK_BUDGET_TOKENS,
                },
                Vec::new(),
            )
            .await
            .map_err(|error| tracing::debug!(%error, "no context pack"))
            .ok()
    };
    tokio::time::timeout(PACK_TIMEOUT, call)
        .await
        .ok()
        .flatten()
}

fn last_path_part(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

fn screen_state(name: &str) -> ScreenState {
    match name {
        "BuildFailed" | "CiFailed" => ScreenState::BuildFailed,
        "MergeConflict" => ScreenState::MergeConflict,
        "PullRequest" => ScreenState::PullRequest,
        _ => ScreenState::Other,
    }
}

fn env_variable(fact: &PackFact) -> Option<EnvVariable> {
    if fact.predicate != ENV_VARIABLE_FACT {
        return None;
    }
    let value = match fact.value.as_deref() {
        Some("empty") => ValueState::Empty,
        Some("set") => ValueState::Set,
        _ => return None,
    };
    Some(EnvVariable {
        name: fact.object.clone(),
        value,
    })
}

fn focus(pack: &EnginePack) -> Option<Focus> {
    let focus = pack.context.focus.as_ref()?;
    let (scheme, key) = focus.doc_key.split_once(':').unwrap_or(("", ""));
    let (title_document, title_project) = document_and_project(&focus.title);
    let document = match scheme {
        "file" => Some(last_path_part(key).to_owned()),
        _ => title_document,
    };
    let project = pack
        .project
        .as_deref()
        .or(focus.project.as_deref())
        .map(|root| last_path_part(root).to_owned())
        .or(title_project);
    Some(Focus {
        app_id: focus.app.app_id.clone(),
        title: focus.title.clone(),
        document,
        project,
        url: (scheme == "url").then(|| key.to_owned()),
    })
}

/// The engine's pack as suja-suggest reads it. The variables of the
/// project's env files count only while one is focused or the engine sees
/// missing keys, so the env pills do not follow the user into every file.
pub fn from_engine(pack: &EnginePack) -> ContextPack {
    let focus = focus(pack);
    let env_focused = focus
        .as_ref()
        .and_then(|focus| focus.document.as_deref())
        .is_some_and(is_env_file)
        || pack
            .screen_states
            .iter()
            .any(|state| state == "EnvMissingKeys");
    ContextPack {
        focus,
        screen_lines: pack
            .screen_text
            .iter()
            .map(|line| line.text.clone())
            .collect(),
        env_variables: if env_focused {
            pack.facts.iter().filter_map(env_variable).collect()
        } else {
            Vec::new()
        },
        screen_states: pack
            .screen_states
            .iter()
            .map(|state| screen_state(state))
            .collect(),
        recent_actions: pack
            .recent_actions
            .iter()
            .rev()
            .map(|action| action.action.clone())
            .collect(),
        predicted_next: pack
            .predicted_next
            .iter()
            .map(|prediction| PredictedAction {
                action: prediction.action.clone(),
                probability: prediction.probability,
            })
            .collect(),
        preference_hints: pack
            .preferences
            .iter()
            .map(|preference| PreferenceHint {
                kind: preference.action.clone(),
                mean: preference.mean as f32,
                hidden: preference.hidden,
            })
            .collect(),
        project_key: pack.project.clone(),
    }
}

/// What the user did with a pill, in the engine's words.
#[derive(Clone, Copy, Debug)]
pub enum Choice {
    Picked,
    Ignored,
}

impl Choice {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Picked => "picked",
            Self::Ignored => "ignored",
        }
    }
}

/// Tells the engine what the user did with the pill of `kind`. It does not
/// wait long: a lost preference costs less than a slow overlay.
pub async fn remember(kind: String, project: Option<String>, choice: Choice) {
    let call = async {
        let mut engine = AsyncClient::connect(context_protocol::SERVICE).ok()?;
        engine
            .call::<context::remember>(
                &context::remember {
                    assertion: MemoryAssertion {
                        kind: MemoryKind::Preference,
                        project,
                        key: kind,
                        value: choice.as_str().to_owned(),
                        source: AssertionSource::User,
                    },
                },
                Vec::new(),
            )
            .await
            .map_err(|error| tracing::debug!(%error, "preference not stored"))
            .ok()
    };
    let _ = tokio::time::timeout(REMEMBER_TIMEOUT, call).await;
}

#[cfg(test)]
mod tests {
    use context_protocol::{CurrentContext, FocusView, PackAction, PackLine, Timestamp, Trust};

    use super::*;

    fn engine_pack(doc_key: &str, facts: Vec<PackFact>) -> EnginePack {
        let focus: FocusView = serde_json::from_value(serde_json::json!({
            "app": { "app_key": "code", "app_id": "code", "name": "Code" },
            "title": ".env - app - Visual Studio Code",
            "doc_key": doc_key,
            "project": "/home/user/app"
        }))
        .unwrap_or_else(|error| panic!("focus: {error}"));
        EnginePack {
            context: CurrentContext {
                t: Timestamp(0),
                focus: Some(focus),
                activity: None,
                episode: None,
                recent_documents: Vec::new(),
                open_documents: 0,
                observing: true,
            },
            project: Some("/home/user/app".into()),
            screen_states: vec!["EnvMissingKeys".into()],
            predicted_next: Vec::new(),
            recent_actions: vec![
                PackAction {
                    action: "focus(code)".into(),
                    seconds_ago: 5,
                },
                PackAction {
                    action: "open(env)".into(),
                    seconds_ago: 60,
                },
            ],
            facts,
            preferences: Vec::new(),
            screen_text: vec![PackLine {
                text: "OPENAI_API_KEY=<empty>".into(),
                source: "a11y".into(),
                trust: Trust::UntrustedScreen,
            }],
            related: Vec::new(),
            truncated: false,
        }
    }

    fn fact(name: &str, value: &str) -> PackFact {
        PackFact {
            predicate: ENV_VARIABLE_FACT.into(),
            object: name.into(),
            value: Some(value.into()),
            confidence: 1.0,
            trust: Trust::Trusted,
        }
    }

    #[test]
    fn the_engine_pack_gives_the_env_names_the_file_and_the_project() {
        let pack = from_engine(&engine_pack(
            "file:/home/user/app/.env",
            vec![fact("OPENAI_API_KEY", "empty"), fact("PORT", "set")],
        ));
        assert_eq!(pack.document(), Some(".env"));
        assert_eq!(
            pack.focus
                .as_ref()
                .and_then(|focus| focus.project.as_deref()),
            Some("app")
        );
        assert_eq!(
            pack.env_variables,
            [
                EnvVariable {
                    name: "OPENAI_API_KEY".into(),
                    value: ValueState::Empty
                },
                EnvVariable {
                    name: "PORT".into(),
                    value: ValueState::Set
                },
            ]
        );
        assert_eq!(pack.recent_actions, ["open(env)", "focus(code)"]);
        assert_eq!(pack.screen_lines, ["OPENAI_API_KEY=<empty>"]);
    }

    /// A pack that crown-contextd made in a nested session, with a gedit
    /// window on a `.env` file (paths made general).
    const NESTED_PACK: &str = include_str!("../../tests/fixtures/engine_pack_env.json");

    fn first_labels(vault: &[&str]) -> Vec<String> {
        let engine_pack: EnginePack =
            serde_json::from_str(NESTED_PACK).unwrap_or_else(|error| panic!("fixture: {error}"));
        let pack = from_engine(&engine_pack);
        let vault = vault.iter().map(|name| (*name).to_owned()).collect();
        suja_suggest::suggest(
            &pack,
            &vault,
            &suja_suggest::Preferences::default(),
            std::time::Instant::now(),
        )
        .into_iter()
        .map(|pill| pill.label)
        .collect()
    }

    #[test]
    fn a_real_engine_pack_gives_pills_that_name_the_keys() {
        assert_eq!(
            first_labels(&[]),
            [
                "Get Anthropic keys from the dashboard",
                "Save 3 keys to Secrets"
            ]
        );
        assert_eq!(
            first_labels(&["ANTHROPIC_API_KEY", "GITHUB_TOKEN"]),
            [
                "Fill ANTHROPIC_API_KEY from Secrets",
                "Save 2 keys to Secrets"
            ]
        );
    }

    #[test]
    fn a_real_engine_pack_gives_the_document_and_the_project() {
        let engine_pack: EnginePack =
            serde_json::from_str(NESTED_PACK).unwrap_or_else(|error| panic!("fixture: {error}"));
        let pack = from_engine(&engine_pack);
        assert_eq!(pack.document(), Some(".env"));
        assert_eq!(
            pack.focus.and_then(|focus| focus.project).as_deref(),
            Some("project")
        );
        assert_eq!(pack.project_key.as_deref(), Some("/home/user/project"));
    }
}
