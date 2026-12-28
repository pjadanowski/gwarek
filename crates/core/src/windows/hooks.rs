//! Skrót i przycisk myszy przez zaczepy niskiego poziomu.
//!
//! `RegisterHotKey` nie mówi, kiedy klawisz puszczono, a bez tego nie ma „przytrzymaj i mów”.
//! Zaczep widzi wszystkie klawisze, więc od razu przepuszcza wszystko poza wybranym skrótem
//! i niczego nie zapamiętuje. Windows nie pokazuje mu klawiszy z okien administratora.
use crate::system::Key;
use anyhow::{bail, Context, Result};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Po tym poznajemy klawisze, które wciskamy sami.
const OWN: usize = 0x4757_4152;
/// Nieprzypisany klawisz: dzięki niemu puszczenie samego Win nie otwiera menu Start.
const MASK: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Trzymany klawisz powtarza się częściej. Dłuższa przerwa to nowe wciśnięcie,
/// a puszczenie przepadło, np. na ekranie blokady.
const LOST: Duration = Duration::from_millis(1200);
const REFRESH: u32 = WM_APP;

pub const SHIFT: u32 = 0x1;
pub const CTRL: u32 = 0x4;
pub const ALT: u32 = 0x8;
pub const WIN: u32 = 0x40;

/// Litery i cyfry poznajemy po miejscu na klawiaturze, resztę po nazwie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Code {
    Scan(u32),
    Named(u16),
}

struct Shortcut {
    mods: u32,
    key: Code,
    tx: UnboundedSender<(Key, Instant)>,
    /// Ostatni znak życia klawisza, który zabraliśmy innym programom.
    down: Option<Instant>,
    /// Zgłosiliśmy wciśnięcie, a jeszcze nie puszczenie.
    on: bool,
}

/// Co zrobić ze zdarzeniem klawiatury.
#[derive(Debug, PartialEq)]
enum Verdict {
    Pass,
    Swallow,
    /// Pochłoń i udaj inny klawisz, żeby Win i Alt nie zadziałały same.
    SwallowAndMask,
}

impl Shortcut {
    fn send(&mut self, key: Key, at: Instant) {
        self.on = key == Key::Down;
        let _ = self.tx.send((key, at));
    }

    fn handle(&mut self, pressed: bool, mods: u32, at: Instant) -> Verdict {
        let repeat = self.down.is_some_and(|t| at - t < LOST);
        match (pressed, repeat) {
            (true, true) => {
                self.down = Some(at);
                Verdict::Swallow
            }
            (true, false) => {
                if self.on {
                    self.send(Key::Up, at);
                }
                self.down = None;
                if mods != self.mods {
                    return Verdict::Pass;
                }
                self.down = Some(at);
                self.send(Key::Down, at);
                if mods & (WIN | ALT) != 0 { Verdict::SwallowAndMask } else { Verdict::Swallow }
            }
            (false, _) => {
                if self.on {
                    self.send(Key::Up, at);
                }
                if self.down.take().is_some() { Verdict::Swallow } else { Verdict::Pass }
            }
        }
    }
}

type Report = Box<dyn Fn(super::mouse::Event) + Send>;

#[derive(Default)]
pub struct Buttons {
    pub report: Option<Report>,
    pub wanted: Option<u16>,
    pub picking: bool,
    /// Wciśnięte przyciski, których nie pokazaliśmy innym programom.
    taken: Vec<u16>,
    on: bool,
}

impl Buttons {
    /// Mówi, czy zabrać zdarzenie innym programom.
    fn handle(&mut self, code: u16, pressed: bool, at: Instant) -> bool {
        use super::mouse::Event;
        let send = |e| if let Some(r) = &self.report { r(e) };
        if pressed {
            let ours = self.wanted == Some(code);
            if self.picking {
                send(Event::Picked(code));
            } else if ours && !self.on {
                send(Event::Key(Key::Down, at));
                self.on = true;
            }
            if (self.picking || ours) && !self.taken.contains(&code) {
                self.taken.push(code);
            }
            self.picking || ours
        } else {
            if self.on && self.wanted == Some(code) {
                send(Event::Key(Key::Up, at));
                self.on = false;
            }
            let before = self.taken.len();
            self.taken.retain(|&c| c != code);
            self.taken.len() != before
        }
    }

