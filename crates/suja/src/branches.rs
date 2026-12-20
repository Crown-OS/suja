//! Report screen evidence without sending it to a model, speech or an action.
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local, NaiveDate};
use context_protocol::{BranchObservation, context::branch_history_v1};
use crownos_ipc::adapter::tokio::AsyncClient;
use std::{fmt::Write, time::Duration};

pub(crate) async fn show(terminal: &str) -> Result<()> {
    ensure!(
        terminal.len() <= 128
            && !terminal.is_empty()
            && terminal
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)),
        "invalid terminal app ID"
    );
    let mut client =
        AsyncClient::connect(context_protocol::SERVICE).context("history unavailable")?;
    let query = branch_history_v1 {
        terminal: terminal.into(),
    };
    let reply = tokio::time::timeout(
        Duration::from_secs(2),
        client.call::<branch_history_v1>(&query, Vec::new()),
    )
    .await
    .context("history timed out")?
    .context("cannot read history")?
    .context("unsupported terminal or incomplete history")?;
    let yesterday = Local::now()
        .date_naive()
        .pred_opt()
        .context("invalid local date")?;
    let report = render(&reply, yesterday)?;
    println!("{terminal} · {yesterday} · Terminal accessibility readings\n{report}");
    Ok(())
}

fn render(rows: &[BranchObservation], yesterday: NaiveDate) -> Result<String> {
    if rows.is_empty() {
        return Ok("No matching Git status lines.".into());
    }
    ensure!(rows.len() <= 64, "too many readings");
    let mut report = String::new();
    for row in rows {
        let time = DateTime::from_timestamp_micros(row.observed.0)
            .context("invalid timestamp")?
            .with_timezone(&Local);
        ensure!(
            time.date_naive() == yesterday && i64::try_from(row.segment.0).is_ok_and(|id| id > 0),
            "invalid source"
        );
        let display = match row.branch.as_deref() {
            Some(name) => {
                ensure!(
                    !name.is_empty()
                        && name.len() <= 64
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)),
                    "invalid branch"
                );
                format!("On branch {name}")
            }
            None => "Detached HEAD".into(),
        };
        writeln!(
            report,
            "{}  {}  [segment {}]",
            time.format("%H:%M:%S %:z"),
            display,
            row.segment.0
        )?;
    }
    report.pop();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use context_protocol::{SegmentId, Timestamp};

    #[test]
    fn reject_invalid_sources_and_control_codes() -> Result<()> {
        let now = Local::now();
        let date = now.date_naive();
        let mut row = BranchObservation {
            segment: SegmentId(2),
            observed: Timestamp(now.timestamp_micros()),
            branch: Some("feat/one".into()),
        };
        let mut rows = vec![row.clone(); 64];
        rows[1].branch = None;
        let start = std::time::Instant::now();
        for _ in 0..200 {
            let result = render(&rows, date)?;
            assert!(result.contains("On branch feat/one") && result.contains("Detached HEAD"));
            assert_eq!(result.lines().count(), 64);
        }
        eprintln!("200 full reports {:?}", start.elapsed());
        rows.push(row.clone());
        assert!(render(&rows, date).is_err());
        let check = |item: &BranchObservation| render(std::slice::from_ref(item), date).is_err();
        assert!(
            render(
                std::slice::from_ref(&row),
                date.pred_opt().context("previous date")?
            )
            .is_err()
        );
        row.segment = SegmentId(u64::MAX);
        assert!(check(&row));
        row.segment = SegmentId(1);
        row.branch = Some("main\u{1b}[2J".into());
        assert!(check(&row));
        row.branch = Some("x".repeat(10_000_000));
        let start = std::time::Instant::now();
        assert!(check(&row));
        eprintln!("10 MB field rejection {:?}", start.elapsed());
        Ok(())
    }
}
