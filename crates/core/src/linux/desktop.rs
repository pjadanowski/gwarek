//! Integracja z GNOME na Waylandzie przez portale: skrót globalny, schowek i wklejanie.
use anyhow::{bail, Context, Result};
use ashpd::desktop::clipboard::{Clipboard, SetSelectionOptions};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use crate::keyboard::Keyboard;
pub use crate::system::*;
use ashpd::desktop::remote_desktop::{DeviceType, RemoteDesktop, SelectDevicesOptions};
use ashpd::desktop::{PersistMode, Session};
use futures_util::StreamExt;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch, Notify};

fn autostart_file() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("brak zmiennej HOME")?;
    Ok(PathBuf::from(home).join(format!(".config/autostart/{APP_ID}.desktop")))
}

pub fn autostart() -> bool {
    autostart_file().is_ok_and(|f| f.exists())
}

pub fn set_autostart(on: bool) -> Result<()> {
    let file = autostart_file()?;
    if !on {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(file.parent().context("zła ścieżka autostartu")?)?;
    let entry = format!("[Desktop Entry]\nType=Application\nName=Gwarek\nExec=\"{}\" --hidden\n", exe()?.display());
    Ok(std::fs::write(file, entry)?)
}

const TEXT_MIMES: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

fn menu_file() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("brak zmiennej HOME")?;
    Ok(PathBuf::from(home).join(".local/share/applications").join(format!("{APP_ID}.desktop")))
}

/// `StartupWMClass` łączy okno z tym wpisem; bez niego dock pokazuje ogólną ikonę.
fn menu_entry(icon: &std::path::Path) -> Result<String> {
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=Gwarek\nComment=Dyktowanie głosem\nExec=\"{}\"\nIcon={}\nCategories=Utility;\nStartupWMClass=gwarek\n",
        exe()?.display(),
        icon.display()
    ))
}

pub fn add_to_menu(icon: &std::path::Path) -> Result<()> {
    let file = menu_file()?;
    std::fs::create_dir_all(file.parent().context("zła ścieżka menu")?)?;
    Ok(std::fs::write(file, menu_entry(icon)?)?)
}

/// GNOME 50 daje portale tylko programom z plikiem .desktop o zgodnej nazwie.
/// Aplikacja wpisuje tam siebie (`app` = ikona); narzędzie diagnostyczne tylko uzupełnia brak.
pub async fn register_as(app: Option<&std::path::Path>) -> Result<()> {
    let file = menu_file()?;
    let entry = match app {
        Some(icon) => menu_entry(icon)?,
        None => format!(
            "[Desktop Entry]\nType=Application\nName=Gwarek\nComment=Dyktowanie głosem\nExec=\"{}\" run\nTerminal=true\nNoDisplay=true\n",
            exe()?.display()
        ),
    };
    let current = std::fs::read_to_string(&file).ok();
    if current.is_none() || (app.is_some() && current.as_deref() != Some(entry.as_str())) {
        std::fs::create_dir_all(file.parent().context("zła ścieżka menu")?)?;
        std::fs::write(&file, entry)?;
        // GNOME potrzebuje chwili, żeby zauważyć zmianę.
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    ashpd::register_host_app(APP_ID.try_into()?).await.context("portal odrzucił rejestrację programu")
}

pub async fn register() -> Result<()> {
    register_as(None).await
}

/// Sprawdza dostęp do portali bez wyświetlania okien ze zgodą.
pub async fn check() -> Result<()> {
    register().await?;
    println!("rejestracja programu: OK");
    let gs = GlobalShortcuts::new().await?;
    gs.create_session(Default::default()).await?.close().await?;
    println!("skróty globalne (v{}): OK", gs.version());
    let rd = RemoteDesktop::new().await?;
    let session = rd.create_session(Default::default()).await?;
    let cb = Clipboard::new().await?;
    cb.request(&session, Default::default()).await?;
    session.close().await?;
    println!("wklejanie (v{}) i schowek (v{}): OK", rd.version(), cb.version());
    Ok(())
}

/// GNOME opisuje skrót zdaniem w rodzaju „Proszę nacisnąć <Alt><Super>space”.
fn readable(description: &str) -> String {
    let Some(start) = description.find('<') else { return description.to_owned() };
    let trigger = description[start..].trim().replace('<', "").replace('>', "+");
    let order = ["Ctrl", "Super", "Alt", "Shift"];
    let mut keys: Vec<String> = trigger
        .split('+')
        .map(|k| match k {
            "Control" | "Primary" => "Ctrl".into(),
            "space" => "Spacja".into(),
            k if k.chars().count() == 1 => k.to_uppercase(),
            k => k.into(),
        })
        .collect();
    keys.sort_by_key(|k| order.iter().position(|o| o == k).unwrap_or(order.len()));
    keys.join("+")
}

/// Zwraca opis przypisanego klawisza i strumień wciśnięć.
pub async fn shortcut(trigger: &str) -> Result<(String, mpsc::UnboundedReceiver<(Key, Instant)>)> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let mut down = Box::pin(portal.receive_activated().await?);
    let mut up = Box::pin(portal.receive_deactivated().await?);
    // GNOME pamięta klawisz dla danego identyfikatora, więc inny klawisz musi mieć inny.
    let id = format!("dictate-{}", trigger.to_lowercase().replace('+', "-"));
    let wanted = [NewShortcut::new(id.as_str(), "Dyktowanie: przytrzymaj i mów").preferred_trigger(trigger)];
    let bound = portal
        .bind_shortcuts(&session, &wanted, None, Default::default())
        .await?
        .response()
        .context("skrót nie został zatwierdzony")?;
    let Some(s) = bound.shortcuts().iter().find(|s| s.id() == id) else {
        bail!("GNOME nie przypisał skrótu");
    };
    let label = readable(s.trigger_description());
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let _keep = portal;
        loop {
            let key = tokio::select! {
                Some(e) = down.next() => (e.shortcut_id() == id).then_some(Key::Down),
                Some(e) = up.next() => (e.shortcut_id() == id).then_some(Key::Up),
                // Użytkownik wybrał inny skrót, ten już nikogo nie obchodzi.
                _ = tx.closed() => break,
                else => break,
            };
            if let Some(k) = key {
                if tx.send((k, Instant::now())).is_err() {
                    break;
                }
            }
        }
        let _ = session.close().await;
    });
    Ok((label, rx))
}

