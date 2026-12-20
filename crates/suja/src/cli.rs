use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use crownos_ipc::adapter::tokio::AsyncClient;
use suja_proto::protocol::{self, Event};

use crate::output::{print_event, print_pills};

const SUGGEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Parser)]
#[command(name = "suja", about = "Talk to the suja voice assistant daemon")]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show yesterday’s Git status readings for one terminal app ID.
    BranchHistory { terminal: String },
    #[command(about = "Start, stop or toggle listening")]
    Talk { action: TalkAction },
    #[command(about = "Interrupt the current answer")]
    Cancel,
    #[command(about = "Speak a sentence through the daemon's voice")]
    Say { text: Vec<String> },
    #[command(about = "Run a turn from typed text instead of speech")]
    Ask { text: Vec<String> },
    #[command(about = "Show daemon state and loaded models")]
    Status,
    #[command(about = "Stream daemon events to stdout")]
    Watch,
    #[command(about = "Show the pills for the screen as it is now")]
    Suggest,
    #[command(about = "Do what a tap of the hotkey does: open or close the overlay")]
    Tap,
    #[command(about = "Start the task of pill N of the open overlay")]
    Choose { number: u32 },
    #[command(about = "Close the overlay")]
    Dismiss,
    #[cfg(feature = "local")]
    #[command(about = "Text chat with the local model, no daemon needed")]
    Chat {
        /// A GGUF file for the base model.
        #[arg(long)]
        model: Option<std::path::PathBuf>,
        /// A RON file like the `model` section of suja.ron: base, base_fallback, experts.
        #[arg(long)]
        models: Option<std::path::PathBuf>,
        prompt: Vec<String>,
    },
    #[cfg(feature = "local")]
    #[command(about = "Score tool selection on a RON case file")]
    Eval {
        /// A GGUF file for the base model.
        #[arg(long)]
        model: Option<std::path::PathBuf>,
        /// A RON file like the `model` section of suja.ron: base, base_fallback, experts.
        #[arg(long)]
        models: Option<std::path::PathBuf>,
        cases: std::path::PathBuf,
    },
    #[cfg(feature = "local")]
    #[command(about = "Score grounded answers on synthetic terminal scenes without running tools")]
    EvalContext {
        #[arg(long)]
        cpu: bool,
        /// Send all eligible lines instead of selecting a Cargo summary.
        #[arg(long)]
        raw: bool,
        cases: std::path::PathBuf,
    },
    #[cfg(feature = "local")]
    #[command(about = "Score the suggestion pills with the local model on a RON case file")]
    EvalSuggestions {
        /// A GGUF file for the base model.
        #[arg(long)]
        model: Option<std::path::PathBuf>,
        /// A RON file like the `model` section of suja.ron: base, base_fallback, experts.
        #[arg(long)]
        models: Option<std::path::PathBuf>,
        cases: std::path::PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum TalkAction {
    Start,
    Stop,
    Toggle,
}

impl Cli {
    pub async fn run(self) -> Result<()> {
        #[cfg(feature = "local")]
        match &self.command {
            Command::Chat {
                model,
                models,
                prompt,
            } => {
                let agent = crate::local::load_agent(model.as_deref(), models.as_deref()).await?;
                return crate::local::chat(&agent, prompt.join(" ")).await;
            }
            Command::Eval {
                model,
                models,
                cases,
            } => {
                let agent = crate::local::load_agent(model.as_deref(), models.as_deref()).await?;
                return crate::local::eval(&agent, cases).await;
            }
            Command::EvalContext { cpu, raw, cases } => {
                return crate::local::eval_context(cases, *cpu, *raw).await;
            }
            Command::EvalSuggestions {
                model,
                models,
                cases,
            } => {
                let loaded = crate::local::load(model.as_deref(), models.as_deref()).await?;
                return crate::local::eval_suggestions(&loaded, cases).await;
            }
            _ => {}
        }
        let mut client = match &self.command {
            Command::BranchHistory { terminal } => return crate::branches::show(terminal).await,
            _ => connect()?,
        };
        match self.command {
            Command::BranchHistory { .. } => Ok(()),
            Command::Talk { action } => match action {
                TalkAction::Start => notify(&mut client, &protocol::talk_start {}).await,
                TalkAction::Stop => notify(&mut client, &protocol::talk_stop {}).await,
                TalkAction::Toggle => notify(&mut client, &protocol::talk_toggle {}).await,
            },
            Command::Cancel => notify(&mut client, &protocol::cancel {}).await,
            Command::Say { text } => {
                let text = text.join(" ");
                notify(&mut client, &protocol::say { text }).await
            }
            Command::Ask { text } => {
                let text = text.join(" ");
                notify(&mut client, &protocol::ask { text }).await
            }
            Command::Status => {
                let status = client
                    .call::<protocol::status>(&protocol::status {}, Vec::new())
                    .await?;
                println!("{status:#?}");
                Ok(())
            }
            Command::Watch => watch(client).await,
            Command::Suggest => suggest(client).await,
            Command::Tap => notify(&mut client, &protocol::tap {}).await,
            Command::Choose { number } => {
                let id = number.saturating_sub(1);
                notify(&mut client, &protocol::choose { id }).await
            }
            Command::Dismiss => notify(&mut client, &protocol::dismiss {}).await,
            #[cfg(feature = "local")]
            Command::Chat { .. }
            | Command::Eval { .. }
            | Command::EvalContext { .. }
            | Command::EvalSuggestions { .. } => Ok(()),
        }
    }
}

fn connect() -> Result<AsyncClient> {
    AsyncClient::connect(protocol::SERVICE).context("sujad is not running")
}

async fn notify<M: crownos_ipc::MethodMsg<Args = M>>(
    client: &mut AsyncClient,
    args: &M,
) -> Result<()> {
    client.notify::<M>(args, Vec::new()).await?;
    Ok(())
}

async fn watch(mut client: AsyncClient) -> Result<()> {
    client.subscribe::<protocol::StateChanged>().await?;
    client.subscribe::<protocol::MicLevel>().await?;
    client.subscribe::<protocol::PartialTranscript>().await?;
    client.subscribe::<protocol::FinalTranscript>().await?;
    client.subscribe::<protocol::AssistantText>().await?;
    client.subscribe::<protocol::ToolCall>().await?;
    client.subscribe::<protocol::ToolResult>().await?;
    client.subscribe::<protocol::TurnFinished>().await?;
    client.subscribe::<protocol::Failure>().await?;
    client.subscribe::<protocol::Suggestions>().await?;
    client.subscribe::<protocol::OverlayShow>().await?;
    client.subscribe::<protocol::OverlayHide>().await?;
    loop {
        while let Some(message) = client.client_mut().next_event_raw() {
            if let Some(event) = suja_proto::decode_event(&message) {
                print_event(&event);
            }
        }
        if client.client().is_closed() {
            anyhow::bail!("sujad closed the connection");
        }
        client.pump().await?;
    }
}

/// Asks for the pills of the screen and prints them once the model is done.
async fn suggest(mut client: AsyncClient) -> Result<()> {
    client.subscribe::<protocol::Suggestions>().await?;
    client
        .notify::<protocol::suggest>(&protocol::suggest {}, Vec::new())
        .await?;
    let wait = async {
        loop {
            while let Some(message) = client.client_mut().next_event_raw() {
                if let Some(Event::Suggestions(pills)) = suja_proto::decode_event(&message)
                    && !pills.loading
                {
                    print_pills(&mut std::io::stdout().lock(), &pills.items, false)?;
                    return Ok(());
                }
            }
            if client.client().is_closed() {
                anyhow::bail!("sujad closed the connection");
            }
            client.pump().await?;
        }
    };
    tokio::time::timeout(SUGGEST_TIMEOUT, wait)
        .await
        .context("sujad did not answer in time")?
}
