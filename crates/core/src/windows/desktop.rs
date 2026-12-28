//! Windows: skrót, schowek, wklejanie, powiadomienia i start z systemem.
use crate::hooks;
pub use crate::system::*;
use anyhow::{ensure, Context, Result};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use windows::core::{Interface, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HWND, POINT, RECT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_INSERT, VK_SHIFT, VK_V, VIRTUAL_KEY};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};
use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CF_UNICODETEXT: u32 = 13;
/// Dłużej nie czekamy na puszczenie klawiszy; tekst zostaje wtedy w schowku.
const PATIENCE: Duration = Duration::from_secs(3);

pub fn autostart() -> bool {
    CURRENT_USER.open(RUN).and_then(|k| k.get_string("Gwarek")).is_ok()
}

pub fn set_autostart(on: bool) -> Result<()> {
    let key = CURRENT_USER.create(RUN)?;
    if on {
        key.set_string("Gwarek", format!("\"{}\" --hidden", exe()?.display()))?;
    } else if autostart() {
        key.remove_value("Gwarek")?;
    }
    Ok(())
}

/// Nazwa i ikona, pod którą Windows pokazuje powiadomienia.
pub async fn register_as(app: Option<&Path>) -> Result<()> {
    if let Some(icon) = app {
        let key = CURRENT_USER.create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
        key.set_string("DisplayName", "Gwarek")?;
        key.set_string("IconUri", icon.to_string_lossy())?;
    }
    // SAFETY: napis żyje przez całe wywołanie.
    unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID))? };
    Ok(())
}

pub async fn register() -> Result<()> {
    register_as(None).await
}

pub async fn check() -> Result<()> {
    register().await?;
    let mics = crate::mic::sources().await?;
    println!("mikrofony: {}", mics.iter().map(|m| m.label.as_str()).collect::<Vec<_>>().join(", "));
    println!("aktywne okno: {:?}", active_class());
    Ok(())
}

/// Zwraca opis klawisza i strumień wciśnięć.
pub async fn shortcut(trigger: &str) -> Result<(String, mpsc::UnboundedReceiver<(Key, Instant)>)> {
    let (mods, key, label) = hooks::parse(trigger)?;
    let (tx, rx) = mpsc::unbounded_channel();
    hooks::add(mods, key, tx)?;
    Ok((label, rx))
}

fn active_class() -> String {
    let mut name = [0u16; 64];
    // SAFETY: system wpisuje najwyżej tyle znaków, ile ma bufor.
    let len = unsafe { GetClassNameW(GetForegroundWindow(), &mut name) };
    String::from_utf16_lossy(&name[..len as usize])
}

fn codes(keys: PasteKeys) -> &'static [VIRTUAL_KEY] {
    match keys {
        // Git Bash i PuTTY nie znają Ctrl+V; Terminal Windows, cmd i PowerShell tak.
        PasteKeys::Auto if matches!(active_class().as_str(), "mintty" | "PuTTY") => &[VK_SHIFT, VK_INSERT],
        PasteKeys::Auto | PasteKeys::CtrlV => &[VK_CONTROL, VK_V],
        PasteKeys::CtrlShiftV => &[VK_CONTROL, VK_SHIFT, VK_V],
        PasteKeys::ShiftInsert => &[VK_SHIFT, VK_INSERT],
    }
}

fn is_admin(process: HANDLE) -> windows::core::Result<bool> {
    let (mut token, mut info, mut size) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
    // SAFETY: bufor ma rozmiar struktury, o którą pytamy; uchwyt zamykamy.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let result = GetTokenInformation(token, TokenElevation, Some(&mut info as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut size);
        let _ = CloseHandle(token);
        result?;
    }
    Ok(info.TokenIsElevated != 0)
}

/// Windows po cichu wyrzuca klawisze wysłane do okna administratora.
fn can_type() -> bool {
    // SAFETY: zwykłe pytania o aktywne okno i jego proces.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return false;
        }
        if is_admin(GetCurrentProcess()).unwrap_or(false) {
            return true;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let admin = is_admin(process).unwrap_or(true);
        let _ = CloseHandle(process);
        !admin
    }
}

pub fn set_clipboard(text: &str) -> Result<()> {
    let wide: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    // Inny program może akurat czytać schowek.
    let begun = Instant::now();
    // SAFETY: otwarty schowek zawsze zamykamy, a pamięć po udanym SetClipboardData należy do systemu.
    unsafe {
        while let Err(e) = OpenClipboard(None) {
            ensure!(begun.elapsed() < Duration::from_millis(500), "schowek jest zajęty: {e}");
            std::thread::sleep(Duration::from_millis(5));
        }
        let put = || -> Result<()> {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let to = GlobalLock(memory) as *mut u16;
            ensure!(!to.is_null(), "brak pamięci na schowek");
            std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
            let _ = GlobalUnlock(memory);
            if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(e).context("schowek odmówił");
            }
            Ok(())
        };
        let result = put();
        let _ = CloseClipboard();
        result
    }
}

