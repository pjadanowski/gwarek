//! Historia dyktowań: jeden wpis JSON na linię, tylko na tym komputerze.
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Czas zapisu w milisekundach; zarazem identyfikator.
    pub id: u64,
    pub text: String,
    pub audio_ms: u64,
}

pub fn now_ms() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64)
}

pub struct History {
    path: PathBuf,
    lock: Mutex<()>,
}

impl History {
    pub fn open() -> Result<Self> {
        Ok(Self::at(crate::desktop::data_dir()?.join("history.jsonl")))
    }

    fn at(path: PathBuf) -> Self {
        Self { path, lock: Mutex::new(()) }
    }

    pub fn add(&self, text: &str, audio_ms: u64) -> Result<()> {
        self.insert(&Entry { id: now_ms()?, text: text.to_owned(), audio_ms })
    }

    /// Dopisuje wpis; służy też do cofnięcia usunięcia.
    pub fn insert(&self, entry: &Entry) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let mut line = serde_json::to_string(entry)?;
        line.push('\n');
        options().append(true).open(&self.path)?.write_all(line.as_bytes())?;
        Ok(())
    }

    /// Od najnowszych.
    pub fn list(&self) -> Result<Vec<Entry>> {
        let _guard = self.lock.lock().unwrap();
        let mut all: Vec<Entry> = self.lines()?.iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
        all.sort_by_key(|e| std::cmp::Reverse(e.id));
        Ok(all)
    }

    pub fn delete(&self, id: u64) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        // Nieczytelnych linii nie ruszamy, żeby niczego nie skasować po cichu.
        let keep = |l: &String| serde_json::from_str::<Entry>(l).map_or(true, |e| e.id != id);
        let rest: String = self.lines()?.into_iter().filter(keep).map(|l| l + "\n").collect();
        self.replace(&rest)
    }

    /// Usuwa teksty starsze niż `days` dni; 0 zostawia wszystko. Mówi, czy coś zniknęło.
    pub fn prune(&self, days: u32) -> Result<bool> {
        if days == 0 {
            return Ok(false);
        }
        let oldest = now_ms()?.saturating_sub(u64::from(days) * 86_400_000);
        let _guard = self.lock.lock().unwrap();
        let all = self.lines()?;
        let fresh = |l: &&String| serde_json::from_str::<Entry>(l).map_or(true, |e| e.id >= oldest);
        let rest: Vec<&String> = all.iter().filter(fresh).collect();
        if rest.len() == all.len() {
            return Ok(false);
        }
        self.replace(&rest.into_iter().map(|l| format!("{l}\n")).collect::<String>())?;
        Ok(true)
    }

    pub fn clear(&self) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        self.replace("")
    }

    fn lines(&self) -> Result<Vec<String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(s) => Ok(s.lines().map(str::to_owned).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    fn replace(&self, content: &str) -> Result<()> {
        let tmp: &Path = &self.path.with_extension("tmp");
        options().write(true).truncate(true).open(tmp)?.write_all(content.as_bytes())?;
        Ok(std::fs::rename(tmp, &self.path)?)
    }
}

/// Dyktowane teksty bywają prywatne, więc plik czyta tylko właściciel.
fn options() -> std::fs::OpenOptions {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).mode(0o600);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_deletes_restores_and_clears() {
        let path = std::env::temp_dir().join(format!("gwarek-history-{}.jsonl", std::process::id()));
        let h = History::at(path.clone());
        assert!(h.list().unwrap().is_empty());
        let e = |id, text: &str| Entry { id, text: text.into(), audio_ms: 1 };
        for x in [e(1, "żółć\n\"druga\" linia"), e(2, "b"), e(3, "c")] {
            h.insert(&x).unwrap();
        }
        h.delete(1).unwrap();
        assert_eq!(h.list().unwrap(), [e(3, "c"), e(2, "b")]);
        h.insert(&e(1, "żółć\n\"druga\" linia")).unwrap();
        assert_eq!(h.list().unwrap()[2], e(1, "żółć\n\"druga\" linia"));
        let now = now_ms().unwrap();
        h.insert(&e(now, "świeży")).unwrap();
        assert!(!h.prune(0).unwrap());
        assert!(h.prune(7).unwrap() && !h.prune(7).unwrap());
        assert_eq!(h.list().unwrap(), [e(now, "świeży")]);
        h.clear().unwrap();
        assert!(h.list().unwrap().is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
