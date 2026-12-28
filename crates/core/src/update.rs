//! Aktualizacje programu: podpisany opis wydania z GitHuba i jeden plik wykonywalny.
use crate::system;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::env::consts::EXE_SUFFIX;
use std::time::Duration;

const PROGRAM: &str = if cfg!(windows) { "gwarek.exe" } else { "gwarek" };

/// Tylko kompilacja testowa może mieć inny adres i klucz; gotowy program ich nie czyta.
const URL: &str = match option_env!("GWAREK_UPDATE_URL") {
    Some(url) => url,
    None if cfg!(windows) => "https://github.com/pjadanowski/gwarek/releases/latest/download/latest-windows.json",
    None => "https://github.com/pjadanowski/gwarek/releases/latest/download/latest.json",
};
const KEY: &str = match option_env!("GWAREK_UPDATE_KEY") {
    Some(key) => key,
    None => include_str!("../assets/update.pub"),
};
pub const VERSION: &str = match option_env!("GWAREK_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Jedno zdanie do powiadomienia.
    pub notes: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// Program z katalogu kompilacji albo z miejsca bez prawa zapisu nie podmienia się sam.
pub fn supported() -> bool {
    let Ok(exe) = system::exe() else { return false };
    let built = exe.components().any(|c| c.as_os_str() == "target");
    let writable = exe.parent().is_some_and(system::writable);
    cfg!(all(any(target_os = "linux", windows), target_arch = "x86_64")) && !built && writable
}

fn get(url: &str) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let mut out = Vec::new();
    agent.get(url).call().context("Nie mogę sprawdzić aktualizacji. Czy jest internet?")?.into_reader().take(64 * 1024).read_to_end(&mut out)?;
    Ok(out)
}

/// Podpis obejmuje numer wersji i sumę pliku, więc nie da się podsunąć innego pliku.
fn verify(manifest: &[u8], signature: &str, key: &str) -> Result<Release> {
    let key = minisign_verify::PublicKey::decode(key).or_else(|_| minisign_verify::PublicKey::from_base64(key.trim())).context("zły klucz w programie")?;
    let signature = minisign_verify::Signature::decode(signature).context("Aktualizacja nie ma poprawnego podpisu")?;
    key.verify(manifest, &signature, false).context("Aktualizacja nie ma poprawnego podpisu")?;
    Ok(serde_json::from_slice(manifest)?)
}

/// Nowsza wersja, jeśli jest.
pub fn check() -> Result<Option<Release>> {
    let manifest = get(URL)?;
    let signature = String::from_utf8(get(&format!("{URL}.minisig"))?)?;
    let release = verify(&manifest, &signature, KEY)?;
    let new = number(&release.version).context("zły numer wersji")?;
    Ok((Some(new) > number(VERSION)).then_some(release))
}

fn dir() -> Result<PathBuf> {
    let dir = system::data_dir()?.join("update");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Pobiera i sprawdza nową wersję. `pause` woła się przy każdej porcji danych.
pub fn download(release: &Release, pause: impl Fn()) -> Result<PathBuf> {
    ensure!(number(&release.version).is_some(), "zły numer wersji");
    let dir = dir()?;
    let ready = dir.join(format!("gwarek-{}{EXE_SUFFIX}", release.version));
    if ready.exists() && probe(&ready, &release.version).is_ok() {
        return Ok(ready);
    }
    for old in std::fs::read_dir(&dir)?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("gwarek-")) {
        let _ = std::fs::remove_file(old.path());
    }
    ensure!(system::free_space(&dir)? > release.size * 8, "Za mało miejsca na dysku na aktualizację");
    // Nazwa z sumą: po zmianie wydania nie doklejamy do starego pliku.
    let part = dir.join(format!("{}.part", &release.sha256.get(..16).context("zła suma")?));
    crate::models::fetch(&release.url, &release.sha256, release.size, &part, |_, _| pause())?;
    let tmp = dir.join(format!("unpack{EXE_SUFFIX}"));
    let mut found = false;
    for entry in tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(&part)?)).entries()? {
        let mut entry = entry?;
        if entry.path()?.file_name().is_some_and(|n| n == PROGRAM) && entry.header().entry_type().is_file() {
            let mut out = std::fs::File::create(&tmp)?;
            std::io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
            found = true;
        }
    }
    ensure!(found, "W aktualizacji brakuje programu");
    #[cfg(unix)]
    std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    probe(&tmp, &release.version)?;
    system::rename(&tmp, &ready)?;
    let _ = std::fs::remove_file(part);
    Ok(ready)
}

