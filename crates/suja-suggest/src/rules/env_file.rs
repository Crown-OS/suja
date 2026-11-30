//! An open environment file: fill its empty keys from the secrets manager,
//! get the missing ones from their dashboards, or move the keys that are
//! written in the file into the secrets manager.

use crate::pack::{EnvVariable, ValueState};
use crate::rules::RuleInput;
use crate::suggestion::{Source, Suggestion};
use crate::utils::document::is_env_file;
use crate::utils::label::{fit_label, join_words};
use crate::utils::providers::{is_secret_name, provider_of};

/// How the agent must handle every value, in each task of this rule.
const VALUE_RULE: &str = "Never read, print, log or repeat a secret value. Get and type values \
only through the crownos-secrets tools, by name.";

pub fn suggest(input: &RuleInput<'_>) -> Vec<Suggestion> {
    let pack = input.pack;
    let document = pack.document().filter(|name| is_env_file(name));
    if document.is_none() && pack.env_variables.is_empty() {
        return Vec::new();
    }
    let place = place(document, pack.app_id());
    let in_vault = |variable: &&EnvVariable| input.vault_names.contains(&variable.name);
    let secret_like = |variable: &&EnvVariable| is_secret_name(&variable.name);

    let empty: Vec<&EnvVariable> = pack
        .env_variables
        .iter()
        .filter(|variable| variable.value == ValueState::Empty)
        .collect();
    let (fillable, missing): (Vec<&EnvVariable>, Vec<&EnvVariable>) =
        empty.iter().copied().partition(in_vault);
    let missing: Vec<&EnvVariable> = missing.into_iter().filter(secret_like).collect();
    let unsaved: Vec<&EnvVariable> = pack
        .env_variables
        .iter()
        .filter(|variable| variable.value == ValueState::Set)
        .filter(secret_like)
        .filter(|variable| !in_vault(variable))
        .collect();

    let mut suggestions = Vec::new();
    if !fillable.is_empty() {
        suggestions.push(fill_from_secrets(&fillable, &place));
    }
    if !missing.is_empty() {
        suggestions.push(get_from_dashboards(&missing, &place));
    }
    if !unsaved.is_empty() {
        suggestions.push(save_to_secrets(&unsaved, &place));
    }
    if pack.env_variables.is_empty() {
        suggestions.push(fill_unknown_from_secrets(&place));
    }
    suggestions
}

fn place(document: Option<&str>, app_id: &str) -> String {
    match (document, app_id) {
        (Some(document), "") => format!("the file {document}"),
        (Some(document), app) => format!("the file {document} that is open in {app}"),
        (None, _) => "the environment file that is open".to_owned(),
    }
}

fn names(variables: &[&EnvVariable]) -> Vec<String> {
    variables
        .iter()
        .map(|variable| variable.name.clone())
        .collect()
}

fn fill_from_secrets(variables: &[&EnvVariable], place: &str) -> Suggestion {
    let names = names(variables);
    Suggestion {
        label: fit_label(&match variables {
            [only] => format!("Fill {} from Secrets", only.name),
            _ => format!("Fill {} keys from Secrets", variables.len()),
        }),
        task: format!(
            "In {place}, fill these empty variables with the secrets of the same name: {}. \
             Put the cursor after each `=` and type the value with the crownos-secrets type tool. \
             Save the file. {VALUE_RULE}",
            names.join(", ")
        ),
        secrets: names,
        source: Source::Rule,
        kind: "env_file.fill_from_secrets".into(),
        score: 0.9,
    }
}

fn get_from_dashboards(variables: &[&EnvVariable], place: &str) -> Suggestion {
    let names = names(variables);
    let dashboards: Vec<String> = variables
        .iter()
        .map(|variable| match provider_of(&variable.name) {
            Some(provider) => format!("{} for {}", provider.dashboard, variable.name),
            None => format!("the dashboard of the service that issues {}", variable.name),
        })
        .collect();
    let providers: Option<Vec<&str>> = variables
        .iter()
        .map(|variable| provider_of(&variable.name).map(|provider| provider.name))
        .collect();
    let label = match providers {
        Some(providers) => {
            let mut unique: Vec<&str> = Vec::new();
            for provider in providers {
                if !unique.contains(&provider) {
                    unique.push(provider);
                }
            }
            match unique.as_slice() {
                [only] => format!("Get {only} keys from the dashboard"),
                _ => format!("Get {} keys", join_words(&unique)),
            }
        }
        None => format!("Get {} from the dashboards", join_words(&names)),
    };
    Suggestion {
        label: fit_label(&label),
        task: format!(
            "Get the keys for {} from their dashboards: {}. Use the browser in the agent workspace. \
             If I must log in, use a saved login through crownos-secrets, or stop and ask me. \
             Ask me before you create a new key. Save each key into the secrets manager under the \
             variable name with the save-secret tool, then fill the variables in {place}. {VALUE_RULE}",
            names.join(", "),
            dashboards.join("; ")
        ),
        secrets: names,
        source: Source::Rule,
        kind: "env_file.get_from_dashboards".into(),
        score: 0.8,
    }
}

