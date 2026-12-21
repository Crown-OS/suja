use std::fmt::Write as _;

use suja_tools::ToolOutcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    Completed,
    NotCompleted,
    /// The user pressed Stop on the agent workspace.
    Stopped,
    /// The user cancelled the turn in Suja.
    Cancelled,
    OutOfSteps,
    OutOfTime,
    Failed(String),
}

impl TaskStatus {
    fn words(&self) -> String {
        match self {
            Self::Completed => "completed".to_owned(),
            Self::NotCompleted => "not completed".to_owned(),
            Self::Stopped => "stopped by the user".to_owned(),
            Self::Cancelled => "cancelled by the user".to_owned(),
            Self::OutOfSteps => "not completed: it used all its steps".to_owned(),
            Self::OutOfTime => "not completed: it ran out of time".to_owned(),
            Self::Failed(reason) => format!("failed: {reason}"),
        }
    }
}

/// What a desktop task did, built from tool results and not from the model's claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub status: TaskStatus,
    /// The task agent's own summary. Only `actions` is confirmed.
    pub summary: String,
    pub actions: Vec<String>,
    pub problems: Vec<String>,
}

impl Report {
    pub fn outcome(&self) -> ToolOutcome {
        let mut detail = format!("Desktop task {}.\n", self.status.words());
        if !self.summary.is_empty() {
            let _ = writeln!(
                detail,
                "The desktop agent's summary (check it against the confirmed actions): {}",
                self.summary
            );
        }
        detail.push_str("Actions that the desktop confirmed:\n");
        if self.actions.is_empty() {
            detail.push_str("- none\n");
        }
        for action in &self.actions {
            let _ = writeln!(detail, "- {action}");
        }
        if self.status == TaskStatus::Completed
            && self.actions.is_empty()
            && !self.summary.is_empty()
        {
            detail.push_str(
                "No edits were independently confirmed. The completion check found that what the desktop agent read backs up its summary.\n",
            );
        }
        if !self.problems.is_empty() {
            detail.push_str("Problems:\n");
            for problem in &self.problems {
                let _ = writeln!(detail, "- {problem}");
            }
        }
        detail.push_str(
            "Tell the user briefly what was done and what was not. Say that something was done only if it is in the confirmed actions.",
        );
        ToolOutcome {
            ok: self.status == TaskStatus::Completed,
            spoken_summary: format!("Desktop task {}", self.status.words()),
            detail_for_model: detail,
            needs_confirmation: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_confirmed_actions_count_as_done() {
        let report = Report {
            status: TaskStatus::NotCompleted,
            summary: "I changed the wallpaper".into(),
            actions: Vec::new(),
            problems: vec!["click: no element is named \"Wallpaper\"".into()],
        };
        let outcome = report.outcome();
        assert!(!outcome.ok);
        assert!(
            outcome
                .detail_for_model
                .contains("Actions that the desktop confirmed:\n- none")
        );
        assert!(outcome.detail_for_model.contains("Problems:"));
    }

    #[test]
    fn a_checked_answer_is_marked_as_read() {
        let report = Report {
            status: TaskStatus::Completed,
            summary: "Settings and Files are open.".into(),
            actions: Vec::new(),
            problems: Vec::new(),
        };
        let outcome = report.outcome();
        assert!(outcome.ok);
        assert!(outcome.detail_for_model.contains("backs up its summary"));
    }
}
