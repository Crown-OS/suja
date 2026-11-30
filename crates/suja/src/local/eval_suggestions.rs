use std::path::Path;
use std::time::Instant;

use anyhow::{Result, bail};
use suja_router::LoadedModels;
use suja_suggest::eval::CaseFile;
use suja_suggest::{Preferences, rerank};
use tokio_util::sync::CancellationToken;

/// Runs the suggestions eval with the local model's order, and fails below
/// the gate of the case file.
pub async fn eval_suggestions(models: &LoadedModels, cases: &Path) -> Result<()> {
    let file = CaseFile::load(cases)?;
    let preferences = Preferences::default();
    let mut passed = 0usize;
    let mut model_times_ms: Vec<u128> = Vec::new();
    for case in &file.cases {
        let pills = suja_suggest::suggest(&case.pack, &case.vault, &preferences, Instant::now());
        let model_runs = pills.len() > 1;
        let started = Instant::now();
        let mut ordered = rerank::run(
            models.base.as_ref(),
            &case.pack,
            pills,
            CancellationToken::new(),
        )
        .await;
        ordered.truncate(suja_suggest::MAX_SUGGESTIONS);
        let model_ms = started.elapsed().as_millis();
        if model_runs {
            model_times_ms.push(model_ms);
        }
        let ok = case.expect.is_met_by(&ordered);
        passed += usize::from(ok);
        let got: Vec<&str> = ordered.iter().map(|pill| pill.label.as_str()).collect();
        let timing = if model_runs {
            format!("  ({model_ms} ms)")
        } else {
            String::new()
        };
        println!(
            "{} {:<45} expected {:?}, got {got:?}{timing}",
            if ok { "PASS" } else { "FAIL" },
            case.name,
            case.expect
        );
    }
    let total = file.cases.len().max(1);
    model_times_ms.sort_unstable();
    let median = model_times_ms
        .get(model_times_ms.len() / 2)
        .copied()
        .unwrap_or_default();
    println!(
        "\n{passed}/{} passed; the model ran on {} cases, median {median} ms, slowest {} ms",
        file.cases.len(),
        model_times_ms.len(),
        model_times_ms.last().copied().unwrap_or_default()
    );
    let share = passed as f32 / total as f32;
    if share < file.gate {
        bail!("{share:.2} is below the gate {}", file.gate);
    }
    Ok(())
}