fn save_to_secrets(variables: &[&EnvVariable], place: &str) -> Suggestion {
    let names = names(variables);
    let label = match variables {
        [only] => format!("Save {} to Secrets", only.name),
        _ => format!("Save {} keys to Secrets", variables.len()),
    };
    Suggestion {
        label: fit_label(&label),
        task: format!(
            "Move the keys in {place} into the secrets manager: {}. Save each one under its \
             variable name with the save-secret tool, which reads the value from the file itself. \
             Do not change the file. {VALUE_RULE}",
            names.join(", ")
        ),
        secrets: names,
        source: Source::Rule,
        kind: "env_file.save_to_secrets".into(),
        score: 0.5,
    }
}

fn fill_unknown_from_secrets(place: &str) -> Suggestion {
    Suggestion {
        label: "Fill this file's keys from Secrets".into(),
        task: format!(
            "In {place}, find the empty variables that hold keys, tokens or passwords. For each \
             one that has a secret of the same name, type the value with the crownos-secrets type \
             tool. Tell me which ones have no secret. {VALUE_RULE}"
        ),
        secrets: Vec::new(),
        source: Source::Rule,
        kind: "env_file.fill_from_secrets".into(),
        score: 0.6,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::pack::{ContextPack, Focus};

    fn env_pack(variables: &[(&str, ValueState)]) -> ContextPack {
        ContextPack {
            focus: Some(Focus {
                app_id: "code".into(),
                title: ".env - app - Visual Studio Code".into(),
                document: Some(".env".into()),
                project: Some("app".into()),
                url: None,
            }),
            env_variables: variables
                .iter()
                .map(|(name, value)| EnvVariable {
                    name: (*name).into(),
                    value: *value,
                })
                .collect(),
            ..ContextPack::default()
        }
    }

    fn run(pack: &ContextPack, vault: &[&str]) -> Vec<Suggestion> {
        let vault_names: BTreeSet<String> = vault.iter().map(|name| (*name).into()).collect();
        suggest(&RuleInput {
            pack,
            vault_names: &vault_names,
        })
    }

    #[test]
    fn empty_keys_in_the_vault_are_filled_and_the_others_come_from_dashboards() {
        let pack = env_pack(&[
            ("NVIDIA_NIM_API_KEY", ValueState::Empty),
            ("OPENAI_API_KEY", ValueState::Empty),
            ("PORT", ValueState::Empty),
        ]);
        let suggestions = run(&pack, &["OPENAI_API_KEY"]);
        let labels: Vec<&str> = suggestions.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Fill OPENAI_API_KEY from Secrets",
                "Get NVIDIA keys from the dashboard"
            ]
        );
        assert_eq!(suggestions[1].secrets, ["NVIDIA_NIM_API_KEY"]);
        assert!(suggestions[1].task.contains("build.nvidia.com"));
    }

    #[test]
    fn keys_written_in_the_file_can_move_into_the_vault() {
        let pack = env_pack(&[
            ("OPENAI_API_KEY", ValueState::Set),
            ("PORT", ValueState::Set),
        ]);
        let suggestions = run(&pack, &[]);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].label, "Save OPENAI_API_KEY to Secrets");
    }

    #[test]
    fn an_env_file_with_no_known_names_still_gets_a_pill() {
        let suggestions = run(&env_pack(&[]), &[]);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].kind, "env_file.fill_from_secrets");
    }

    #[test]
    fn other_files_get_nothing() {
        let mut pack = env_pack(&[]);
        if let Some(focus) = pack.focus.as_mut() {
            focus.document = Some("main.rs".into());
        }
        assert!(run(&pack, &[]).is_empty());
    }

    #[test]
    fn no_task_holds_a_value() {
        let pack = env_pack(&[("OPENAI_API_KEY", ValueState::Set)]);
        for suggestion in run(&pack, &[]) {
            assert!(
                suggestion
                    .task
                    .contains("Never read, print, log or repeat a secret value")
            );
        }
    }
}
