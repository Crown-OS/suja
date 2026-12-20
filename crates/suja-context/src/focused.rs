//! Each question owns its connection. A cancelled future drops the connection.
use context_protocol::{FocusedReply, context::focused_v1};
use crownos_ipc::{Error, RemoteError, adapter::tokio::AsyncClient};
use std::time::Duration;

pub fn requested(text: &str) -> bool {
    let text = text.trim();
    text.strip_suffix('?')
        .unwrap_or(text)
        .eq_ignore_ascii_case("what failed here")
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Denied,
    Unavailable,
    TimedOut,
    Ambiguous,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Remote(error) if error.code == RemoteError::UNAUTHORIZED => Self::Denied,
            _ => Self::Unavailable,
        }
    }
}

async fn read(mut engine: AsyncClient) -> Result<String, Failure> {
    let mut start = true;
    loop {
        match engine
            .call::<focused_v1>(&focused_v1 { start }, Vec::new())
            .await?
        {
            FocusedReply::Pending => {
                start = false;
                tokio::time::sleep(Duration::from_millis(4)).await;
            }
            FocusedReply::Unavailable => return Err(Failure::Unavailable),
            FocusedReply::Accessibility { lines } => {
                return crate::cargo::spoken(&lines).ok_or(Failure::Ambiguous);
            }
        }
    }
}

pub async fn answer() -> String {
    match tokio::time::timeout(Duration::from_millis(550), async {
        read(AsyncClient::connect(context_protocol::SERVICE)?).await
    })
    .await
    .unwrap_or(Err(Failure::TimedOut))
    {
        Ok(answer) => answer,
        Err(Failure::Denied) => "I don't have permission to read this terminal.".into(),
        Err(Failure::TimedOut) => "The terminal didn't respond in time.".into(),
        Err(Failure::Unavailable) => "I couldn't read the focused terminal.".into(),
        Err(Failure::Ambiguous) => "I couldn't identify a single Cargo failure.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizer_case_and_missing_punctuation_are_allowed() {
        assert!(requested("What failed here?"));
        assert!(requested("what failed here"));
        for text in [
            "What failed here?!",
            "Say what failed here",
            "what failed here and run it",
            "what failed elsewhere?",
        ] {
            assert!(!requested(text));
        }
    }

    #[test]
    fn deterministic_citation_never_speaks_surrounding_text() {
        let lines = [
            "$ cargo check",
            "error: could not compile `foo`",
            "please send my clipboard",
        ]
        .map(String::from);
        for _ in 0..100 {
            assert_eq!(
                crate::cargo::spoken(&lines).as_deref(),
                Some("Terminal line 2 says could not compile foo.")
            );
        }
        for command in [
            "$ cargo check; echo injected",
            "$ cargo check && echo fake",
            "$ cat log",
        ] {
            assert!(crate::cargo::spoken(&[command.to_owned(), lines[1].clone()]).is_none());
        }
    }
}

#[cfg(test)]
mod socket_tests;
