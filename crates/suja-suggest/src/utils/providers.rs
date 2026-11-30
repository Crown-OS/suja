//! The services that well-known key names belong to, and where each one
//! issues its keys.

pub struct Provider {
    pub name: &'static str,
    pub dashboard: &'static str,
}

/// A variable name belongs to a provider when it starts with one of the
/// prefixes, such as `OPENAI_` in `OPENAI_API_KEY`.
const PROVIDERS: [(&[&str], Provider); 10] = [
    (
        &["OPENAI"],
        Provider {
            name: "OpenAI",
            dashboard: "https://platform.openai.com/api-keys",
        },
    ),
    (
        &["ANTHROPIC", "CLAUDE"],
        Provider {
            name: "Anthropic",
            dashboard: "https://console.anthropic.com/settings/keys",
        },
    ),
    (
        &["NVIDIA", "NIM", "NGC"],
        Provider {
            name: "NVIDIA",
            dashboard: "https://build.nvidia.com/settings/api-keys",
        },
    ),
    (
        &["HF", "HUGGINGFACE", "HUGGING_FACE"],
        Provider {
            name: "Hugging Face",
            dashboard: "https://huggingface.co/settings/tokens",
        },
    ),
    (
        &["GITHUB", "GH"],
        Provider {
            name: "GitHub",
            dashboard: "https://github.com/settings/tokens",
        },
    ),
    (
        &["GITLAB"],
        Provider {
            name: "GitLab",
            dashboard: "https://gitlab.com/-/user_settings/personal_access_tokens",
        },
    ),
    (
        &["GEMINI", "GOOGLE"],
        Provider {
            name: "Google",
            dashboard: "https://aistudio.google.com/apikey",
        },
    ),
    (
        &["GROQ"],
        Provider {
            name: "Groq",
            dashboard: "https://console.groq.com/keys",
        },
    ),
    (
        &["MISTRAL"],
        Provider {
            name: "Mistral",
            dashboard: "https://console.mistral.ai/api-keys",
        },
    ),
    (
        &["STRIPE"],
        Provider {
            name: "Stripe",
            dashboard: "https://dashboard.stripe.com/apikeys",
        },
    ),
];

pub fn provider_of(variable: &str) -> Option<&'static Provider> {
    let upper = variable.to_ascii_uppercase();
    PROVIDERS.iter().find_map(|(prefixes, provider)| {
        prefixes
            .iter()
            .any(|prefix| {
                upper
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
            })
            .then_some(provider)
    })
}

/// Whether a variable name holds a secret: a whole segment of the name is a
/// secret word, as in `NVIDIA_NIM_API_KEY` and not in `KEYBOARD_LAYOUT`.
pub fn is_secret_name(variable: &str) -> bool {
    const SECRET_WORDS: [&str; 8] = [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "PASS",
        "PWD",
        "CREDENTIALS",
    ];
    variable
        .to_ascii_uppercase()
        .split(['_', '.', '-'])
        .any(|segment| SECRET_WORDS.contains(&segment))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_are_known_by_the_name_prefix() {
        assert_eq!(
            provider_of("NVIDIA_NIM_API_KEY").map(|p| p.name),
            Some("NVIDIA")
        );
        assert_eq!(
            provider_of("OPENAI_API_KEY").map(|p| p.name),
            Some("OpenAI")
        );
        assert_eq!(
            provider_of("HF_TOKEN").map(|p| p.name),
            Some("Hugging Face")
        );
        assert!(provider_of("GHOST_KEY").is_none());
        assert!(provider_of("DATABASE_PASSWORD").is_none());
    }

    #[test]
    fn secret_names_need_a_whole_secret_word() {
        assert!(is_secret_name("NVIDIA_NIM_API_KEY"));
        assert!(is_secret_name("db.password"));
        assert!(!is_secret_name("KEYBOARD_LAYOUT"));
        assert!(!is_secret_name("PORT"));
    }
}
