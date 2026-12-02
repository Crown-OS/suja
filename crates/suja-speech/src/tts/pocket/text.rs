//! Cuts text into the pieces that Pocket TTS speaks one at a time, as sherpa-onnx does:
//! sentences, short ones joined, long ones split. Each piece starts with a capital letter
//! and ends with a stop; without them the model often drops the first word or garbles the
//! last one.

const MIN_PIECE_CHARACTERS: usize = 30;
const MAX_PIECE_CHARACTERS: usize = 200;

/// The pieces of `text`, ready for the model.
pub fn pieces(text: &str) -> Vec<String> {
    let sentences = merge_short(&split_sentences(text), MIN_PIECE_CHARACTERS);
    sentences
        .iter()
        .flat_map(|sentence| split_long(sentence, MAX_PIECE_CHARACTERS))
        .filter_map(|piece| prepare(&piece))
        .collect()
}

const fn ends_sentence(character: char) -> bool {
    matches!(character, '.' | '!' | '?' | '。' | '！' | '？')
}

const fn ends_chunk(character: char) -> bool {
    ends_sentence(character) || matches!(character, ',' | ';' | ':' | '，' | '；' | '：')
}

const fn is_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{0b}' | '\u{0c}')
}

const fn is_cjk(character: char) -> bool {
    matches!(character as u32,
        0x1100..=0x11FF | 0x2E80..=0xA4CF | 0xA840..=0xD7AF | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF65..=0xFFDC | 0x20000..=0x2FFFF)
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        current.push(character);
        if ends_sentence(character) {
            push_trimmed(&mut sentences, &current);
            current.clear();
        }
    }
    push_trimmed(&mut sentences, &current);
    sentences
}

fn push_trimmed(pieces: &mut Vec<String>, piece: &str) {
    let piece = trim(piece);
    if !piece.is_empty() {
        pieces.push(piece.to_owned());
    }
}

fn needs_space_between(left: &str, right: &str) -> bool {
    let (Some(last), Some(first)) = (left.chars().next_back(), right.chars().next()) else {
        return false;
    };
    if is_space(last) || is_space(first) {
        return false;
    }
    if ends_chunk(last) && !ends_chunk(first) {
        return true;
    }
    !(is_cjk(last) || is_cjk(first))
}

fn merge_short(sentences: &[String], min_characters: usize) -> Vec<String> {
    let mut merged = Vec::new();
    let mut buffer = String::new();
    for sentence in sentences {
        let piece = trim(sentence);
        if piece.is_empty() {
            continue;
        }
        if !buffer.is_empty() && needs_space_between(&buffer, piece) {
            buffer.push(' ');
        }
        buffer.push_str(piece);
        if buffer.chars().count() >= min_characters {
            push_trimmed(&mut merged, &buffer);
            buffer.clear();
        }
    }
    push_trimmed(&mut merged, &buffer);
    merged
}

fn split_long(sentence: &str, max_characters: usize) -> Vec<String> {
    let characters: Vec<char> = trim(sentence).chars().collect();
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < characters.len() {
        let end = (start + max_characters).min(characters.len());
        if end == characters.len() {
            push_trimmed(&mut pieces, &characters[start..].iter().collect::<String>());
            break;
        }
        let split = (start + 1..=end)
            .rev()
            .find_map(|index| {
                let character = characters[index - 1];
                if is_space(character) {
                    Some(index - 1)
                } else if ends_chunk(character) {
                    Some(index)
                } else {
                    None
                }
            })
            .filter(|split| *split > start)
            .unwrap_or(end);
        push_trimmed(
            &mut pieces,
            &characters[start..split].iter().collect::<String>(),
        );
        start = split;
        while start < characters.len() && is_space(characters[start]) {
            start += 1;
        }
    }
    pieces
}

/// Strips spaces, ends a piece that ends in a letter or a digit with a stop, and makes the
/// first letter a capital.
fn prepare(piece: &str) -> Option<String> {
    let piece = piece.trim();
    let mut characters = piece.chars();
    let first = characters.next()?;
    let mut prepared: String = first.to_uppercase().chain(characters).collect();
    if prepared
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
    {
        prepared.push('.');
    }
    Some(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_sentences_are_joined_and_each_piece_is_a_sentence() {
        assert_eq!(
            pieces("hi. how are you? fine thanks"),
            ["Hi. how are you? fine thanks."]
        );
    }

    #[test]
    fn long_sentences_are_split_at_spaces() {
        let sentence = "word ".repeat(60);
        let split = pieces(&sentence);
        assert!(split.len() > 1);
        assert!(
            split
                .iter()
                .all(|piece| piece.chars().count() <= MAX_PIECE_CHARACTERS + 1)
        );
        assert!(split.iter().all(|piece| piece.ends_with("word.")));
    }

    #[test]
    fn sentences_long_enough_stay_apart() {
        assert_eq!(
            pieces("The first sentence is long enough. The second one is long enough too!"),
            [
                "The first sentence is long enough.",
                "The second one is long enough too!"
            ]
        );
    }

    #[test]
    fn empty_text_gives_no_piece() {
        assert!(pieces("  ").is_empty());
    }
}
