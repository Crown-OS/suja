//! Pills from the next actions that the context engine expects, such as the
//! step the user takes after this one most days.

use crate::pack::{ContextPack, PredictedAction};
use crate::suggestion::{Source, Suggestion};
use crate::utils::label::fit_label;

/// A prediction below this probability makes no pill.
const MIN_PROBABILITY: f32 = 0.35;

/// An action symbol, such as `visit(github.com)`, split into its name and
/// its argument.
fn parse_symbol(symbol: &str) -> (&str, Option<&str>) {
    match symbol.split_once('(') {
        Some((name, rest)) => (name, rest.strip_suffix(')').filter(|arg| !arg.is_empty())),
        None => (symbol, None),
    }
}

/// The argument of a symbol when it names one thing. The engine writes `*`
/// for any and `sensitive` for apps and sites that it does not name.
fn concrete(argument: Option<&str>) -> Option<&str> {
    argument.filter(|argument| !matches!(*argument, "*" | "sensitive"))
}

fn pill(prediction: &PredictedAction, project: Option<&str>) -> Option<Suggestion> {
    let (name, argument) = parse_symbol(&prediction.action);
    let argument = concrete(argument)?;
    let in_project =
        project.map_or_else(String::new, |project| format!(" for the project {project}"));
    let (label, task, utility) = match name {
        "visit" => (
            format!("Open {argument}"),
            format!("Open {argument} in the browser{in_project}, where I usually go next."),
            0.8,
        ),
        "run_in_terminal" => (
            format!("Run {argument}"),
            format!(
                "Run `{argument}` in a terminal{in_project}, as I usually do next. Show me the result."
            ),
            1.0,
        ),
        "open" => (
            format!("Open the {argument} file"),
            format!("Open the {argument} file{in_project} that I usually open next."),
            0.6,
        ),
        "focus" => (
            format!("Switch to {argument}"),
            format!("Bring {argument} to the front, where I usually go next."),
            0.4,
        ),
        _ => return None,
    };
    Some(Suggestion {
        label: fit_label(&label),
        task,
        secrets: Vec::new(),
        source: Source::Procedure,
        kind: format!("procedure.{name}"),
        score: prediction.probability * utility,
    })
}

pub fn suggest(pack: &ContextPack) -> Vec<Suggestion> {
    let project = pack
        .focus
        .as_ref()
        .and_then(|focus| focus.project.as_deref());
    pack.predicted_next
        .iter()
        .filter(|prediction| prediction.probability >= MIN_PROBABILITY)
        .filter_map(|prediction| pill(prediction, project))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn predicted(actions: &[(&str, f32)]) -> ContextPack {
        ContextPack {
            predicted_next: actions
                .iter()
                .map(|(action, probability)| PredictedAction {
                    action: (*action).into(),
                    probability: *probability,
                })
                .collect(),
            ..ContextPack::default()
        }
    }

    #[test]
    fn likely_actions_become_pills_and_context_symbols_do_not() {
        let pack = predicted(&[
            ("run_in_terminal(git push)", 0.6),
            ("type_burst", 0.9),
            ("visit(github.com)", 0.2),
            ("focus(*)", 0.7),
            ("visit(sensitive)", 0.8),
        ]);
        let pills = suggest(&pack);
        assert_eq!(pills.len(), 1);
        assert_eq!(pills[0].label, "Run git push");
        assert!((pills[0].score - 0.6).abs() < 1e-6);
    }
}
