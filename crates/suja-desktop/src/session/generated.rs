//! Adapt the shared computer-use catalog to Suja's approval and reporting loop.

use crownos_computer_use_protocol::ActOutcome;
use crownos_ui_elements::{
    Action, Source,
    catalog::{Definition, unique},
};
use serde::Deserialize;
use serde_json::json;
use suja_model::{ToolCall, ToolSpec};

use super::DesktopSession;
use crate::guard::{Intent, consent_question};
use crate::{DesktopError, step::StepOutcome};

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    #[default]
    Locate,
    Activate,
    TypeText,
    Highlight,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    window: String,
    name: String,
    #[serde(default)]
    operation: Operation,
    text: Option<String>,
    expected_name: Option<String>,
}

fn spec(name: String, definition: Definition, edit: bool) -> ToolSpec {
    let mut operations = vec!["locate"];
    if definition.source == Source::Browser || !edit {
        operations.push("highlight");
    }
    if edit {
        operations.push(if definition.editable() {
            "type_text"
        } else {
            "activate"
        });
    }
    let mut parameters = json!({"type":"object","additionalProperties":false,"required":["window","name"],
        "properties":{"window":{"type":"string","minLength":1},"name":{"type":"string","minLength":1},
        "operation":{"type":"string","enum":operations,"default":"locate"}}});
    if edit && definition.editable() {
        parameters["properties"]["text"] = json!({"type":"string","minLength":1,"description":"Fill an empty field only. Never supply a secret."});
    }
    if edit && !definition.editable() {
        parameters["properties"]["expected_name"] = json!({"type":"string","minLength":1,"description":"Exact accessible label expected to appear after activation. It must be absent now."});
    }
    ToolSpec {
        name,
        description: format!(
            "Find one {} by exact accessible name and window ID. Verify any edit.",
            definition.role
        ),
        parameters,
    }
}

impl DesktopSession {
    pub(super) fn discover(&mut self, snapshot: &crownos_ui_elements::Snapshot, private: bool) {
        self.generated = self
            .catalog
            .discover(&snapshot.elements)
            .into_iter()
            .filter_map(|name| {
                self.catalog
                    .tools
                    .get(&name)
                    .map(|d| spec(name, *d, private && !self.guide))
            })
            .collect();
    }

    pub(crate) fn specs(&self, base: &[ToolSpec]) -> std::sync::Arc<[ToolSpec]> {
        base.iter()
            .filter(|tool| !self.guide || guidance(&tool.name))
            .chain(&self.generated)
            .cloned()
            .collect()
    }

    pub(super) async fn generated_call(
        &mut self,
        call: &ToolCall,
        approved: bool,
    ) -> Result<StepOutcome, DesktopError> {
        let input: Input = serde_json::from_value(call.arguments.clone())
            .map_err(|e| DesktopError::Daemon(e.to_string()))?;
        self.catalog.refresh();
        let Some(definition) = self.catalog.tools.get(&call.name).copied() else {
            return Ok(StepOutcome::failed(
                "Read the window to discover its controls.",
            ));
        };
        if input.window.trim().is_empty()
            || input.name.trim().is_empty()
            || input.expected_name.as_ref().is_some_and(|name| {
                name.trim().is_empty() || !matches!(input.operation, Operation::Activate)
            })
            || input.text.is_some() && !matches!(input.operation, Operation::TypeText)
        {
            return Ok(StepOutcome::failed("Check the window, name and operation."));
        }
        let window = self.resolve_window(Some(&input.window)).await?;
        if window.identifier != input.window {
            return Ok(StepOutcome::failed("Use an exact window ID."));
        }
        let view = self.take_view(&window).await?;
        if input
            .expected_name
            .as_ref()
            .is_some_and(|name| view.elements.iter().any(|e| &e.name == name))
        {
            return Ok(StepOutcome::failed(
                "The expected label is already present. Check the result before acting.",
            ));
        }
        let element = match unique(&view.elements, definition, &input.name) {
            Ok(element) => element.clone(),
            Err(reason) => return Ok(StepOutcome::failed(reason)),
        };
        let private = window.state.agent_workspace && !self.guide;
        let (action, intent) = match input.operation {
            Operation::Locate => {
                let bounds = (!element.bounds.is_empty()).then_some(element.bounds);
                let coordinates = if element.source == Source::Browser {
                    "viewport"
                } else {
                    "window"
                };
                return Ok(StepOutcome::looked("Located the control.",json!({"window":input.window,"ref":element.reference.to_string(),"bounds":bounds,"coordinates":coordinates}).to_string()));
            }
            Operation::Highlight => (Action::Highlight, None),
            Operation::Activate if private && !definition.editable() => {
                (Action::BackgroundActivate, Some(Intent::Click(&element)))
            }
            Operation::TypeText if private && definition.editable() => {
                let Some(text) = input.text.filter(|s| !s.is_empty()) else {
                    return Ok(StepOutcome::failed("Supply text for an empty field."));
                };
                (
                    Action::BackgroundType { text },
                    Some(Intent::Type {
                        field: &element,
                        submit: false,
                    }),
                )
            }
            _ => {
                return Ok(StepOutcome::failed(
                    "Use a supported operation. Edits require a private workspace and an edit request.",
                ));
            }
        };
        let identity = (
            window.identifier.clone(),
            window.title.clone(),
            element.source_id.clone(),
        );
        if approved && self.pending_target.take().as_ref() != Some(&identity) {
            return Ok(StepOutcome::failed(
                "The approved target changed. Read the window again.",
            ));
        }
        if !approved
            && let Some(question) = intent.as_ref().and_then(|i| consent_question(i, &window))
        {
            self.pending_target = Some(identity);
            return Ok(StepOutcome::needs_consent(question));
        }
        self.begin_action().await?;
        let outcome = self
            .client
            .act(&element.reference.to_string(), action.clone())
            .await?;
        if outcome != ActOutcome::Done {
            return Ok(StepOutcome::failed(format!(
                "Control action refused ({outcome:?}). Check the window."
            )));
        }
        match action {
            Action::Highlight => Ok(StepOutcome::looked(
                "Requested a brief control outline.",
                "",
            )),
            Action::BackgroundType { text } => {
                let tree = self.take_view(&window).await?;
                if !unique(&tree.elements, definition, &input.name).is_ok_and(|e| {
                    e.source_id == element.source_id && e.value.as_deref() == Some(text.as_str())
                }) {
                    return Ok(StepOutcome::failed(
                        "Insertion dispatched. Could not verify the exact value. Do not repeat it.",
                    ));
                }
                Ok(StepOutcome::changed(
                    "Filled the empty field and verified its value.",
                    "",
                ))
            }
            _ => {
                let observation = self.observe(&window.identifier).await?;
                if let Some(expected) = input.expected_name {
                    if self
                        .views
                        .get(&window.identifier)
                        .is_some_and(|tree| tree.elements.iter().any(|e| e.name == expected))
                    {
                        return Ok(StepOutcome::changed(
                            "The expected label appeared after activation.",
                            observation,
                        ));
                    }
                    return Ok(StepOutcome::failed(
                        "Activation dispatched. The expected label did not appear. Read the window before continuing. Do not repeat the action.",
                    ));
                }
                Ok(StepOutcome::looked(
                    "Activation dispatched. Verify the requested change before continuing.",
                    observation,
                ))
            }
        }
    }
}

pub(super) fn guidance(name: &str) -> bool {
    matches!(
        name,
        "list_windows"
            | "read_image_text"
            | "watch_window"
            | "read_window"
            | "look"
            | "ask_user"
            | "done"
    )
}
