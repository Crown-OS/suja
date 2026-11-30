use std::io::Write;

use suja_proto::SuggestionItem;
use suja_proto::protocol::Event;

pub fn print_event(event: &Event) {
    let mut out = std::io::stdout().lock();
    let _ = match event {
        Event::StateChanged(e) => writeln!(out, "state: {:?}", e.state),
        Event::MicLevel(_) => Ok(()),
        Event::PartialTranscript(e) => write!(out, "\rheard: {}", e.text),
        Event::FinalTranscript(e) => writeln!(out, "\ryou: {}", e.text),
        Event::AssistantText(e) => write!(out, "{}", e.delta),
        Event::ToolCall(e) => writeln!(out, "\ntool {}({})", e.name, e.arguments),
        Event::ToolResult(e) => writeln!(
            out,
            "tool {} {}: {}",
            e.name,
            if e.ok { "ok" } else { "failed" },
            e.summary
        ),
        Event::TurnFinished(e) => writeln!(
            out,
            "\nturn {}: first audio {} ms after endpoint",
            e.timings.turn_id,
            e.timings.endpoint_to_first_audio_ms()
        ),
        Event::Failure(e) => writeln!(out, "error: {}", e.message),
        Event::HotkeyTapped(_) => writeln!(out, "hotkey tapped"),
        Event::Suggestions(e) => print_pills(&mut out, &e.items, e.loading),
        Event::OverlayShow(_) => writeln!(out, "overlay shown"),
        Event::OverlayHide(e) => writeln!(out, "overlay hidden: {:?}", e.reason),
    };
    let _ = out.flush();
}

pub fn print_pills(
    out: &mut impl Write,
    items: &[SuggestionItem],
    loading: bool,
) -> std::io::Result<()> {
    if items.is_empty() && !loading {
        return writeln!(out, "no suggestions for this screen");
    }
    for item in items {
        let secrets = if item.secrets.is_empty() {
            String::new()
        } else {
            format!("  (secrets: {})", item.secrets.join(", "))
        };
        writeln!(
            out,
            "{}. {}  [{:?}]{secrets}",
            item.id + 1,
            item.label,
            item.source
        )?;
    }
    if loading {
        writeln!(out, "…")?;
    }
    Ok(())
}
