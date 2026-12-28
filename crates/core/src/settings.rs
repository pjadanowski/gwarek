//! Ustawienia użytkownika: jeden plik JSON w `~/.config/gwarek`.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Mutex;

/// Wpis słownika: co pisze model i co ma być.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub fillers: bool,
    pub repeats: bool,
    pub commands: bool,
    pub no_final_dot: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { fillers: true, repeats: true, commands: true, no_final_dot: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Pierwsze uruchomienie zostało ukończone.
    pub welcomed: bool,
    /// Skrót w zapisie portalu, np. `LOGO+ALT+space`.
    pub trigger: String,
    /// Dodatkowy przycisk myszy (kod evdev), działa obok skrótu.
    pub mouse: Option<u16>,
    /// Nazwa urządzenia PipeWire, `default` albo nic, czyli wybór automatyczny.
    pub mic: Option<String>,
    /// Po tylu sekundach ciszy kończy się nagrywanie bez trzymania.
    pub auto_stop: f32,
    /// `system`, `light` albo `dark`.
    pub theme: String,
    pub save_history: bool,
    /// Po tylu dniach teksty znikają z historii; 0 = nigdy.
    pub keep_days: u32,
    pub style: Style,
    pub words: Vec<Word>,
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            welcomed: false,
            trigger: "LOGO+ALT+space".into(),
            mouse: None,
            mic: None,
            auto_stop: 2.0,
            theme: "system".into(),
            save_history: true,
            keep_days: 0,
            style: Style::default(),
            words: Vec::new(),
            check_updates: true,
        }
    }
}

pub struct Store {
    path: PathBuf,
    data: Mutex<Settings>,
}

impl Store {
    pub fn open() -> Result<Self> {
        let home = std::env::var_os("HOME").context("brak zmiennej HOME")?;
        let data = crate::desktop::data_dir()?;
        // Kto już dyktował starszą wersją, nie potrzebuje pierwszego uruchomienia.
        let known = data.join("history.jsonl").exists() || data.join("portal-token").exists();
        Ok(Self::at(PathBuf::from(home).join(".config/gwarek/settings.json"), known))
    }

    fn at(path: PathBuf, known: bool) -> Self {
        let fresh = Settings { welcomed: known, ..Default::default() };
        let data = match std::fs::read_to_string(&path) {
            Err(_) => fresh,
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                // Uszkodzony plik odkładamy, żeby słownik dało się z niego odzyskać.
                eprintln!("Ustawienia są nieczytelne ({e}); odkładam je jako settings.json.bad");
                let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                fresh
            }),
        };
        Self { path, data: Mutex::new(data) }
    }

    pub fn get(&self) -> Settings {
        self.data.lock().unwrap().clone()
    }

    /// Zmienia i zapisuje. Gdy zapis się nie uda, zostaje poprzedni stan.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut data = self.data.lock().unwrap();
        let mut next = data.clone();
        change(&mut next);
        next.auto_stop = if next.auto_stop.is_finite() { next.auto_stop.clamp(0.0, 30.0) } else { 2.0 };
        std::fs::create_dir_all(self.path.parent().context("zła ścieżka ustawień")?)?;
        let tmp = self.path.with_extension("tmp");
        let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(serde_json::to_string_pretty(&next)?.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &self.path)?;
        *data = next.clone();
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_reads_and_survives_a_broken_file() {
        let dir = std::env::temp_dir().join(format!("gwarek-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert!(!Store::at(path.clone(), false).get().welcomed);
        let store = Store::at(path.clone(), true);
        assert!(store.get().welcomed);
        store.update(|s| s.words.push(Word { from: "tałri".into(), to: "Tauri".into() })).unwrap();
        assert_eq!(Store::at(path.clone(), false).get(), store.get());
        // Starszy plik bez części pól dostaje wartości domyślne.
        std::fs::write(&path, r#"{"welcomed":true,"keep_days":7}"#).unwrap();
        let old = Store::at(path.clone(), false).get();
        assert!(old.welcomed && old.save_history && old.keep_days == 7);
        std::fs::write(&path, "{popsute").unwrap();
        assert_eq!(Store::at(path.clone(), false).get(), Settings::default());
        assert!(path.with_extension("json.bad").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
