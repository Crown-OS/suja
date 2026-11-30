//! The suggestions eval: context packs with the pill that must come first.
//! `cargo test` runs it without a model; `suja eval-suggestions` runs it with
//! the local model's order.

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;

use crate::pack::ContextPack;
use crate::suggestion::Suggestion;

#[derive(Debug, thiserror::Error)]
pub enum EvalError {
    #[error("read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("parse {path}: {source}")]
    Parse {
        path: String,
        source: ron::error::SpannedError,
    },
}

#[derive(Debug, Deserialize)]
pub struct CaseFile {
    /// The share of cases that must pass, from 0 to 1.
    pub gate: f32,
    pub cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
pub struct Case {
    pub name: String,
    pub pack: ContextPack,
    #[serde(default)]
    pub vault: BTreeSet<String>,
    pub expect: Expect,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub enum Expect {
    /// The first pill has this kind.
    First(String),
    /// No pill shows.
    Nothing,
}

impl CaseFile {
    pub fn load(path: &Path) -> Result<Self, EvalError> {
        let text = std::fs::read_to_string(path).map_err(|source| EvalError::Read {
            path: path.display().to_string(),
            source,
        })?;
        ron::from_str(&text).map_err(|source| EvalError::Parse {
            path: path.display().to_string(),
            source,
        })
    }
}

impl Expect {
    pub fn is_met_by(&self, pills: &[Suggestion]) -> bool {
        match self {
            Self::First(kind) => pills.first().is_some_and(|pill| &pill.kind == kind),
            Self::Nothing => pills.is_empty(),
        }
    }
}
