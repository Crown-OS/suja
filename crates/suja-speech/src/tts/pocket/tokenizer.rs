//! The SentencePiece unigram tokenizer of Pocket TTS, from `vocab.json` (piece to id) and
//! `token_scores.json` (piece to log probability), as sherpa-onnx runs it: spaces become
//! `▁`, the text starts with `▁`, and the pieces are the most probable split of the bytes.
//! A byte that no piece covers becomes its `<0xNN>` piece.

use std::collections::HashMap;
use std::path::Path;

use crate::error::SpeechError;

const WORD_START: &str = "\u{2581}";
const IMPOSSIBLE: f32 = -1e30;

pub struct Tokenizer {
    /// Piece bytes to id and score.
    pieces: HashMap<Vec<u8>, (i64, f32)>,
    longest_piece: usize,
    bytes: [(i64, f32); 256],
}

impl Tokenizer {
    pub fn load(vocabulary: &Path, scores: &Path) -> Result<Self, SpeechError> {
        let ids: HashMap<String, i64> = read_json(vocabulary)?;
        let scores: HashMap<String, f32> = read_json(scores)?;
        Ok(Self::new(&ids, &scores))
    }

    pub fn new(ids: &HashMap<String, i64>, scores: &HashMap<String, f32>) -> Self {
        let score_of = |piece: &str| scores.get(piece).copied().unwrap_or(0.0);
        let pieces: HashMap<Vec<u8>, (i64, f32)> = ids
            .iter()
            .map(|(piece, id)| (piece.as_bytes().to_vec(), (*id, score_of(piece))))
            .collect();
        let longest_piece = pieces.keys().map(Vec::len).max().unwrap_or(0);
        let mut bytes = [(-1, IMPOSSIBLE); 256];
        for (byte, entry) in bytes.iter_mut().enumerate() {
            let piece = format!("<0x{byte:02X}>");
            if let Some(id) = ids.get(&piece) {
                *entry = (*id, score_of(&piece));
            }
        }
        Self {
            pieces,
            longest_piece,
            bytes,
        }
    }

    pub fn encode(&self, input: &str) -> Vec<i64> {
        let mut text = input.replace(' ', WORD_START);
        if !text.starts_with(WORD_START) {
            text.insert_str(0, WORD_START);
        }
        let text = text.as_bytes();
        let length = text.len();
        let mut best = vec![IMPOSSIBLE; length + 1];
        let mut next = vec![0usize; length + 1];
        let mut piece_id = vec![-1i64; length + 1];
        best[length] = 0.0;
        for start in (0..length).rev() {
            let mut found = false;
            for end in start + 1..=(start + self.longest_piece).min(length) {
                let Some((id, score)) = self.pieces.get(&text[start..end]) else {
                    continue;
                };
                let total = score + best[end];
                if total > best[start] {
                    best[start] = total;
                    next[start] = end;
                    piece_id[start] = *id;
                    found = true;
                }
            }
            if !found {
                let (id, score) = self.bytes[usize::from(text[start])];
                best[start] = score + best[start + 1];
                next[start] = start + 1;
                piece_id[start] = id;
            }
        }
        let mut ids = Vec::new();
        let mut position = 0;
        while position < length {
            let id = piece_id[position];
            if next[position] <= position || id < 0 {
                break;
            }
            ids.push(id);
            position = next[position];
        }
        ids
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, SpeechError> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| SpeechError::MissingModel(format!("{}: {error}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|error| SpeechError::Runtime(format!("{}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokenizer() -> Tokenizer {
        let entries = [
            ("\u{2581}", 1, -5.0),
            ("\u{2581}he", 2, -3.0),
            ("llo", 3, -3.0),
            ("\u{2581}hello", 4, -4.0),
            ("l", 5, -6.0),
            ("o", 6, -6.0),
            ("<0x21>", 7, -10.0),
            ("\u{2581}world", 8, -4.0),
        ];
        let ids = entries
            .iter()
            .map(|(p, id, _)| ((*p).to_owned(), *id))
            .collect();
        let scores = entries
            .iter()
            .map(|(p, _, s)| ((*p).to_owned(), *s))
            .collect();
        Tokenizer::new(&ids, &scores)
    }

    #[test]
    fn the_most_probable_split_wins() {
        assert_eq!(tokenizer().encode("hello"), [4]);
    }

    #[test]
    fn words_get_a_start_mark_and_unknown_bytes_fall_back() {
        assert_eq!(tokenizer().encode("hello world!"), [4, 8, 7]);
    }
}
