mod events;
mod state;
mod suggestions;
mod turn;

pub use events::decode_event;
pub use state::{AssistantState, Status};
pub use suggestions::{OverlayClosed, SuggestionItem, SuggestionSource};
pub use turn::TurnTimings;

crownos_ipc::protocol! {
    pub mod protocol: "suja" {
        notify talk_start();
        notify talk_stop();
        notify talk_toggle();
        notify cancel();
        notify say(text: String);
        notify ask(text: String);
        fn status() -> Status;
        /// Makes the pills for the screen as it is now, without the overlay,
        /// and sends them as `Suggestions` events.
        notify suggest();
        /// Does what a tap of the hotkey does: opens the overlay, or closes it.
        notify tap();
        /// Starts the task of pill `id` of the last tap.
        notify choose(id: u32);
        /// Closes the overlay with no task.
        notify dismiss();

        event StateChanged { state: AssistantState };
        event MicLevel { level: f32 };
        event PartialTranscript { text: String };
        event FinalTranscript { text: String };
        event AssistantText { delta: String };
        event ToolCall { name: String, arguments: String };
        event ToolResult { name: String, ok: bool, summary: String };
        event TurnFinished { timings: TurnTimings };
        event Failure { message: String };
        event HotkeyTapped {};
        /// The pills of this tap. More can follow while `loading` is true.
        event Suggestions { items: Vec<SuggestionItem>, loading: bool };
        event OverlayShow {};
        event OverlayHide { reason: OverlayClosed };
    }
}
