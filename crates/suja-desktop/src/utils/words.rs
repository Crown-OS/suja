/// Lower-case words separated by one space, for matching names whatever their punctuation.
pub fn normalize(text: &str) -> String {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `phrase` (already normalized) is in `normalized` as whole words.
pub fn has_phrase(normalized: &str, phrase: &str) -> bool {
    !phrase.is_empty() && format!(" {normalized} ").contains(&format!(" {phrase} "))
}

/// The first of `phrases` that `text` holds as whole words.
pub fn first_phrase<'a>(text: &str, phrases: &[&'a str]) -> Option<&'a str> {
    let normalized = normalize(text);
    phrases
        .iter()
        .copied()
        .find(|phrase| has_phrase(&normalized, phrase))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_match_whole_words_only() {
        assert_eq!(first_phrase("Send message", &["send"]), Some("send"));
        assert_eq!(first_phrase("Sender settings", &["send"]), None);
        assert_eq!(
            first_phrase("Place Order!", &["place order"]),
            Some("place order")
        );
    }
}
