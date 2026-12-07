/// What one tool call of the task agent did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepOutcome {
    pub ok: bool,
    /// One line that stays in the conversation and in the report.
    pub summary: String,
    /// What the window shows now. It leaves the conversation after the next step.
    pub observation: String,
    /// The step changed something, and the desktop confirmed it.
    pub changed: bool,
    pub control: StepControl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepControl {
    Continue,
    /// Nothing ran: the user must say yes to this question first.
    NeedsConsent(String),
    Done {
        completed: bool,
        summary: String,
    },
}

impl StepOutcome {
    pub fn looked(summary: impl Into<String>, observation: impl Into<String>) -> Self {
        Self {
            ok: true,
            summary: summary.into(),
            observation: observation.into(),
            changed: false,
            control: StepControl::Continue,
        }
    }

    pub fn changed(summary: impl Into<String>, observation: impl Into<String>) -> Self {
        Self {
            changed: true,
            ..Self::looked(summary, observation)
        }
    }

    pub fn failed(summary: impl Into<String>) -> Self {
        Self {
            ok: false,
            ..Self::looked(summary, String::new())
        }
    }

    pub fn needs_consent(question: impl Into<String>) -> Self {
        let question = question.into();
        Self {
            control: StepControl::NeedsConsent(question.clone()),
            ..Self::looked(format!("Waiting for the user: {question}"), String::new())
        }
    }

    /// The text the model gets back.
    pub fn content(&self) -> String {
        if self.observation.is_empty() {
            self.summary.clone()
        } else {
            format!("{}\n{}", self.summary, self.observation)
        }
    }
}
