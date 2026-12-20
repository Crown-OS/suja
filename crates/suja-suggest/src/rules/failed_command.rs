//! A command or a build that failed: explain the error and fix it.

use crate::pack::{ContextPack, ScreenState};
use crate::rules::RuleInput;
use crate::suggestion::{Source, Suggestion};

const TERMINALS: [&str; 8] = [
    "kitty",
    "foot",
    "alacritty",
    "wezterm",
    "ghostty",
    "konsole",
    "terminal",
    "paneflow",
];

/// Lines that show a failure, matched at the start of the line after spaces.
const ERROR_STARTS: [&str; 8] = [
    "error:",
    "error[",
    "fatal:",
    "traceback (most recent call last)",
    "failed",
    "panicked at",
    "npm err!",
    "segmentation fault",
];

const ERROR_PARTS: [&str; 3] = [": command not found", "exited with code", "build failed"];

pub fn is_terminal(app_id: &str) -> bool {
    let app_id = app_id.to_ascii_lowercase();
    TERMINALS.iter().any(|terminal| app_id.contains(terminal))
}

fn shows_an_error(pack: &ContextPack) -> bool {
    pack.screen_lines.iter().rev().take(40).any(|line| {
        let line = line.trim_start().to_ascii_lowercase();
        ERROR_STARTS.iter().any(|start| line.starts_with(start))
            || ERROR_PARTS.iter().any(|part| line.contains(part))
    })
}

pub fn suggest(input: &RuleInput<'_>) -> Vec<Suggestion> {
    let pack = input.pack;
    let failed = pack.has_state(ScreenState::CommandFailed)
        || pack.has_state(ScreenState::BuildFailed)
        || (is_terminal(pack.app_id()) && shows_an_error(pack));
    if !failed {
        return Vec::new();
    }
    let project = pack
        .focus
        .as_ref()
        .and_then(|focus| focus.project.as_deref())
        .map_or_else(String::new, |project| format!(" in the project {project}"));
    vec![Suggestion {
        label: "Explain and fix this error".into(),
        task: format!(
            "The last command{project} failed. Read the error in the focused window, find the \
             cause, fix it with the smallest change, and run the command again to check. \
             Tell me what was wrong in one sentence."
        ),
        secrets: Vec::new(),
        source: Source::Rule,
        kind: "terminal.fix_error".into(),
        // An error on the screen outranks a habit such as the usual push.
        score: 0.85,
    }]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::pack::Focus;

    fn terminal(lines: &[&str]) -> ContextPack {
        ContextPack {
            focus: Some(Focus {
                app_id: "kitty".into(),
                ..Focus::default()
            }),
            screen_lines: lines.iter().map(|line| (*line).into()).collect(),
            ..ContextPack::default()
        }
    }

    fn run(pack: &ContextPack) -> Vec<Suggestion> {
        suggest(&RuleInput {
            pack,
            vault_names: &BTreeSet::new(),
        })
    }

    #[test]
    fn a_compiler_error_in_a_terminal_gets_a_fix() {
        let pack = terminal(&["$ cargo build", "error[E0425]: cannot find value `x`"]);
        assert_eq!(run(&pack).len(), 1);
    }

    #[test]
    fn a_clean_terminal_gets_nothing() {
        assert!(run(&terminal(&["$ ls", "Cargo.toml  src"])).is_empty());
    }

    #[test]
    fn an_error_in_an_editor_needs_the_engine_state() {
        let mut pack = terminal(&["error: this is prose about errors"]);
        if let Some(focus) = pack.focus.as_mut() {
            focus.app_id = "code".into();
        }
        assert!(run(&pack).is_empty());
        pack.screen_states.push(ScreenState::BuildFailed);
        assert_eq!(run(&pack).len(), 1);
    }
}
