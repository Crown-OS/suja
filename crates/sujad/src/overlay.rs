//! The state of the suggestion overlay between a press of the hotkey and the
//! user's choice. The orchestrator runs the work. This module only decides.
//!
//! - The work starts on the press, before the tap is known.
//! - A hold cancels the work and closes the overlay.
//! - A tap opens the overlay with the pills that are ready. Later pills fill
//!   the free slots. A pill that shows does not move, so a number key always
//!   picks the pill that the user sees.
//! - A tap while the overlay is open closes it.

use suja_model::CancellationToken;
use suja_proto::{OverlayClosed, SuggestionItem, SuggestionSource};
use suja_suggest::{ContextPack, MAX_SUGGESTIONS, Source, Suggestion};

/// One answer of the work of press `job`.
#[derive(Debug)]
pub enum Update {
    Fullscreen,
    Draft {
        pack: Box<ContextPack>,
        pills: Vec<Suggestion>,
        done: bool,
    },
    Refined(Vec<Suggestion>),
}

impl Update {
    /// The labels of the pills, for the log. A fullscreen window has none.
    pub fn pill_labels(&self) -> Option<Vec<&str>> {
        match self {
            Update::Fullscreen => None,
            Update::Draft { pills, .. } | Update::Refined(pills) => {
                Some(pills.iter().map(|pill| pill.label.as_str()).collect())
            }
        }
    }
}

/// What the orchestrator must send.
#[derive(Debug, PartialEq)]
pub enum Output {
    Show {
        items: Vec<SuggestionItem>,
        loading: bool,
    },
    Pills {
        items: Vec<SuggestionItem>,
        loading: bool,
    },
    Hide(OverlayClosed),
}

/// The pills that the user acted on.
#[derive(Debug)]
pub struct Outcome {
    pub pack: ContextPack,
    pub shown: Vec<Suggestion>,
    pub chosen: Option<usize>,
}

#[derive(Debug, Default)]
pub struct OverlaySession {
    job: u64,
    cancel: Option<CancellationToken>,
    shown: bool,
    /// The command line asked for the pills: send them with no overlay.
    announce: bool,
    fullscreen: bool,
    loading: bool,
    pack: ContextPack,
    pills: Vec<Suggestion>,
}

fn item(id: usize, pill: &Suggestion) -> SuggestionItem {
    SuggestionItem {
        id: u32::try_from(id).unwrap_or(u32::MAX),
        label: pill.label.clone(),
        source: match pill.source {
            Source::Rule => SuggestionSource::Rule,
            Source::Procedure => SuggestionSource::Procedure,
            Source::Model => SuggestionSource::Model,
        },
        secrets: pill.secrets.clone(),
    }
}

impl OverlaySession {
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// Starts the work of a new press. Gives its id and its cancel token.
    pub fn begin(&mut self, announce: bool) -> (u64, CancellationToken) {
        self.cancel_work();
        self.job += 1;
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        self.announce = announce;
        self.fullscreen = false;
        self.loading = true;
        self.pack = ContextPack::default();
        self.pills.clear();
        (self.job, cancel)
    }

    pub fn cancel_work(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.loading = false;
    }

    fn items(&self) -> Vec<SuggestionItem> {
        self.pills
            .iter()
            .enumerate()
            .map(|(id, pill)| item(id, pill))
            .collect()
    }

    fn pills_output(&mut self) -> Option<Output> {
        let output = (self.shown || self.announce).then(|| Output::Pills {
            items: self.items(),
            loading: self.loading,
        });
        if !self.loading {
            self.announce = false;
        }
        output
    }

    pub fn update(&mut self, job: u64, update: Update) -> Option<Output> {
        if job != self.job || self.cancel.is_none() {
            return None;
        }
        match update {
            Update::Fullscreen => {
                self.fullscreen = true;
                self.cancel_work();
                if self.shown {
                    return self
                        .close(None)
                        .map(|_| Output::Hide(OverlayClosed::Dismissed));
                }
                self.pills.clear();
                return self.pills_output();
            }
            Update::Draft { pack, pills, done } => {
                self.pack = *pack;
                self.pills = pills;
                self.loading = !done;
            }
            Update::Refined(refined) if self.shown => {
                for pill in refined {
                    if self.pills.len() == MAX_SUGGESTIONS {
                        break;
                    }
                    if !self.pills.iter().any(|shown| shown.label == pill.label) {
                        self.pills.push(pill);
                    }
                }
                self.loading = false;
            }
            Update::Refined(refined) => {
                self.pills = refined;
                self.loading = false;
            }
        }
        if !self.loading {
            self.cancel = None;
        }
        self.pills_output()
    }

    /// A tap of the hotkey.
    pub fn tap(&mut self) -> Option<(Output, Option<Outcome>)> {
        if self.shown {
            return Some((Output::Hide(OverlayClosed::Dismissed), self.close(None)));
        }
        if self.fullscreen {
            return None;
        }
        self.shown = true;
        let show = Output::Show {
            items: self.items(),
            loading: self.loading,
        };
        Some((show, None))
    }

