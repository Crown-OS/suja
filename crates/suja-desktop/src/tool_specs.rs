//! The tools of the desktop task agent, as the model sees them.

use serde_json::{Value, json};
use suja_model::ToolSpec;

pub const LOOK: &str = "look";

fn spec(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
    }
}

fn window_property() -> Value {
    json!({"type": "string", "description": "Window id from list_windows, or words of its title. Default: the window you used last."})
}

fn target_property() -> Value {
    json!({"type": "string", "description": "An element ref such as @s3:e7 from the latest read_window, or the element's visible name."})
}

/// Every tool; `look` only when a vision model is set.
pub fn tool_specs(with_vision: bool) -> Vec<ToolSpec> {
    let mut specs = vec![
        spec(
            "list_windows",
            "List the open windows with their ids, apps and titles. The task already shows them at the start; call this again after windows open or close.",
            json!({"type": "object", "properties": {}}),
        ),
        spec(
            "open_app",
            "Open a private app by default. Set private=false only to show it or use an existing user window. Returns the window and what it shows. Example: {\"name\": \"Settings\"}. For a web address use open_url, not open_app.",
            json!({"type": "object", "properties": {"private":{"type":"boolean","default":true},"name": {"type": "string", "description": "App name, for example Settings, Files or web browser"}}, "required": ["name"]}),
        ),
        spec(
            "present_window",
            "Move a private result from this task to the user workspace only for review or when requested.",
            json!({"type":"object","required":["window"],"properties":{"window":{"type":"string","description":"Exact window ID"}}}),
        ),
        spec(
            "focus_window",
            "Bring a window to the front and use it for the next steps. Example: {\"window\": \"Google Chrome\"}.",
            json!({"type": "object", "properties": {"window": window_property()}, "required": ["window"]}),
        ),
        spec(
            "read_image_text",
            "Read English text locally from a permitted window image when the accessibility tree is incomplete. Never click by pixel position.",
            json!({"type":"object","properties":{"window":window_property()}}),
        ),
        spec(
            "watch_window",
            "Watch one authorized window for a visual change for up to two seconds. Verify the result with a fresh read.",
            json!({"type":"object","properties":{"window":window_property()}}),
        ),
        spec(
            "read_window",
            "Read the buttons, fields, links, tabs and text of a window. Each line is: ref role \"name\" = value. Use the ref or the name with click and type_text. Example: {\"window\": \"Settings\", \"filter\": \"wallpaper\"}. Read again after the window changes, because old refs stop working.",
            json!({"type": "object", "properties": {"window": window_property(), "filter": {"type": "string", "description": "Only elements that contain these words"}}}),
        ),
        spec(
            "click",
            "Click a button, link, tab, list item, switch or menu item. Returns what the window shows after the click. Example: {\"target\": \"Wallpaper\"} or {\"target\": \"@s3:e7\"}. To put text into a field, use type_text, not click.",
            json!({"type": "object", "properties": {"target": target_property(), "window": window_property(), "double": {"type": "boolean"}}, "required": ["target"]}),
        ),
        spec(
            "type_text",
            "Type text into a text field. It replaces the field's text unless replace is false. Set submit to press Enter after it, for example to search. Example: {\"target\": \"Search settings\", \"text\": \"wallpaper\", \"submit\": true}. Never use it for passwords: use type_secret. Some windows, such as the user's own web browser, do not take typed text: the result then says that the text did not show up, and you must not try again.",
            json!({"type": "object", "properties": {"text": {"type": "string"}, "target": target_property(), "window": window_property(), "submit": {"type": "boolean"}, "replace": {"type": "boolean", "description": "false adds to the text that is there"}}, "required": ["text", "target"]}),
        ),
        spec(
            "press_keys",
            "Press one key or shortcut in a window, for example Enter, Escape, Tab, Ctrl+T or Ctrl+Tab. Example: {\"keys\": \"Escape\"}. Only for keys: to put text into a field, use type_text.",
            json!({"type": "object", "properties": {"keys": {"type": "string"}, "window": window_property()}, "required": ["keys"]}),
        ),
        spec(
            "scroll",
            "Scroll a window or an element to see more of it. Example: {\"direction\": \"down\", \"pages\": 2}.",
            json!({"type": "object", "properties": {"direction": {"type": "string", "enum": ["up", "down", "left", "right"]}, "pages": {"type": "number", "description": "Default 1"}, "target": target_property(), "window": window_property()}, "required": ["direction"]}),
        ),
        spec(
            "open_url",
            "Open a web address in a new tab. browser user uses the user's own browser, where they are signed in. browser agent (the default) uses a separate browser with no sign-ins. Example: {\"url\": \"github.com\"}. To search the web, open a search address, for example https://duckduckgo.com/?q=project+dashboard.",
            json!({"type": "object", "properties": {"url": {"type": "string"}, "browser": {"type": "string", "enum": ["user", "agent"]}}, "required": ["url"]}),
        ),
        spec(
            "type_secret",
            "Type a stored password or key into a [secure] field by the secret's name. You never see the value. The user confirms it on screen.",
            json!({"type": "object", "properties": {"target": target_property(), "name": {"type": "string", "description": "The stored secret's name"}, "window": window_property()}, "required": ["target", "name"]}),
        ),
        spec(
            "ask_user",
            "Ask the user a yes or no question and wait, when you are not sure that they want the next action. The task waits until the user answers yes.",
            json!({"type": "object", "properties": {"question": {"type": "string"}}, "required": ["question"]}),
        ),
        spec(
            "done",
            "End the task. Say what you changed and what you could not do. Set completed to true only when the tool results show that the task is complete; a separate check then compares the task with the window. Example: {\"summary\": \"Opened Settings and chose the Forest wallpaper.\", \"completed\": true}.",
            json!({"type": "object", "properties": {"summary": {"type": "string"}, "completed": {"type": "boolean"}}, "required": ["summary", "completed"]}),
        ),
    ];
    if with_vision {
        specs.insert(
            4,
            spec(
                LOOK,
                "Take a screenshot of a window and ask a question about it. Use read_window first; use look only for what read_window does not show, such as images, or windows with no elements. Example: {\"question\": \"Which wallpaper is selected?\"}.",
                json!({"type": "object", "properties": {"question": {"type": "string"}, "window": window_property()}, "required": ["question"]}),
            ),
        );
    }
    specs
}
