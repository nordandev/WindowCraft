// Made by Nordan
use crate::preflight::PreflightIssue;
use crate::recipe::RecipeError;
use std::path::PathBuf;
use thiserror::Error;
use windowcraft_engine::EngineError;

pub type Result<T> = std::result::Result<T, IsoError>;

#[derive(Debug, Error)]
pub enum IsoError {
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    #[error("{operation} failed for {target} (error {code})")]
    Wim { operation: &'static str, target: String, code: u32 },
    #[error("{0}")]
    Invalid(String),
    #[error("refusing to touch this disk: {0}")]
    DiskGuard(String),
    #[error("preflight checks failed ({} issues)", .0.len())]
    Preflight(Vec<PreflightIssue>),
    #[error("ISO size {actual} bytes exceeds the {limit} byte limit")]
    SizeLimit { actual: u64, limit: u64, oversized_path: PathBuf },
    #[error("{target}: {source}")]
    Io {
        target: String,
        #[source]
        source: std::io::Error,
    },
}

impl IsoError {
    pub fn io(target: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io { target: target.into(), source }
    }
}
