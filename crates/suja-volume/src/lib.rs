mod desktop;
mod journal;
#[cfg(test)]
mod tests;

use journal::Journal;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("journal unavailable")]
    Journal(#[from] rusqlite::Error),
    #[error("local operation failed")]
    Io(#[from] std::io::Error),
    #[error("preconditions not met")]
    Unsafe,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Sink {
    name: String,
    index: u32,
    serial: u64,
    level: u32,
    muted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Intent {
    Set(u8),
    Undo,
    Unsupported,
}

pub fn intent(text: &str) -> Option<Intent> {
    let normalized = text.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized == "undo volume change" {
        return Some(Intent::Undo);
    }
    if !normalized
        .split_whitespace()
        .any(|word| word.trim_end_matches('?') == "volume")
    {
        return None;
    }
    let Some(value) = normalized.strip_prefix("set volume to ") else {
        return Some(Intent::Unsupported);
    };
    let Some(number) = value
        .strip_suffix(" percent")
        .or_else(|| value.strip_suffix('%'))
    else {
        return Some(Intent::Unsupported);
    };
    Some(match number.parse::<u8>() {
        Ok(percent) if percent <= 100 && percent.to_string() == number => Intent::Set(percent),
        _ => Intent::Unsupported,
    })
}

trait Device {
    async fn snapshot(&self) -> Result<Sink, Error>;
    async fn approve(&self, old: &Sink, new: u32) -> bool;
    async fn set(&self, sink: &Sink) -> bool;
}

#[derive(Default)]
pub struct Executor {
    undo: Option<(Sink, u32)>,
}

const MAX_AGE: Duration = Duration::from_secs(20);
const UNKNOWN: &str = "Volume change outcome unknown. Check your output settings.";
const REFUSED: &str = "I could not verify the volume request. No change was sent.";

impl Executor {
    pub async fn run(&mut self, grant: &str, command: Intent, cancel: CancellationToken) -> String {
        let Some(dir) = dirs::state_dir().map(|dir| dir.join("crownos/suja-volume")) else {
            return REFUSED.into();
        };
        let Ok(Ok(mut journal)) = tokio::task::spawn_blocking(move || Journal::open(&dir)).await
        else {
            return REFUSED.into();
        };
        self.execute(&mut journal, &desktop::Desktop, grant, command, &cancel)
            .await
            .unwrap_or_else(|_| REFUSED.into())
    }

    async fn execute(
        &mut self,
        journal: &mut Journal,
        device: &impl Device,
        grant: &str,
        command: Intent,
        cancel: &CancellationToken,
    ) -> Result<String, Error> {
        if journal.recover()? {
            return Ok(UNKNOWN.into());
        }
        let old = device.snapshot().await?;
        if old.name != grant || old.level > 65536 || old.muted || cancel.is_cancelled() {
            return Err(Error::Unsafe);
        }
        let level = match command {
            Intent::Set(percent) if percent <= 100 => (u32::from(percent) * 65536 + 50) / 100,
            Intent::Undo => self
                .undo
                .as_ref()
                .filter(|(expected, _)| expected == &old)
                .map(|(_, previous)| *previous)
                .ok_or(Error::Unsafe)?,
            _ => return Err(Error::Unsafe),
        };
        if old.level == level {
            return Ok("Volume is already at that level.".into());
        }
        let target = Sink {
            level,
            ..old.clone()
        };
        let start = Instant::now();
        let approved = tokio::select! {
            biased;
            () = cancel.cancelled()=>false,
            result=tokio::time::timeout(MAX_AGE,device.approve(&old,level))=>result.unwrap_or(false)
        };
        if !approved {
            return Ok("Volume change cancelled.".into());
        }
        if device.snapshot().await? != old || cancel.is_cancelled() || start.elapsed() >= MAX_AGE {
            return Err(Error::Unsafe);
        }
        let id = journal.reserve()?;
        if device.snapshot().await.as_ref().ok() != Some(&old)
            || cancel.is_cancelled()
            || start.elapsed() >= MAX_AGE
        {
            journal.finish(&id, "cancelled")?;
            return Err(Error::Unsafe);
        }
        self.undo = None;
        let sent = device.set(&target).await;
        let observed = device.snapshot().await;
        let verified = sent && observed.as_ref().ok() == Some(&target);
        if journal
            .finish(&id, if verified { "verified" } else { "unknown" })
            .is_err()
            || !verified
        {
            return Ok(UNKNOWN.into());
        }
        self.undo = Some((target, old.level));
        Ok(format!(
            "Output volume verified at {} percent.",
            (level * 100 + 32768) / 65536
        ))
    }
}
