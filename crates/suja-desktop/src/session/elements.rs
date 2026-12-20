use std::time::Duration;

use crownos_computer_use_protocol::{ActOutcome, CURSOR_OUT_OF_REACH, SecretTyping, WindowInfo};
use crownos_ui_elements::{Action, Element};
use serde_json::Value;

use super::DesktopSession;
use super::arguments::{bool_argument, number_argument, str_argument};
use crate::error::DesktopError;
use crate::guard::{Intent, consent_question};
use crate::step::StepOutcome;
use crate::utils::words::normalize;
use crate::view::{NOTHING_CHANGED, control_names, element_label, find_element};

const SCROLL_PER_PAGE: f64 = 360.0;
/// Words in the roles of elements that take text.
const TEXT_ROLE_WORDS: &[&str] = &[
    "text", "entry", "search", "combo", "edit", "document", "terminal",
];
const TYPED_SHOWN_CHARS: usize = 60;

/// Why an action did not run, in words for the model.
type Refused = String;

impl DesktopSession {
    /// The window and the element that `target` names. A ref is looked up in every view; a
    /// name in the view of the window. A name that the last view lacks is looked for again in a
    /// new view, because the window can change after the view was read.
    async fn locate(
        &mut self,
        target: &str,
        wanted_window: Option<&str>,
    ) -> Result<Result<(WindowInfo, Element), Refused>, DesktopError> {
        if target.trim().starts_with('@') {
            let target = target.split_whitespace().next().unwrap_or(target);
            let owner = self.views.iter().find_map(|(window, view)| {
                find_element(view, target)
                    .ok()
                    .map(|element| (window.clone(), element.clone()))
            });
            let Some((identifier, element)) = owner else {
                return Ok(Err(format!(
                    "{target} is not in any current view; read_window again and use a new ref"
                )));
            };
            let window = self.resolve_window(Some(&identifier)).await?;
            return Ok(Ok((window, element)));
        }
        let window = self.resolve_window(wanted_window).await?;
        if let Some(Ok(element)) = self
            .views
            .get(&window.identifier)
            .map(|view| find_element(view, target).cloned())
        {
            return Ok(Ok((window, element)));
        }
        let view = self.take_view(&window).await?;
        Ok(find_element(view, target)
            .cloned()
            .map(|element| (window, element)))
    }

