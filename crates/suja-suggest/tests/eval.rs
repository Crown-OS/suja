//! The suggestions eval without a model: the rules and the predictions alone
//! must pass the gate.

use std::path::Path;
use std::time::Instant;

use suja_suggest::Preferences;
use suja_suggest::eval::CaseFile;

#[test]
fn rules_pass_the_suggestions_gate() -> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/suggestions.ron");
    let file = CaseFile::load(&path)?;
    let preferences = Preferences::default();
    let mut failed = Vec::new();
    for case in &file.cases {
        let pills = suja_suggest::suggest(&case.pack, &case.vault, &preferences, Instant::now());
        if !case.expect.is_met_by(&pills) {
            let got: Vec<&str> = pills.iter().map(|pill| pill.kind.as_str()).collect();
            failed.push(format!(
                "{}: expected {:?}, got {got:?}",
                case.name, case.expect
            ));
        }
    }
    let passed = file.cases.len() - failed.len();
    let share = passed as f32 / file.cases.len().max(1) as f32;
    assert!(
        share >= file.gate,
        "{passed}/{} passed, the gate is {}:\n{}",
        file.cases.len(),
        file.gate,
        failed.join("\n")
    );
    assert!(
        failed.is_empty(),
        "rules must pass every case:\n{}",
        failed.join("\n")
    );
    Ok(())
}
