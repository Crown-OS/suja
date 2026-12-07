/// The program and arguments of a desktop entry's `Exec` line, without its field codes.
pub fn command_words(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quoted = false;
    let mut characters = exec.chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => {
                quoted = !quoted;
                in_word = true;
            }
            '\\' if quoted => {
                if let Some(escaped) = characters.next() {
                    word.push(escaped);
                }
            }
            '%' => match characters.next() {
                Some('%') => word.push('%'),
                Some(_) | None => in_word = in_word || !word.is_empty(),
            },
            whitespace if whitespace.is_whitespace() && !quoted => {
                if in_word || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                in_word = false;
            }
            other => {
                word.push(other);
                in_word = true;
            }
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words.retain(|word| !word.is_empty());
    words
}

#[cfg(test)]
mod tests {
    use super::command_words;

    #[test]
    fn field_codes_go_and_quotes_keep_spaces() {
        assert_eq!(
            command_words(r#"/opt/google/chrome/chrome --flag %U"#),
            ["/opt/google/chrome/chrome", "--flag"]
        );
        assert_eq!(
            command_words(r#""/opt/My App/run" --name "a \"b\"" 100%%"#),
            ["/opt/My App/run", "--name", "a \"b\"", "100%"]
        );
    }
}
