//! The log of sujad. `log_level` in suja.ron sets the level of the suja crates. Under systemd,
//! each line starts with its journald priority, so `journalctl -p` filters it.

use std::fmt;

use serde::Deserialize;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::FmtContext;
use tracing_subscriber::fmt::format::{FormatEvent, FormatFields, Writer};
use tracing_subscriber::registry::LookupSpan;

const SUJA_CRATES: [&str; 13] = [
    "sujad",
    "suja_agent",
    "suja_context",
    "suja_desktop",
    "suja_model",
    "suja_model_anthropic",
    "suja_model_cli",
    "suja_model_http",
    "suja_model_llama",
    "suja_model_openai",
    "suja_router",
    "suja_suggest",
    "suja_tools",
];

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    /// Each step, the model of each call and its full reply.
    Debug,
    /// Also the full prompts that go to the models.
    Trace,
}

impl LogLevel {
    fn name(self) -> &'static str {
        match self {
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Trace => "trace",
        }
    }
}

pub fn init(level: LogLevel) {
    let mut filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    for name in SUJA_CRATES {
        if let Ok(directive) = format!("{name}={}", level.name()).parse() {
            filter = filter.add_directive(directive);
        }
    }
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        builder
            .with_ansi(false)
            .event_format(JournalPriority(
                tracing_subscriber::fmt::format()
                    .with_ansi(false)
                    .without_time(),
            ))
            .init();
    } else {
        builder.init();
    }
    tracing::info!(log_level = level.name(), "log ready");
}

/// Puts the journald priority (`<7>` for debug) in front of each line.
struct JournalPriority<Inner>(Inner);

impl<S, N, Inner> FormatEvent<S, N> for JournalPriority<Inner>
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
    Inner: FormatEvent<S, N>,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        write!(writer, "<{}>", journal_priority(*event.metadata().level()))?;
        self.0.format_event(context, writer, event)
    }
}

fn journal_priority(level: Level) -> u8 {
    if level == Level::ERROR {
        3
    } else if level == Level::WARN {
        4
    } else if level == Level::INFO {
        6
    } else {
        7
    }
}