/// Kody evdev: 29 Ctrl, 42 Shift, 47 V, 110 Insert.
async fn codes(keys: PasteKeys) -> &'static [u32] {
    match keys {
        PasteKeys::Auto if crate::focus::in_terminal().await => &[29, 42, 47],
        PasteKeys::Auto | PasteKeys::CtrlV => &[29, 47],
        PasteKeys::CtrlShiftV => &[29, 42, 47],
        PasteKeys::ShiftInsert => &[42, 110],
    }
}

/// Awaryjnie, bez sesji portalu: żeby podyktowany tekst nie przepadł.
pub async fn copy(text: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("wl-copy").stdin(std::process::Stdio::piped()).spawn()?;
    child.stdin.take().context("wl-copy bez wejścia")?.write_all(text.as_bytes()).await?;
    let status = tokio::time::timeout(Duration::from_secs(2), child.wait()).await??;
    anyhow::ensure!(status.success(), "wl-copy: {status}");
    Ok(())
}

pub struct Paster {
    keyboard: Keyboard,
    session: Arc<Session<RemoteDesktop>>,
    clipboard: &'static Clipboard,
    /// Ostatni podyktowany tekst; podajemy go programom, które czytają schowek.
    text: Arc<Mutex<String>>,
    taken: Arc<Notify>,
    closed: Arc<AtomicBool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Paster {
    fn drop(&mut self) {
        self.tasks.iter().for_each(|t| t.abort());
    }
}

impl Paster {
    pub async fn new() -> Result<Self> {
        let token_file = data_dir()?.join("portal-token");
        let token = std::fs::read_to_string(&token_file).ok();
        let remote = RemoteDesktop::new().await?;
        // Jeden na cały czas działania programu; strumienie sygnałów muszą go przeżyć.
        let clipboard: &'static Clipboard = Box::leak(Box::new(Clipboard::new().await?));
        let session = Arc::new(
            remote
                .create_session(Default::default())
                .await
                .context("GNOME odmówił sesji wklejania (np. ekran jest zablokowany)")?,
        );
        remote
            .select_devices(
                &session,
                SelectDevicesOptions::default()
                    .set_devices(DeviceType::KEYBOARD)
                    .set_persist_mode(PersistMode::ExplicitlyRevoked)
                    .set_restore_token(token.as_deref()),
            )
            .await?
            .response()
            .context("GNOME odmówił sesji wklejania (np. ekran jest zablokowany)")?;
        clipboard.request(&session, Default::default()).await?;

        let text = Arc::new(Mutex::new(String::new()));
        let taken = Arc::new(Notify::new());
        let mut transfer = Box::pin(clipboard.receive_selection_transfer::<RemoteDesktop>().await?);

        let started = remote
            .start(&session, None, Default::default())
            .await?
            .response()
            .context("brak zgody na wklejanie")?;
        if let Some(t) = started.restore_token() {
            private().write(true).truncate(true).open(&token_file)?.write_all(t.as_bytes())?; // token jest jednorazowy, zawsze zapisujemy nowy
        }
        anyhow::ensure!(started.devices().contains(DeviceType::KEYBOARD), "nie przyznano dostępu do klawiatury");
        anyhow::ensure!(started.is_clipboard_enabled(), "nie przyznano dostępu do schowka");

        let keyboard = Keyboard::connect(remote.connect_to_eis(&session, Default::default()).await?).await?;

        let closed = Arc::new(AtomicBool::new(false));
        let (flag, watched) = (closed.clone(), session.clone());
        let watch_closed = tokio::spawn(async move {
            let Ok(ended) = watched.receive_closed().await else { return };
            std::pin::pin!(ended).next().await;
            flag.store(true, Ordering::Relaxed);
            println!("  GNOME zamknął sesję wklejania; połączę się ponownie przy następnym dyktowaniu");
        });

        let (current, cb, se, tk) = (text.clone(), clipboard, session.clone(), taken.clone());
        let serve = tokio::spawn(async move {
            while let Some((_, mime, serial)) = transfer.next().await {
                let data = TEXT_MIMES.contains(&mime.as_str()).then(|| current.lock().unwrap().clone());
                let (se, tk) = (se.clone(), tk.clone());
                tokio::spawn(async move {
                    let ok = match (data, cb.selection_write(&se, serial).await) {
                        (Some(d), Ok(fd)) => tokio::task::spawn_blocking(move || {
                            std::fs::File::from(std::os::fd::OwnedFd::from(fd)).write_all(d.as_bytes()).is_ok()
                        })
                        .await
                        .unwrap_or(false),
                        _ => false,
                    };
                    let _ = cb.selection_write_done(&se, serial, ok).await;
                    if ok {
                        tk.notify_one();
                    }
                });
            }
        });
        let tasks = vec![watch_closed, serve];
        Ok(Self { keyboard, session, clipboard, text, taken, closed, tasks })
    }

