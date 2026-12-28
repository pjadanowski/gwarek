//! To, co wspólne dla wszystkich systemów: pojęcia skrótu i wklejania oraz miejsca na pliki.
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const APP_ID: &str = "dev.gwarek.Gwarek";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    Down,
    Up,
}

#[derive(Clone, Copy, Debug)]
pub enum PasteKeys {
    /// Ctrl+V, a w terminalach to, czego one używają.
    Auto,
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
}

/// Co użytkownik wybrał w powiadomieniu o aktualizacji.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Notice {
    Install,
    Later,
    Open,
}

/// Modyfikatory trzymane teraz i wszystkie widziane dotąd (maski XKB).
#[derive(Clone, Copy, Default)]
pub struct Held {
    now: u32,
    ever: u32,
    /// Kiedy ostatnio któryś puszczono.
    let_go: Option<Instant>,
}

impl Held {
    pub fn update(&mut self, now: u32) {
        if self.now & !now != 0 {
            self.let_go = Some(Instant::now());
        }
        self.now = now;
        self.ever |= now;
    }

    /// Przytrzymany skrót powtarza się jak litera. Nowe wciśnięcie poznajemy po tym,
    /// że od poprzedniego puszczono któryś z klawiszy `mask`.
    pub fn is_repeat(self, mask: u32, previous: Instant, at: Instant) -> bool {
        mask != 0 && self.ever & mask == mask && !self.let_go.is_some_and(|t| t > previous && t < at)
    }

    /// Czy któryś z tych klawiszy jest puszczony. Zanim zobaczymy je choć raz, nie zgadujemy.
    pub fn released(self, mask: u32) -> bool {
        self.ever & mask == mask && self.now & mask != mask
    }
}

/// Maska modyfikatorów z opisu skrótu, np. „Super+Alt+Spacja”.
pub fn modifiers(shortcut: &str) -> u32 {
    let bit = |k| match k {
        "Shift" => 0x1,
        "Ctrl" => 0x4,
        "Alt" => 0x8,
        "Super" | "Win" => 0x40,
        _ => 0,
    };
    shortcut.split('+').map(bit).sum()
}

/// Ścieżka, pod którą program da się uruchomić ponownie. W AppImage `current_exe` to katalog,
/// który znika po zamknięciu.
pub fn exe() -> Result<PathBuf> {
    match std::env::var_os("APPIMAGE") {
        Some(p) => Ok(p.into()),
        None => {
            // Po podmianie pliku na nowszy Linux dopisuje to do ścieżki działającego programu.
            let path = std::env::current_exe()?;
            Ok(path.to_str().and_then(|p| p.strip_suffix(" (deleted)")).map_or(path.clone(), PathBuf::from))
        }
    }
}

fn base(variable: &str) -> Result<PathBuf> {
    std::env::var_os(variable).map(PathBuf::from).with_context(|| format!("brak zmiennej {variable}"))
}

/// Historia, liczniki i modele. W Windowsie nazwą jest identyfikator programu:
/// `Gwarek` to już katalog instalacji, a odinstalowanie umie skasować właśnie ten drugi.
pub fn data_dir() -> Result<PathBuf> {
    let dir = if cfg!(windows) { base("LOCALAPPDATA")?.join(APP_ID) } else { base("HOME")?.join(".local/share/gwarek") };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn config_dir() -> Result<PathBuf> {
    Ok(if cfg!(windows) { base("APPDATA")?.join(APP_ID) } else { base("HOME")?.join(".config/gwarek") })
}

/// Dyktowane teksty bywają prywatne, więc nowy plik czyta tylko właściciel.
/// W Windowsie pilnują tego uprawnienia katalogu użytkownika.
pub fn private() -> std::fs::OpenOptions {
    let mut o = std::fs::OpenOptions::new();
    o.create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

#[cfg(unix)]
pub fn free_space(dir: &Path) -> Result<u64> {
    let s = rustix::fs::statvfs(dir)?;
    Ok(s.f_bavail * s.f_frsize)
}

#[cfg(windows)]
pub fn free_space(dir: &Path) -> Result<u64> {
    let mut free = 0;
    // SAFETY: `free` żyje przez całe wywołanie.
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&windows::core::HSTRING::from(dir), Some(&mut free), None, None)? };
    Ok(free)
}

#[cfg(unix)]
pub fn writable(dir: &Path) -> bool {
    rustix::fs::access(dir, rustix::fs::Access::WRITE_OK).is_ok()
}

/// Windows nie odpowiada na to wprost, więc próbujemy.
#[cfg(windows)]
pub fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!("gwarek-{}.tmp", std::process::id()));
    std::fs::write(&probe, "").and_then(|()| std::fs::remove_file(&probe)).is_ok()
}

/// Antywirus potrafi przez chwilę trzymać świeżo zapisane pliki.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 20 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn notices_released_shortcut_modifiers() {
        let mask = modifiers("Super+Alt+Spacja");
        assert_eq!(mask, 0x48);
        assert_eq!(modifiers("Win+Alt+Spacja"), mask);
        assert_eq!(modifiers("F9"), 0);
        assert!(!Held::default().released(mask));
        let mut held = Held::default();
        held.update(0x48);
        assert!(!held.released(mask));
        held.update(0x40);
        assert!(held.released(mask));
        assert!(!held.released(0));
    }

    #[test]
    fn tells_repeats_from_new_presses() {
        let (mask, later) = (0x48, Duration::from_secs(3));
        let first = Instant::now();
        let mut held = Held::default();
        assert!(!held.is_repeat(mask, first, first + later));
        held.update(mask);
        assert!(held.is_repeat(mask, first, first + later));
        std::thread::sleep(Duration::from_millis(2));
        held.update(0);
        assert!(!held.is_repeat(mask, first, first + later));
        assert!(held.is_repeat(mask, first, first + Duration::from_millis(1)));
    }
}