    /// Acts on the element. A stale ref is found again by its role and name in a new view. An
    /// action that needs the agent's cursor moves the user's window to the agent workspace.
    async fn act_on(
        &mut self,
        window: &WindowInfo,
        element: &Element,
        action: Action,
    ) -> Result<Result<Element, Refused>, DesktopError> {
        self.begin_action().await?;
        let mut current = element.clone();
        let (mut refound, mut waited) = (false, false);
        loop {
            match self
                .client
                .act(&current.reference.to_string(), action.clone())
                .await?
            {
                ActOutcome::Done => return Ok(Ok(current)),
                ActOutcome::Failed(reason)
                    if reason == CURSOR_OUT_OF_REACH
                        && !self.moved_windows.contains(&window.identifier) =>
                {
                    tracing::info!(window = %window.identifier, "moving the window to the agent workspace");
                    self.client.make_hidden(&window.identifier).await?;
                    self.moved_windows.push(window.identifier.clone());
                    match self.find_again(window, &current).await? {
                        Some(found) => current = found,
                        None => return Ok(Err(format!("{} is gone", element_label(element)))),
                    }
                }
                ActOutcome::Stale(_) if !refound => {
                    refound = true;
                    match self.find_again(window, &current).await? {
                        Some(found) => current = found,
                        None => return Ok(Err(format!("{} is gone", element_label(element)))),
                    }
                }
                ActOutcome::RateLimited if !waited => {
                    waited = true;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                ActOutcome::Secure => {
                    return Ok(Err(
                        "the field holds a secret; use type_secret with a stored secret's name"
                            .to_owned(),
                    ));
                }
                ActOutcome::Stale(_) => {
                    return Ok(Err("the window keeps changing; read it again".to_owned()));
                }
                ActOutcome::Failed(reason) => return Ok(Err(reason)),
                other => return Ok(Err(format!("{other:?}"))),
            }
        }
    }

    /// The element in a new view of the window, by its role and name.
    async fn find_again(
        &mut self,
        window: &WindowInfo,
        element: &Element,
    ) -> Result<Option<Element>, DesktopError> {
        let view = self.take_view(window).await?;
        let wanted = normalize(&element.name);
        Ok(view
            .elements
            .iter()
            .find(|found| found.role == element.role && normalize(&found.name) == wanted)
            .cloned())
    }

    pub(super) async fn click(
        &mut self,
        arguments: &Value,
        approved: bool,
    ) -> Result<StepOutcome, DesktopError> {
        let Some(target) = str_argument(arguments, "target") else {
            return Ok(StepOutcome::failed(
                "Say which element to click: a ref or its name.",
            ));
        };
        let (window, element) = match self
            .locate(target, str_argument(arguments, "window"))
            .await?
        {
            Ok(found) => found,
            Err(refused) => return Ok(StepOutcome::failed(format!("Not clicked: {refused}."))),
        };
        if element.actions.is_empty() && element.role.is_empty() {
            let controls = self
                .views
                .get(&window.identifier)
                .map(control_names)
                .unwrap_or_default();
            return Ok(StepOutcome::failed(format!(
                "Not clicked: \"{}\" is text, not a control. The controls in the window are: {controls}",
                element.name
            )));
        }
        if !approved && let Some(question) = consent_question(&Intent::Click(&element), &window) {
            return Ok(StepOutcome::needs_consent(question));
        }
        let action = if bool_argument(arguments, "double").unwrap_or(false) {
            Action::DoubleClick
        } else {
            Action::Click
        };
        if let Err(refused) = self.act_on(&window, &element, action).await? {
            return Ok(StepOutcome::failed(format!(
                "Could not click {}: {refused}.",
                element_label(&element)
            )));
        }
        let observation = self.observe(&window.identifier).await?;
        let effect = if observation.ends_with(NOTHING_CHANGED) {
            ", but nothing in the window changed"
        } else {
            ""
        };
        Ok(StepOutcome::changed(
            format!(
                "Clicked {} in \"{}\"{effect}.",
                element_label(&element),
                window.title
            ),
            observation,
        ))
    }

    pub(super) async fn type_text(
        &mut self,
        arguments: &Value,
        approved: bool,
    ) -> Result<StepOutcome, DesktopError> {
        let text = arguments
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let submit = bool_argument(arguments, "submit").unwrap_or(false) || text.ends_with('\n');
        let text = text.trim_end_matches('\n');
        let wanted_window = str_argument(arguments, "window");
        let located = match str_argument(arguments, "target") {
            Some(target) => self.locate(target, wanted_window).await?,
            None => match self.typed_field.clone() {
                Some((identifier, field)) => {
                    let window = self.resolve_window(Some(&identifier)).await?;
                    Ok((window, field))
                }
                None => Err("say which field: give target".to_owned()),
            },
        };
        let (window, field) = match located {
            Ok(found) => found,
            Err(refused) => return Ok(StepOutcome::failed(format!("Not typed: {refused}."))),
        };
        if !is_text_field(&field) {
            return Ok(StepOutcome::failed(format!(
                "Not typed: {} is not a text field. Use click for it, or read_window to find the field.",
                element_label(&field)
            )));
        }
        if field.secure {
            return Ok(StepOutcome::failed(
                "Not typed: the field holds a secret. Use type_secret with a stored secret's name.",
            ));
        }
        let intent = Intent::Type {
            field: &field,
            submit,
        };
        if !approved && let Some(question) = consent_question(&intent, &window) {
            return Ok(StepOutcome::needs_consent(question));
        }
        let action = if bool_argument(arguments, "replace").unwrap_or(true) {
            Action::SetValue {
                value: text.to_owned(),
            }
        } else {
            Action::TypeText {
                text: text.to_owned(),
            }
        };
        let field = match self.act_on(&window, &field, action).await? {
            Ok(field) => field,
            Err(refused) => {
                return Ok(StepOutcome::failed(format!(
                    "Could not type into \"{}\": {refused}.",
                    field.name
                )));
            }
        };
        let shown: String = text.chars().take(TYPED_SHOWN_CHARS).collect();
        let field = match self.find_again(&window, &field).await? {
            Some(found) => found,
            None => field,
        };
        let mut summary = match field.value.as_deref() {
            Some(value) if !value.contains(text.trim()) => {
                return Ok(StepOutcome::failed(format!(
                    "Not typed: {shown:?} did not show up in \"{}\". This window does not take typed text from Suja.",
                    field.name
                )));
            }
            Some(_) => format!("Typed {shown:?} into \"{}\"", field.name),
            None => format!(
                "Typed {shown:?} into \"{}\" (the field does not show its text, so this is not confirmed)",
                field.name
            ),
        };
        self.typed_field = Some((window.identifier.clone(), field.clone()));
        if submit {
            let enter = Action::PressKey {
                keybind: "Enter".to_owned(),
            };
            match self.act_on(&window, &field, enter).await? {
                Ok(_) => summary.push_str(" and pressed Enter"),
                Err(refused) => summary.push_str(&format!(", but Enter failed: {refused}")),
            }
        }
        summary.push('.');
        let observation = self.observe(&window.identifier).await?;
        Ok(StepOutcome::changed(summary, observation))
    }

    pub(super) async fn press_keys(
        &mut self,
        arguments: &Value,
        approved: bool,
    ) -> Result<StepOutcome, DesktopError> {
        let Some(keys) = str_argument(arguments, "keys") else {
            return Ok(StepOutcome::failed("Say which keys to press."));
        };
        let window = self
            .resolve_window(str_argument(arguments, "window"))
            .await?;
        let field = self
            .typed_field
            .as_ref()
            .filter(|(identifier, _)| identifier == &window.identifier)
            .map(|(_, field)| field.clone());
        let intent = Intent::Keys {
            keys,
            field: field.as_ref(),
        };
        if !approved && let Some(question) = consent_question(&intent, &window) {
            return Ok(StepOutcome::needs_consent(question));
        }
        let receiver = match field {
            Some(field) => field,
            None => {
                let view = self.take_view(&window).await?;
                match view.elements.first() {
                    Some(element) => element.clone(),
                    None => {
                        return Ok(StepOutcome::failed(
                            "The window has no element to send keys to.",
                        ));
                    }
                }
            }
        };
        let action = Action::PressKey {
            keybind: keys.to_owned(),
        };
        if let Err(refused) = self.act_on(&window, &receiver, action).await? {
            return Ok(StepOutcome::failed(format!(
                "Could not press {keys}: {refused}."
            )));
        }
        let observation = self.observe(&window.identifier).await?;
        Ok(StepOutcome::changed(
            format!("Pressed {keys} in \"{}\".", window.title),
            observation,
        ))
    }

    pub(super) async fn scroll(&mut self, arguments: &Value) -> Result<StepOutcome, DesktopError> {
        let pages = number_argument(arguments, "pages")
            .unwrap_or(1.0)
            .clamp(0.25, 10.0);
        let distance = pages * SCROLL_PER_PAGE;
        let direction = str_argument(arguments, "direction").unwrap_or("down");
        let (dx, dy) = match direction {
            "up" => (0.0, -distance),
            "left" => (-distance, 0.0),
            "right" => (distance, 0.0),
            _ => (0.0, distance),
        };
        let wanted_window = str_argument(arguments, "window");
        let (window, element) = match str_argument(arguments, "target") {
            Some(target) => match self.locate(target, wanted_window).await? {
                Ok(found) => found,
                Err(refused) => {
                    return Ok(StepOutcome::failed(format!("Not scrolled: {refused}.")));
                }
            },
            None => {
                let window = self.resolve_window(wanted_window).await?;
                let view = self.take_view(&window).await?;
                let largest = view
                    .elements
                    .iter()
                    .max_by_key(|element| {
                        i64::from(element.bounds.width) * i64::from(element.bounds.height)
                    })
                    .cloned();
                match largest {
                    Some(element) => (window, element),
                    None => return Ok(StepOutcome::failed("The window has nothing to scroll.")),
                }
            }
        };
        if let Err(refused) = self
            .act_on(&window, &element, Action::Scroll { dx, dy })
            .await?
        {
            return Ok(StepOutcome::failed(format!("Could not scroll: {refused}.")));
        }
        let observation = self.observe(&window.identifier).await?;
        Ok(StepOutcome::changed(
            format!("Scrolled {direction} in \"{}\".", window.title),
            observation,
        ))
    }

    pub(super) async fn type_secret(
        &mut self,
        arguments: &Value,
    ) -> Result<StepOutcome, DesktopError> {
        let (Some(target), Some(name)) = (
            str_argument(arguments, "target"),
            str_argument(arguments, "name"),
        ) else {
            return Ok(StepOutcome::failed(
                "Give the field as target and the secret's name.",
            ));
        };
        let (window, field) = match self
            .locate(target, str_argument(arguments, "window"))
            .await?
        {
            Ok(found) => found,
            Err(refused) => return Ok(StepOutcome::failed(format!("Not typed: {refused}."))),
        };
        self.begin_action().await?;
        let outcome = self
            .client
            .type_secret(&field.reference.to_string(), name)
            .await?;
        match outcome {
            ActOutcome::Secret(report) if report.outcome == SecretTyping::Typed => {
                let observation = self.observe(&window.identifier).await?;
                Ok(StepOutcome::changed(
                    format!(
                        "Typed the secret {name} into \"{}\" (page origin {}).",
                        field.name,
                        report.origin.as_deref().unwrap_or("none")
                    ),
                    observation,
                ))
            }
            ActOutcome::Secret(report) => Ok(StepOutcome::failed(format!(
                "The secret {name} was not typed: {:?}.",
                report.outcome
            ))),
            other => Ok(StepOutcome::failed(format!(
                "The secret {name} was not typed: {other:?}."
            ))),
        }
    }
}

/// Whether the element takes text. An element without a role may: the app does not say.
fn is_text_field(element: &Element) -> bool {
    element.role.is_empty()
        || element.role.contains("text")
        || TEXT_ROLE_WORDS
            .iter()
            .any(|word| element.role.contains(word))
        || element.actions.iter().any(|action| action.contains("edit"))
}