    /// The user picked pill `id`. Gives the pill and what to learn.
    pub fn choose(&mut self, id: u32) -> Option<(Suggestion, Outcome)> {
        let index = usize::try_from(id).ok()?;
        let pill = self.pills.get(index).filter(|_| self.shown)?.clone();
        let outcome = self.close(Some(index))?;
        Some((pill, outcome))
    }

    pub fn dismiss(&mut self) -> Option<Outcome> {
        self.close(None)
    }

    /// A hold of the hotkey: the work stops and an open overlay closes.
    pub fn hold(&mut self) -> Option<Output> {
        self.cancel_work();
        self.close(None).map(|_| Output::Hide(OverlayClosed::Voice))
    }

    fn close(&mut self, chosen: Option<usize>) -> Option<Outcome> {
        if !self.shown {
            return None;
        }
        self.shown = false;
        self.cancel_work();
        Some(Outcome {
            pack: std::mem::take(&mut self.pack),
            shown: std::mem::take(&mut self.pills),
            chosen,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pill(label: &str) -> Suggestion {
        Suggestion {
            label: label.into(),
            task: format!("do {label}"),
            secrets: Vec::new(),
            source: Source::Rule,
            kind: label.into(),
            score: 0.5,
        }
    }

    fn labels(output: &Option<Output>) -> Vec<String> {
        match output {
            Some(Output::Show { items, .. } | Output::Pills { items, .. }) => {
                items.iter().map(|item| item.label.clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn draft(labels: &[&str], done: bool) -> Update {
        Update::Draft {
            pack: Box::default(),
            pills: labels.iter().map(|label| pill(label)).collect(),
            done,
        }
    }

    #[test]
    fn a_tap_shows_the_draft_and_later_pills_fill_free_slots_only() {
        let mut session = OverlaySession::default();
        let (job, _) = session.begin(false);
        assert_eq!(session.update(job, draft(&["a", "b"], false)), None);
        let shown = session.tap().map(|(output, _)| output);
        assert_eq!(labels(&shown), ["a", "b"]);
        let refined = session.update(job, Update::Refined(vec![pill("b"), pill("m"), pill("a")]));
        assert_eq!(labels(&refined), ["a", "b", "m"]);
        assert!(matches!(
            refined,
            Some(Output::Pills { loading: false, .. })
        ));
    }

    #[test]
    fn pills_before_the_tap_take_the_model_order() {
        let mut session = OverlaySession::default();
        let (job, _) = session.begin(false);
        session.update(job, draft(&["a", "b"], false));
        session.update(job, Update::Refined(vec![pill("b"), pill("a")]));
        let shown = session.tap().map(|(output, _)| output);
        assert_eq!(labels(&shown), ["b", "a"]);
    }

    #[test]
    fn choose_gives_the_shown_pill_and_closes() {
        let mut session = OverlaySession::default();
        let (job, _) = session.begin(false);
        session.update(job, draft(&["a", "b"], true));
        assert!(session.choose(0).is_none(), "nothing is shown yet");
        session.tap();
        let (chosen, outcome) = session.choose(1).unwrap_or_else(|| panic!("no pill"));
        assert_eq!(chosen.label, "b");
        assert_eq!(outcome.chosen, Some(1));
        assert!(!session.is_shown());
        assert!(session.choose(0).is_none());
    }

    #[test]
    fn a_second_tap_closes_and_a_hold_cancels() {
        let mut session = OverlaySession::default();
        let (_, cancel) = session.begin(false);
        session.tap();
        assert!(matches!(
            session.tap(),
            Some((Output::Hide(OverlayClosed::Dismissed), Some(_)))
        ));
        assert!(cancel.is_cancelled());

        let (_, cancel) = session.begin(false);
        session.tap();
        assert_eq!(session.hold(), Some(Output::Hide(OverlayClosed::Voice)));
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn fullscreen_makes_a_tap_do_nothing_and_tells_the_cli_there_are_no_pills() {
        let mut session = OverlaySession::default();
        let (job, _) = session.begin(false);
        assert_eq!(session.update(job, Update::Fullscreen), None);
        assert!(session.tap().is_none());

        let (job, _) = session.begin(true);
        assert_eq!(
            session.update(job, Update::Fullscreen),
            Some(Output::Pills {
                items: Vec::new(),
                loading: false
            })
        );
    }

    #[test]
    fn answers_of_an_old_press_are_dropped_and_the_cli_gets_pills_without_a_tap() {
        let mut session = OverlaySession::default();
        let (old, _) = session.begin(false);
        let (job, _) = session.begin(true);
        assert_eq!(session.update(old, draft(&["x"], true)), None);
        let pills = session.update(job, draft(&["a"], true));
        assert_eq!(labels(&pills), ["a"]);
        assert!(!session.is_shown());
    }
}
