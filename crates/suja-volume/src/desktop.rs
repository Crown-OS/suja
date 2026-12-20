use super::{Device, Error, Sink};
use serde_json::Value;
use std::time::Duration;
use tokio::process::Command;

pub(super) struct Desktop;

async fn pulse(args: &[&str]) -> Result<Vec<u8>, Error> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(Error::Unsafe)?;
    let socket = std::path::PathBuf::from(runtime).join("pulse/native");
    let output = tokio::time::timeout(
        Duration::from_secs(2),
        Command::new("/usr/bin/pactl")
            .env("PULSE_SERVER", socket)
            .env("LC_ALL", "C")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| Error::Unsafe)??;
    if !output.status.success() {
        return Err(Error::Unsafe);
    }
    Ok(output.stdout)
}

fn parse(name: &str, bytes: &[u8]) -> Option<Sink> {
    if name.is_empty()
        || name.len() > 180
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".:_-".contains(c))
    {
        return None;
    }
    let all: Value = serde_json::from_slice(bytes).ok()?;
    let mut matching = all.as_array()?.iter().filter(|sink| sink["name"] == name);
    let sink = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let mut channels = sink["volume"]
        .as_object()?
        .values()
        .map(|v| v["value"].as_u64());
    let level = channels.next()??;
    if !channels.all(|channel| channel == Some(level)) {
        return None;
    }
    Some(Sink {
        name: name.into(),
        level: level.try_into().ok()?,
        index: sink["index"].as_u64()?.try_into().ok()?,
        serial: sink["properties"]["object.serial"].as_str()?.parse().ok()?,
        muted: sink["mute"].as_bool()?,
    })
}

impl Device for Desktop {
    async fn snapshot(&self) -> Result<Sink, Error> {
        let name = pulse(&["get-default-sink"]).await?;
        let name = std::str::from_utf8(&name)
            .map_err(|_| Error::Unsafe)?
            .trim();
        let devices = pulse(&["--format=json", "list", "sinks"]).await?;
        parse(name, &devices).ok_or(Error::Unsafe)
    }

    async fn approve(&self, old: &Sink, new: u32) -> bool {
        let prompt = format!(
            "Change output volume from {}% to {}%?\nDevice {}\nSerial {}",
            (old.level * 100 + 32768) / 65536,
            (new * 100 + 32768) / 65536,
            old.name,
            old.serial
        );
        Command::new("/usr/bin/zenity")
            .args([
                "--question",
                "--title=Suja volume",
                "--no-markup",
                "--default-cancel",
                "--ok-label=Change volume",
                "--cancel-label=Cancel",
                "--timeout=19",
                "--text",
                &prompt,
            ])
            .kill_on_drop(true)
            .status()
            .await
            .is_ok_and(|status| status.success())
    }

    async fn set(&self, sink: &Sink) -> bool {
        pulse(&[
            "set-sink-volume",
            &sink.index.to_string(),
            &sink.level.to_string(),
        ])
        .await
        .is_ok()
    }
}