/// Uruchamia nową wersję na próbę: wykryje brak bibliotek, zanim cokolwiek podmienimy.
fn probe(path: &Path, version: &str) -> Result<()> {
    let out = std::process::Command::new(path).arg("--version").output().context("Nowa wersja nie uruchamia się na tym systemie")?;
    ensure!(out.status.success(), "Nowa wersja nie uruchamia się na tym systemie: {}", String::from_utf8_lossy(&out.stderr).trim());
    if String::from_utf8_lossy(&out.stdout).trim() != version {
        bail!("Pobrany program ma inny numer wersji");
    }
    Ok(())
}

/// Podmienia program. Pod jego nazwą przez cały czas leży działający plik,
/// a poprzednia wersja zostaje obok jako `gwarek.old`.
pub fn install(ready: &Path) -> Result<PathBuf> {
    let exe = system::exe()?;
    swap(ready, &exe)?;
    Ok(exe)
}

fn swap(ready: &Path, exe: &Path) -> Result<()> {
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    std::fs::copy(ready, &new).context("Nie mogę zapisać nowej wersji")?;
    std::fs::OpenOptions::new().write(true).open(&new)?.sync_all()?;
    let _ = std::fs::remove_file(&old);
    if cfg!(windows) {
        // Działającego programu nie da się tu nadpisać, ale da się go przemianować.
        system::rename(exe, &old).context("Nie mogę zachować poprzedniej wersji")?;
        if let Err(e) = system::rename(&new, exe) {
            system::rename(&old, exe).context("Nie mogę przywrócić programu; poprzednia wersja to gwarek.old")?;
            return Err(e).context("Nie mogę podmienić programu");
        }
        let _ = std::fs::remove_file(ready);
        return Ok(());
    }
    std::fs::hard_link(exe, &old).or_else(|_| std::fs::copy(exe, &old).map(|_| ())).context("Nie mogę zachować poprzedniej wersji")?;
    std::fs::rename(&new, exe).context("Nie mogę podmienić programu")?;
    let _ = std::fs::remove_file(ready);
    Ok(())
}

/// Czy o tej wersji już było powiadomienie; zapamiętuje, że teraz jest.
pub fn first_notice(version: &str) -> bool {
    let Ok(file) = dir().map(|d| d.join("notified")) else { return true };
    let seen = std::fs::read_to_string(&file).is_ok_and(|v| v == version);
    let _ = std::fs::write(file, version);
    !seen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(number("0.10.0") > number("0.9.9"));
        assert_eq!(number("v1.2.3"), Some([1, 2, 3]));
        assert_eq!(number("../../x"), None);
        assert_eq!(number("1.2"), None);
        assert_eq!(number("1.2.3.4"), None);
    }

    /// Klucz i podpis zrobione programem minisign, tylko do testu.
    #[test]
    fn only_untouched_manifest_passes() {
        let (key, sig) = (include_str!("../tests/test.pub"), include_str!("../tests/latest.json.minisig"));
        let manifest = include_bytes!("../tests/latest.json");
        assert_eq!(verify(manifest, sig, key).unwrap().version, "9.9.9");
        let changed = String::from_utf8_lossy(manifest).replace("9.9.9", "9.9.8");
        assert!(verify(changed.as_bytes(), sig, key).is_err());
        assert!(verify(manifest, sig, include_str!("../assets/update.pub")).is_err());
    }

    #[test]
    fn swap_keeps_the_old_version() {
        let dir = std::env::temp_dir().join(format!("gwarek-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, ready) = (dir.join("gwarek"), dir.join("nowy"));
        std::fs::write(&exe, "stary").unwrap();
        std::fs::write(&ready, "nowy").unwrap();
        swap(&ready, &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"nowy");
        assert_eq!(std::fs::read(dir.join("gwarek.old")).unwrap(), b"stary");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
