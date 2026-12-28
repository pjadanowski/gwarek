//! Kiedy sprawdzać, pobierać i podmieniać wersję. Sama podmiana jest w `gwarek_core::update`.
use gwarek_core::desktop::{self, Notice};
use gwarek_core::settings::Store;
use gwarek_core::update::{self, Release, VERSION};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tokio::sync::Notify;

const EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Default, serde::Serialize)]
pub struct Status {
    /// `off`, `idle`, `checking`, `downloading`, `ready`, `installing`.
    pub phase: &'static str,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub error: Option<String>,
    /// Ostatnie udane sprawdzenie, w ms.
    pub checked: Option<u64>,
}

#[derive(Default)]
pub struct Updates {
    status: Mutex<Status>,
    ready: Mutex<Option<PathBuf>>,
    now: Notify,
    /// Trwa nagrywanie, rozpoznawanie albo wklejanie.
    pub busy: Arc<AtomicBool>,
    pub menu: Mutex<Option<Menu<Wry>>>,
}

fn set(app: &AppHandle, change: impl FnOnce(&mut Status)) {
    let updates = app.state::<Updates>();
    let mut status = updates.status.lock().unwrap();
    change(&mut status);
    let _ = app.emit_to("main", "update", status.clone());
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> Status {
    app.state::<Updates>().status.lock().unwrap().clone()
}

#[tauri::command]
pub fn update_check(app: AppHandle) {
    app.state::<Updates>().now.notify_one();
}

#[tauri::command]
pub async fn update_install(app: AppHandle) {
    install(app).await;
}

/// Podmienia program i uruchamia go ponownie, ale nigdy w trakcie dyktowania.
pub async fn install(app: AppHandle) {
    let updates = app.state::<Updates>();
    let Some(ready) = updates.ready.lock().unwrap().take() else { return };
    set(&app, |s| (s.phase, s.error) = ("installing", None));
    while updates.busy.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let path = ready.clone();
    let error = match tokio::task::spawn_blocking(move || update::install(&path)).await {
        Ok(Ok(exe)) => {
            let shown = app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
            crate::cleanup(&app);
            let mut args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--updated" && a != "--hidden" && !a.starts_with("--after=")).collect();
            args.push("--updated".into());
            if !shown {
                args.push("--hidden".into());
            }
            match restart(&app, std::process::Command::new(exe).args(args)) {
                Ok(()) => return,
                Err(e) => format!("Nie mogę uruchomić nowej wersji: {e}"),
            }
        }
        Ok(Err(e)) => format!("{e:#}"),
        Err(e) => e.to_string(),
    };
    eprintln!("Gwarek: {error}");
    *updates.ready.lock().unwrap() = Some(ready);
    set(&app, |s| (s.phase, s.error) = ("ready", Some(error)));
}

/// Ten sam proces zaczyna od nowa, więc nie ma chwili z dwoma Gwarkami naraz.
#[cfg(unix)]
fn restart(_app: &AppHandle, command: &mut std::process::Command) -> std::io::Result<()> {
    Err(std::os::unix::process::CommandExt::exec(command))
}

/// Windows nie umie podmienić programu w procesie: nowy czeka, aż ten się skończy.
#[cfg(windows)]
fn restart(app: &AppHandle, command: &mut std::process::Command) -> std::io::Result<()> {
    command.arg(format!("--after={}", std::process::id())).spawn()?;
    app.exit(0);
    Ok(())
}

async fn check(app: &AppHandle) -> anyhow::Result<Option<(Release, PathBuf)>> {
    let Some(release) = tokio::task::spawn_blocking(update::check).await?? else { return Ok(None) };
    set(app, |s| (s.phase, s.version, s.notes) = ("downloading", Some(release.version.clone()), Some(release.notes.clone())));
    let (found, busy) = (release.clone(), app.state::<Updates>().busy.clone());
    // Rozpoznawanie mowy ma pierwszeństwo przed pobieraniem.
    let pause = move || {
        while busy.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let path = tokio::task::spawn_blocking(move || update::download(&found, pause)).await??;
    Ok(Some((release, path)))
}

/// Pierwszy raz 10 s po starcie, potem co 6 godzin. Zegar systemowy liczy też czas uśpienia.
pub async fn watch(app: AppHandle) {
    if !update::supported() {
        return set(&app, |s| s.phase = "off");
    }
    set(&app, |s| s.phase = "idle");
    let updates = app.state::<Updates>();
    let store = app.state::<Arc<Store>>().inner().clone();
    let mut next = SystemTime::now() + Duration::from_secs(10);
    loop {
        let asked = tokio::select! {
            _ = updates.now.notified() => true,
            _ = tokio::time::sleep(Duration::from_secs(if next <= SystemTime::now() { 0 } else { 10 })) => false,
        };
        if !asked && (SystemTime::now() < next || !store.get().check_updates) {
            // Przy wyłączonym sprawdzaniu też tylko czekamy.
            if SystemTime::now() >= next {
                next = SystemTime::now() + Duration::from_secs(60);
            }
            continue;
        }
        next = SystemTime::now() + EVERY;
        let old = updates.status.lock().unwrap().version.clone();
        let had = updates.ready.lock().unwrap().is_some();
        if !had {
            set(&app, |s| (s.phase, s.error) = ("checking", None));
        }
        match check(&app).await {
            Ok(None) => set(&app, |s| (s.phase, s.version, s.error, s.checked) = (if had { "ready" } else { "idle" }, old, None, gwarek_core::history::now_ms().ok())),
            Ok(Some((release, path))) => {
                *updates.ready.lock().unwrap() = Some(path);
                set(&app, |s| (s.phase, s.error, s.checked) = ("ready", None, gwarek_core::history::now_ms().ok()));
                offer(&app, &release, old.as_deref() != Some(&release.version));
            }
            Err(e) => {
                eprintln!("Gwarek: aktualizacja: {e:#}");
                // Brak internetu przy cichym sprawdzaniu to nie jest wiadomość dla użytkownika.
                next = SystemTime::now() + Duration::from_secs(1800);
                set(&app, |s| (s.phase, s.version, s.error) = (if had { "ready" } else { "idle" }, old, asked.then(|| format!("{e:#}"))));
            }
        }
    }
}

fn offer(app: &AppHandle, release: &Release, new: bool) {
    if !new {
        return;
    }
    let (handle, label) = (app.clone(), format!("Zaktualizuj do {}", release.version));
    let _ = app.run_on_main_thread(move || {
        let updates = handle.state::<Updates>();
        let menu = updates.menu.lock().unwrap();
        let Some(menu) = menu.as_ref() else { return };
        if let Some(old) = menu.get("update") {
            let _ = menu.remove(&old);
        }
        if let Ok(item) = MenuItem::with_id(&handle, "update", label, true, None::<&str>) {
            let _ = menu.prepend(&item);
        }
    });
    if !update::first_notice(&release.version) {
        return;
    }
    let (app, release) = (app.clone(), release.clone());
    tauri::async_runtime::spawn(async move {
        while app.state::<Updates>().busy.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        match desktop::offer_update(&release.version, &release.notes).await {
            Ok(Notice::Install) => install(app).await,
            Ok(Notice::Open) => drop(crate::open_main(&app, "ustawienia")),
            Ok(Notice::Later) => {}
            Err(e) => eprintln!("Gwarek: powiadomienie: {e:#}"),
        }
    });
}

pub async fn announce() {
    if let Err(e) = desktop::notify(&format!("Zaktualizowano do {VERSION}"), "Gwarek znów słucha.").await {
        eprintln!("Gwarek: powiadomienie: {e:#}");
    }
}
