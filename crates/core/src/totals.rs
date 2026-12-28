//! Liczniki do statystyk: ile słów i jak szybko, bez treści. Przeżywają usunięcie tekstów.
use crate::history::{Entry, History};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Total {
    /// Czas w milisekundach.
    pub at: u64,
    pub words: usize,
    pub audio_ms: u64,
    /// Od puszczenia klawiszy do gotowego tekstu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u64>,
}

pub fn words(text: &str) -> usize {
    text.split_whitespace().filter(|w| w.contains(char::is_alphanumeric)).count()
}

fn path() -> Result<PathBuf> {
    Ok(crate::desktop::data_dir()?.join("totals.jsonl"))
}

fn append(items: &[Total]) -> Result<()> {
    let mut text = String::new();
    for t in items {
        text += &serde_json::to_string(t)?;
        text.push('\n');
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path()?)?;
    Ok(f.write_all(text.as_bytes())?)
}

pub fn add(text: &str, audio_ms: u64, wait_ms: u64) -> Result<()> {
    append(&[Total { at: crate::history::now_ms()?, words: words(text), audio_ms, wait_ms: Some(wait_ms) }])
}

pub fn list() -> Result<Vec<Total>> {
    let text = std::fs::read_to_string(path()?).unwrap_or_default();
    Ok(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
}

/// Przy pierwszym uruchomieniu nowej wersji liczy to, co już jest w historii.
pub fn backfill(history: &History) -> Result<()> {
    if path()?.exists() {
        return Ok(());
    }
    let count = |e: &Entry| Total { at: e.id, words: words(&e.text), audio_ms: e.audio_ms, wait_ms: None };
    append(&history.list()?.iter().rev().map(count).collect::<Vec<_>>())
}