pub async fn copy(text: &str) -> Result<()> {
    let text = text.to_owned();
    tokio::task::spawn_blocking(move || set_clipboard(&text)).await?
}

pub struct Paster {
    /// Puszczenie klawiszy zgłasza tu sam skrót, więc ten kanał milczy.
    held: watch::Sender<Held>,
}

impl Paster {
    pub async fn new() -> Result<Self> {
        Ok(Self { held: watch::channel(Held::default()).0 })
    }

    pub fn held(&self) -> watch::Receiver<Held> {
        self.held.subscribe()
    }

    pub fn is_closed(&self) -> bool {
        false
    }

    /// Wkleja tekst i zostawia go w schowku. None: nie było gdzie albo jak wkleić.
    pub async fn paste(&self, text: &str, keys: PasteKeys) -> Result<Option<Instant>> {
        let text = text.to_owned();
        tokio::task::spawn_blocking(move || {
            set_clipboard(&text)?;
            // Trzymany Win albo Alt zmieniłby Ctrl+V w coś innego.
            let until = Instant::now() + PATIENCE;
            while hooks::held() != 0 {
                if Instant::now() > until {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            if !can_type() {
                return Ok(None);
            }
            let keys = codes(keys);
            let down = keys.iter().map(|k| hooks::input(*k, false));
            let up = keys.iter().rev().map(|k| hooks::input(*k, true));
            Ok(hooks::send(&down.chain(up).collect::<Vec<_>>()).then(Instant::now))
        })
        .await?
    }
}

/// Czy kursor jest nad prostokątem okna podanym w pikselach CSS (x, y, szerokość, wysokość).
pub fn cursor_over(window: isize, area: [i32; 4]) -> bool {
    let (mut at, mut frame) = (POINT::default(), RECT::default());
    let window = HWND(window as _);
    // SAFETY: same odczyty; po zamknięciu okna zwracają błąd.
    let scale = unsafe {
        if GetCursorPos(&mut at).is_err() || GetWindowRect(window, &mut frame).is_err() {
            return false;
        }
        f64::from(GetDpiForWindow(window)) / 96.0
    };
    let (x, y) = (f64::from(at.x - frame.left) / scale, f64::from(at.y - frame.top) / scale);
    let [left, top, width, height] = area.map(f64::from);
    x >= left && y >= top && x < left + width && y < top + height
}

/// Po aktualizacji nowy program czeka, aż stary zwolni miejsce.
pub fn wait_for_exit(pid: u32) {
    // SAFETY: uchwyt zamykamy; gdy procesu już nie ma, nie ma na co czekać.
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(process, 10_000);
            let _ = CloseHandle(process);
        }
    }
}

// ---------- powiadomienia ----------

/// Powiadomienie musi żyć, dopóki może przyjść jego kliknięcie.
static SHOWN: Mutex<Option<ToastNotification>> = Mutex::new(None);

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn show(title: &str, body: &str, actions: &str, clicked: impl Fn(String) + Send + 'static) -> Result<()> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        "<toast launch=\"open\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual>{actions}</toast>",
        escape(title),
        escape(body)
    )))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&TypedEventHandler::new(move |_, args: windows::core::Ref<windows::core::IInspectable>| {
        clicked(args.ok()?.cast::<ToastActivatedEventArgs>()?.Arguments()?.to_string());
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
    *SHOWN.lock().unwrap() = Some(toast);
    Ok(())
}

/// Powiadomienie z przyciskami. Wraca dopiero po wyborze; samo zamknięcie nic nie zgłasza.
pub async fn offer_update(version: &str, notes: &str) -> Result<Notice> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let actions = "<actions><action content=\"Zaktualizuj\" arguments=\"install\"/><action content=\"Później\" arguments=\"later\"/></actions>";
    show(&format!("Gwarek {version} jest gotowy"), notes, actions, move |a| drop(tx.send(a)))?;
    Ok(match rx.recv().await.context("powiadomienie zniknęło")?.as_str() {
        "install" => Notice::Install,
        "later" => Notice::Later,
        _ => Notice::Open,
    })
}

pub async fn notify(title: &str, body: &str) -> Result<()> {
    show(title, body, "", |_| {})
}