    pub fn held(&self) -> watch::Receiver<Held> {
        self.keyboard.held()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// Wkleja tekst i zostawia go w schowku, żeby można było wkleić go jeszcze raz gdzie indziej.
    /// Zwraca chwilę odebrania tekstu przez program albo None, gdy nikt go nie pobrał.
    pub async fn paste(&self, text: &str, keys: PasteKeys) -> Result<Option<Instant>> {
        let codes = codes(keys).await;
        *self.text.lock().unwrap() = text.to_owned();
        self.clipboard
            .set_selection(&self.session, SetSelectionOptions::default().set_mime_types(&TEXT_MIMES))
            .await?;
        let _ = tokio::time::timeout(Duration::ZERO, self.taken.notified()).await; // stare powiadomienie
        if !self.keyboard.press(codes).await? {
            return Ok(None);
        }
        let taken = tokio::time::timeout(Duration::from_millis(1500), self.taken.notified()).await;
        Ok(taken.is_ok().then(Instant::now))
    }
}

const NOTICE: &str = "update";

/// Powiadomienie z przyciskami. Wraca dopiero po wyborze; samo zamknięcie nic nie zgłasza.
pub async fn offer_update(version: &str, notes: &str) -> Result<Notice> {
    use ashpd::desktop::notification::{Button, Notification, NotificationProxy};
    let proxy = NotificationProxy::new().await?;
    let mut actions = Box::pin(proxy.receive_action_invoked().await?);
    let notice = Notification::new(&format!("Gwarek {version} jest gotowy"))
        .body(notes)
        .default_action("open")
        .button(Button::new("Zaktualizuj", "install"))
        .button(Button::new("Później", "later"));
    proxy.add_notification(NOTICE, notice).await?;
    while let Some(action) = actions.next().await {
        if action.id() == NOTICE {
            let _ = proxy.remove_notification(NOTICE).await;
            return Ok(match action.name() {
                "install" => Notice::Install,
                "later" => Notice::Later,
                _ => Notice::Open,
            });
        }
    }
    bail!("portal powiadomień przestał działać")
}

pub async fn notify(title: &str, body: &str) -> Result<()> {
    use ashpd::desktop::notification::{Notification, NotificationProxy};
    Ok(NotificationProxy::new().await?.add_notification(NOTICE, Notification::new(title).body(body)).await?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcut_names_are_readable() {
        assert_eq!(super::readable("Proszę nacisnąć <Alt><Super>space"), "Super+Alt+Spacja");
        assert_eq!(super::readable("Press <Shift><Control>d"), "Ctrl+Shift+D");
        assert_eq!(super::readable("F9"), "F9");
    }
}