    pub fn set(&mut self, wanted: Option<u16>) {
        if self.on && self.wanted != wanted {
            if let Some(r) = &self.report {
                r(super::mouse::Event::Key(Key::Up, Instant::now()));
            }
            self.on = false;
        }
        self.wanted = wanted;
    }
}

#[derive(Default)]
struct State {
    shortcuts: Vec<Shortcut>,
    mouse: Option<Buttons>,
}

static STATE: Mutex<State> = Mutex::new(State { shortcuts: Vec::new(), mouse: None });

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Numer wątku z zaczepami; powstaje przy pierwszym użyciu.
fn thread() -> Result<u32> {
    static THREAD: OnceLock<Option<u32>> = OnceLock::new();
    let started = THREAD.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("hooks".into()).spawn(move || listen(tx)).ok()?;
        rx.recv().ok()
    });
    started.context("nie mogę uruchomić nasłuchu klawiszy")
}

fn refresh() -> Result<()> {
    // SAFETY: wątek ma już kolejkę komunikatów, bo podał swój numer po jej utworzeniu.
    unsafe { PostThreadMessageW(thread()?, REFRESH, WPARAM(0), LPARAM(0))? };
    Ok(())
}

pub fn add(mods: u32, key: Code, tx: UnboundedSender<(Key, Instant)>) -> Result<()> {
    {
        let mut s = state();
        s.shortcuts.retain(|x| !x.tx.is_closed());
        s.shortcuts.push(Shortcut { mods, key, tx, down: None, on: false });
    }
    refresh()
}

pub fn mouse(change: impl FnOnce(&mut Buttons)) -> Result<()> {
    change(state().mouse.get_or_insert_default());
    refresh()
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: sam odczyt stanu klawisza.
    unsafe { GetAsyncKeyState(key.0.into()) < 0 }
}

/// Modyfikatory trzymane w tej chwili.
pub fn held() -> u32 {
    let mut mods = 0;
    for (key, bit) in [(VK_SHIFT, SHIFT), (VK_CONTROL, CTRL), (VK_MENU, ALT), (VK_LWIN, WIN), (VK_RWIN, WIN)] {
        if is_down(key) {
            mods |= bit;
        }
    }
    mods
}

/// Prawy Alt na polskim układzie wciska też lewy Ctrl. To pisanie „ł”, a nie skrót Ctrl+Alt.
fn alt_gr() -> bool {
    is_down(VK_RMENU) && is_down(VK_LCONTROL) && !is_down(VK_RCONTROL) && !is_down(VK_LMENU)
}

pub fn input(key: VIRTUAL_KEY, up: bool) -> INPUT {
    // SAFETY: sama zamiana kodu klawisza.
    let scan = unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) } as u16;
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if key == VK_INSERT {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OWN } } }
}

pub fn send(inputs: &[INPUT]) -> bool {
    // SAFETY: rozmiar odpowiada przekazanym strukturom.
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: przy HC_ACTION system przekazuje tu żywą strukturę.
        let e = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let pressed = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if e.dwExtraInfo != OWN {
            let at = Instant::now();
            let extended = e.flags.contains(LLKHF_EXTENDED);
            let mut verdict = Verdict::Pass;
            {
                let mut s = state();
                let hit = |k: Code| match k {
                    Code::Scan(c) => c == e.scanCode && !extended,
                    Code::Named(v) => u32::from(v) == e.vkCode,
                };
                for x in s.shortcuts.iter_mut().filter(|x| hit(x.key) && !x.tx.is_closed()) {
                    let mods = if alt_gr() { u32::MAX } else { held() };
                    let v = x.handle(pressed, mods, at);
                    if v != Verdict::Pass {
                        verdict = v;
                    }
                }
            }
            if verdict == Verdict::SwallowAndMask {
                send(&[input(MASK, false), input(MASK, true)]);
                // SAFETY: zegar bez okna należy do tego wątku.
                unsafe { SetTimer(None, 0, 100, None) };
            }
            if verdict != Verdict::Pass {
                return LRESULT(1);
            }
        }
    }
    // SAFETY: przekazujemy dalej to, co dostaliśmy.
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let message = w.0 as u32;
    if code == HC_ACTION as i32 && matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP) {
        // SAFETY: przy HC_ACTION system przekazuje tu żywą strukturę.
        let e = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        let button = 0x112 + (e.mouseData >> 16) as u16;
        let ours = state().mouse.as_mut().is_some_and(|m| m.handle(button, message == WM_XBUTTONDOWN, Instant::now()));
        if ours {
            return LRESULT(1);
        }
    }
    // SAFETY: przekazujemy dalej to, co dostaliśmy.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Zaczep działa tylko wtedy, gdy ktoś go potrzebuje.
