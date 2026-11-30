//! The connection to sujad: its overlay events in, the user's choice out.

use std::time::Duration;

use crownos_ipc::adapter::tokio::AsyncClient;
use suja_proto::protocol::{self, Event};
use suja_proto::{OverlayClosed, SuggestionItem};
use tokio::sync::mpsc::UnboundedSender;

const RECONNECT_AFTER: Duration = Duration::from_secs(1);

/// What the overlay follows from sujad.
#[derive(Debug, Clone, PartialEq)]
pub enum OverlayEvent {
    Show,
    Pills {
        items: Vec<SuggestionItem>,
        loading: bool,
    },
    Hide(OverlayClosed),
}

fn overlay_event(event: Event) -> Option<OverlayEvent> {
    match event {
        Event::OverlayShow(_) => Some(OverlayEvent::Show),
        Event::Suggestions(pills) => Some(OverlayEvent::Pills {
            items: pills.items,
            loading: pills.loading,
        }),
        Event::OverlayHide(hide) => Some(OverlayEvent::Hide(hide.reason)),
        _ => None,
    }
}

async fn follow_once(events: &UnboundedSender<OverlayEvent>) -> anyhow::Result<()> {
    let mut client = AsyncClient::connect(protocol::SERVICE)?;
    client.subscribe::<protocol::OverlayShow>().await?;
    client.subscribe::<protocol::Suggestions>().await?;
    client.subscribe::<protocol::OverlayHide>().await?;
    tracing::info!("following sujad");
    loop {
        while let Some(message) = client.client_mut().next_event_raw() {
            let event = suja_proto::decode_event(&message).and_then(overlay_event);
            if let Some(event) = event
                && events.send(event).is_err()
            {
                return Ok(());
            }
        }
        if client.client().is_closed() {
            anyhow::bail!("sujad closed the connection");
        }
        client.pump().await?;
    }
}

/// Sends sujad's overlay events to `events` for as long as the overlay runs,
/// and connects again when sujad restarts. A lost connection hides the
/// overlay, so it never stays open with pills that no one can start.
pub async fn follow(events: UnboundedSender<OverlayEvent>) {
    loop {
        if let Err(error) = follow_once(&events).await {
            tracing::debug!(%error, "no connection to sujad");
        }
        if events
            .send(OverlayEvent::Hide(OverlayClosed::Dismissed))
            .is_err()
        {
            return;
        }
        tokio::time::sleep(RECONNECT_AFTER).await;
    }
}

async fn send<M: crownos_ipc::MethodMsg<Args = M>>(args: M) {
    let result = async {
        let mut client = AsyncClient::connect(protocol::SERVICE)?;
        client.notify::<M>(&args, Vec::new()).await?;
        anyhow::Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::warn!(%error, "could not tell sujad");
    }
}

pub async fn choose(id: u32) {
    send(protocol::choose { id }).await;
}

pub async fn dismiss() {
    send(protocol::dismiss {}).await;
}
