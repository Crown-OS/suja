use crate::MAX_LABEL_CHARS;

/// `label`, cut at a word to fit a pill, with `…` when it was cut.
pub fn fit_label(label: &str) -> String {
    if label.chars().count() <= MAX_LABEL_CHARS {
        return label.to_owned();
    }
    let mut cut: String = label.chars().take(MAX_LABEL_CHARS - 1).collect();
    if let Some(space) = cut.rfind(' ') {
        cut.truncate(space);
    }
    format!("{}…", cut.trim_end_matches([',', ' ']))
}

/// `a`, `a and b`, `a, b and c`.
pub fn join_words<S: AsRef<str>>(words: &[S]) -> String {
    match words {
        [] => String::new(),
        [only] => only.as_ref().to_owned(),
        [rest @ .., last] => {
            let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", rest.join(", "), last.as_ref())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_labels_are_cut_at_a_word() {
        let label = fit_label("Get the OpenAI, NVIDIA, Anthropic and Hugging Face keys");
        assert!(label.chars().count() <= MAX_LABEL_CHARS);
        assert!(label.ends_with('…'));
        assert_eq!(
            fit_label("Fill 2 keys from Secrets"),
            "Fill 2 keys from Secrets"
        );
    }

    #[test]
    fn words_are_joined_like_a_sentence() {
        assert_eq!(join_words(&["OpenAI"]), "OpenAI");
        assert_eq!(join_words(&["OpenAI", "NVIDIA"]), "OpenAI and NVIDIA");
        assert_eq!(join_words(&["a", "b", "c"]), "a, b and c");
    }
}