fn ensure_hook(hook: &mut Option<HHOOK>, wanted: bool, kind: WINDOWS_HOOK_ID, f: HOOKPROC) {
    // SAFETY: funkcje zaczepów są statyczne i żyją tak długo jak program.
    unsafe {
        match (wanted, *hook) {
            (true, None) => match SetWindowsHookExW(kind, f, None, 0) {
                Ok(h) => *hook = Some(h),
                Err(e) => eprintln!("Gwarek: nasłuch: {e}"),
            },
            (false, Some(h)) => {
                let _ = UnhookWindowsHookEx(h);
                *hook = None;
            }
            _ => {}
        }
    }
}

fn listen(ready: std::sync::mpsc::Sender<u32>) {
    let (mut keyboard, mut mouse) = (None, None);
    let mut message = MSG::default();
    // SAFETY: zwykła pętla komunikatów; pierwsze wywołanie tworzy kolejkę wątku.
    unsafe {
        // Zaczep, który się spóźnia, spowalnia pisanie w całym systemie.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match message.message {
                REFRESH => {
                    let s = state();
                    let (keys, buttons) = (!s.shortcuts.is_empty(), s.mouse.as_ref().is_some_and(|m| m.wanted.is_some() || m.picking));
                    drop(s);
                    ensure_hook(&mut keyboard, keys, WH_KEYBOARD_LL, Some(on_key));
                    ensure_hook(&mut mouse, buttons, WH_MOUSE_LL, Some(on_mouse));
                }
                // Puszczenie samego Win albo Alt też kończy nagranie.
                WM_TIMER => {
                    let mut s = state();
                    let now = held();
                    for x in s.shortcuts.iter_mut().filter(|x| x.on && now & x.mods != x.mods) {
                        x.send(Key::Up, Instant::now());
                    }
                    if !s.shortcuts.iter().any(|x| x.on) {
                        let _ = KillTimer(None, message.wParam.0);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Zapis portalu, np. `LOGO+ALT+space`, na klawisze i nazwę dla człowieka.
pub fn parse(trigger: &str) -> Result<(u32, Code, String)> {
    let mut parts: Vec<&str> = trigger.split('+').collect();
    let name = parts.pop().filter(|n| !n.is_empty()).context("pusty skrót")?;
    let mut mods = 0;
    for p in parts {
        mods |= match p {
            "LOGO" => WIN,
            "CTRL" => CTRL,
            "ALT" => ALT,
            "SHIFT" => SHIFT,
            _ => bail!("nieznany klawisz: {p}"),
        };
    }
    let rows = [("1234567890", 0x02), ("qwertyuiop", 0x10), ("asdfghjkl", 0x1e), ("zxcvbnm", 0x2c)];
    let lower = name.to_lowercase();
    let placed = rows.iter().find_map(|(row, first)| Some(Code::Scan(first + row.find(&lower).filter(|_| lower.len() == 1)? as u32)));
    let (key, label) = match name {
        _ if placed.is_some() => (placed.context("klawisz")?, name.to_uppercase()),
        "space" => (Code::Named(VK_SPACE.0), "Spacja".into()),
        "grave" => (Code::Scan(0x29), "`".into()),
        "minus" => (Code::Scan(0x0c), "-".into()),
        "equal" => (Code::Scan(0x0d), "=".into()),
        "semicolon" => (Code::Scan(0x27), ";".into()),
        "comma" => (Code::Scan(0x33), ",".into()),
        "period" => (Code::Scan(0x34), ".".into()),
        "slash" => (Code::Scan(0x35), "/".into()),
        "Insert" => (Code::Named(VK_INSERT.0), "Insert".into()),
        "Delete" => (Code::Named(VK_DELETE.0), "Delete".into()),
        "Home" => (Code::Named(VK_HOME.0), "Home".into()),
        "End" => (Code::Named(VK_END.0), "End".into()),
        "Prior" => (Code::Named(VK_PRIOR.0), "Page Up".into()),
        "Next" => (Code::Named(VK_NEXT.0), "Page Down".into()),
        "Up" => (Code::Named(VK_UP.0), "↑".into()),
        "Down" => (Code::Named(VK_DOWN.0), "↓".into()),
        "Left" => (Code::Named(VK_LEFT.0), "←".into()),
        "Right" => (Code::Named(VK_RIGHT.0), "→".into()),
        "Pause" => (Code::Named(VK_PAUSE.0), "Pause".into()),
        "Scroll_Lock" => (Code::Named(VK_SCROLL.0), "Scroll Lock".into()),
        "Menu" => (Code::Named(VK_APPS.0), "Menu".into()),
        _ => match name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
            Some(n @ 1..=24) => (Code::Named(VK_F1.0 + n - 1), name.into()),
            _ => bail!("nieznany klawisz: {name}"),
        },
    };
    // Tych skrótów Windows nie oddaje żadnemu programowi.
    if (mods == WIN && lower == "l") || (mods == CTRL | ALT && name == "Delete") {
        bail!("ten skrót należy do Windowsa");
    }
    let names = [(CTRL, "Ctrl"), (WIN, "Win"), (ALT, "Alt"), (SHIFT, "Shift")];
    let mut label_parts: Vec<&str> = names.iter().filter(|(m, _)| mods & m != 0).map(|(_, n)| *n).collect();
    label_parts.push(&label);
    Ok((mods, key, label_parts.join("+")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mouse::Event;
    use std::sync::Arc;

    #[test]
    fn parses_what_the_settings_window_saves() {
        assert_eq!(parse("LOGO+ALT+space").unwrap(), (WIN | ALT, Code::Named(0x20), "Win+Alt+Spacja".into()));
        assert_eq!(parse("CTRL+ALT+g").unwrap(), (CTRL | ALT, Code::Scan(0x22), "Ctrl+Alt+G".into()));
        assert_eq!(parse("F9").unwrap(), (0, Code::Named(0x78), "F9".into()));
        assert!(parse("LOGO+l").is_err() && parse("ALT+").is_err() && parse("ALT+asdf").is_err());
    }

    #[test]
    fn shortcut_reports_one_press_and_one_release() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut s = Shortcut { mods: WIN | ALT, key: Code::Named(0x20), tx, down: None, on: false };
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(s.handle(true, 0, ms(0)), Verdict::Pass);
        assert_eq!(s.handle(false, 0, ms(1)), Verdict::Pass);
        assert_eq!(s.handle(true, WIN | ALT, ms(10)), Verdict::SwallowAndMask);
        assert_eq!(s.handle(true, WIN | ALT, ms(500)), Verdict::Swallow);
        // Win puszczony wcześniej: spacja dalej nie trafia do dokumentu.
        s.send(Key::Up, ms(600));
        assert_eq!(s.handle(true, 0, ms(700)), Verdict::Swallow);
        assert_eq!(s.handle(false, 0, ms(710)), Verdict::Swallow);
        // Zgubione puszczenie nie blokuje następnego nagrania.
        assert_eq!(s.handle(true, WIN | ALT, ms(1000)), Verdict::SwallowAndMask);
        assert_eq!(s.handle(true, WIN | ALT, ms(9000)), Verdict::SwallowAndMask);
        let mut got = Vec::new();
        while let Ok((k, _)) = rx.try_recv() {
            got.push(k);
        }
        assert_eq!(got, [Key::Down, Key::Up, Key::Down, Key::Up, Key::Down]);
    }

    #[test]
    fn only_the_chosen_button_is_taken() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let report: Report = Box::new(move |e| log.lock().unwrap().push(match e {
            Event::Key(k, _) => format!("{k:?}"),
            Event::Picked(c) => format!("{c:#x}"),
        }));
        let mut b = Buttons { report: Some(report), wanted: Some(0x113), ..Default::default() };
        let t = Instant::now();
        assert!(!b.handle(0x114, true, t) && !b.handle(0x114, false, t));
        assert!(b.handle(0x113, true, t) && b.handle(0x113, false, t));
        b.picking = true;
        assert!(b.handle(0x114, true, t));
        b.picking = false;
        assert!(b.handle(0x114, false, t));
        assert!(b.handle(0x113, true, t));
        b.set(None);
        assert!(b.handle(0x113, false, t));
        assert_eq!(*seen.lock().unwrap(), ["Down", "Up", "0x114", "Down", "Up"]);
    }
}
