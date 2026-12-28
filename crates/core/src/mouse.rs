//! Przycisk myszy jako drugi skrót.
//!
//! Portal GNOME zna tylko klawiaturę, więc dodatkowe przyciski czytamy prosto z `/dev/input`.
//! Wymaga to jednorazowej zgody administratora: reguła udev otwiera same myszy, bez klawiatur.
//! Wybrany przycisk dostaje w jądrze nieużywany kod, żeby np. nie cofał stron w przeglądarce.
use crate::desktop::Key;
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RULE: &str = "/etc/udev/rules.d/70-gwarek-mouse.rules";
/// Tylko urządzenia, które są myszą i nie są przy okazji klawiaturą.
const RULE_TEXT: &str = r#"SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_MOUSE}=="1", ENV{ID_INPUT_KEYBOARD}!="1", TAG+="uaccess""#;

const EV_KEY: u16 = 1;
const EV_REL: u32 = 2;
const EV_MSC: u32 = 4;
const BTN_LEFT: u16 = 0x110;
/// Lewy, prawy i środkowy zostają w spokoju.
const FIRST: u16 = 0x113;
const LAST: u16 = 0x11f;
/// Poza zakresami, które libinput uważa za klawisze i przyciski, więc pulpit go pomija.
const SINK: u16 = 0x2f8;
const RESCAN: Duration = Duration::from_secs(3);

pub fn usable(code: u16) -> bool {
    (FIRST..=LAST).contains(&code)
}

pub enum Event {
    /// Wybrany przycisk wciśnięto albo puszczono.
    Key(Key, Instant),
    /// Przycisk naciśnięty podczas wybierania w ustawieniach.
    Picked(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Ok,
    Denied,
    /// Nie ma myszy z dodatkowymi przyciskami.
    Missing,
}

#[derive(Default)]
struct Wanted {
    button: Option<u16>,
    picking: bool,
    closing: bool,
}

pub struct Mouse {
    wanted: Arc<Mutex<Wanted>>,
    wake: Mutex<UnixStream>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Mouse {
    /// Dopóki nie wybrano przycisku, żadne urządzenie nie jest otwarte.
    pub fn start(report: impl Fn(Event) + Send + 'static) -> Result<Self> {
        let (wake, woken) = UnixStream::pair()?;
        woken.set_nonblocking(true)?;
        let wanted = Arc::new(Mutex::new(Wanted::default()));
        let shared = wanted.clone();
        let thread = std::thread::Builder::new().name("mouse".into()).spawn(move || listen(&shared, woken, &report))?;
        Ok(Self { wanted, wake: Mutex::new(wake), thread: Mutex::new(Some(thread)) })
    }

    fn change(&self, f: impl FnOnce(&mut Wanted)) {
        f(&mut self.wanted.lock().unwrap());
        let _ = self.wake.lock().unwrap().write_all(&[1]);
    }

    pub fn set(&self, button: Option<u16>) {
        self.change(|w| w.button = button.filter(|&b| usable(b)));
    }

    pub fn pick(&self, on: bool) {
        self.change(|w| w.picking = on);
    }

    /// Oddaje przyciskowi zwykłe działanie. Wołać przed końcem programu.
    pub fn close(&self) {
        self.change(|w| w.closing = true);
        if let Some(t) = self.thread.lock().unwrap().take() {
            let _ = t.join();
        }
    }
}

// ---------- jądro ----------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Keymap {
    flags: u8,
    len: u8,
    index: u16,
    keycode: u32,
    scancode: [u8; 32],
}

#[repr(C)]
struct Mask {
    kind: u32,
    size: u32,
    codes: u64,
}

const fn request(dir: u64, nr: u64, size: usize) -> u64 {
    dir << 30 | (size as u64) << 16 | (b'E' as u64) << 8 | nr
}
const GET_KEYMAP: u64 = request(2, 0x04, size_of::<Keymap>());
const SET_KEYMAP: u64 = request(1, 0x04, size_of::<Keymap>());
const SET_MASK: u64 = request(1, 0x93, size_of::<Mask>());

fn ioctl<T>(file: &File, request: u64, arg: &mut T) -> std::io::Result<()> {
    // SAFETY: każde żądanie wyżej ma w sobie rozmiar struktury, którą tu przekazujemy.
    match unsafe { libc::ioctl(file.as_raw_fd(), request as _, arg as *mut T) } {
        -1 => Err(std::io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Kod przycisku myszy HID o danym scancode (strona 9, przyciski liczone od 1).
fn standard(scancode: u32) -> Option<u16> {
    let n = scancode.checked_sub(0x9_0001)?;
    (n < 16).then(|| BTN_LEFT + n as u16)
}

struct Device {
    file: File,
    /// Przycisk, którego kod podmieniliśmy.
    taken: Option<u16>,
}

impl Device {
    fn open(path: &Path) -> std::io::Result<Self> {
        let file = File::options().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path)?;
        // Ruch myszy budziłby nas do tysiąca razy na sekundę.
        for kind in [EV_REL, EV_MSC] {
            let _ = ioctl(&file, SET_MASK, &mut Mask { kind, size: 0, codes: 0 });
        }
        let device = Self { file, taken: None };
        // Ślad po Gwarku, który nie zdążył posprzątać.
        device.remap(|scan, code| (code == SINK).then(|| standard(scan)).flatten());
        Ok(device)
    }

    /// Zmienia kody przycisków według `rule(scancode, kod)`. Zwraca, czy coś zmienił.
    fn remap(&self, rule: impl Fn(u32, u16) -> Option<u16>) -> bool {
        let mut changed = false;
        for index in 0..512 {
            let mut entry = Keymap { flags: 1, len: 4, index, ..Default::default() };
            if ioctl(&self.file, GET_KEYMAP, &mut entry).is_err() {
                break;
            }
            let scan = u32::from_ne_bytes([entry.scancode[0], entry.scancode[1], entry.scancode[2], entry.scancode[3]]);
            if let Some(code) = rule(scan, entry.keycode as u16) {
                let mut new = Keymap { flags: 0, len: 4, index: 0, keycode: code.into(), scancode: entry.scancode };
                changed |= ioctl(&self.file, SET_KEYMAP, &mut new).is_ok();
            }
        }
        changed
    }

    /// Przejmuje przycisk, a poprzedni oddaje. Mysz, która tego nie umie, działa dalej,
    /// tylko przycisk robi też to, co zwykle.
    fn take(&mut self, button: Option<u16>) {
        if self.taken == button {
            return;
        }
        if let Some(old) = self.taken.take() {
            self.remap(|scan, code| (code == SINK && standard(scan) == Some(old)).then_some(old));
        }
        if let Some(new) = button {
            if self.remap(|scan, code| (code == new && standard(scan) == Some(new)).then_some(SINK)) {
                self.taken = Some(new);
            }
        }
    }

    /// Zmiany przycisków od ostatniego razu; `None`, gdy mysz odłączono.
    fn read(&mut self) -> Option<Vec<(u16, bool)>> {
        const SIZE: usize = size_of::<libc::input_event>();
        let mut buf = [0u8; SIZE * 32];
        let mut out = Vec::new();
        loop {
            match self.file.read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => {
                    for e in buf[..n].chunks_exact(SIZE) {
                        let e = &e[SIZE - 8..];
                        let (kind, code) = (u16::from_ne_bytes([e[0], e[1]]), u16::from_ne_bytes([e[2], e[3]]));
                        let value = i32::from_ne_bytes([e[4], e[5], e[6], e[7]]);
                        let code = if code == SINK { self.taken.unwrap_or(code) } else { code };
                        if kind == EV_KEY && value != 2 && usable(code) {
                            out.push((code, value == 1));
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Some(out),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.take(None);
    }
}

/// Myszy z dodatkowymi przyciskami. Opis w sysfs można czytać bez uprawnień.
fn mice() -> Vec<PathBuf> {
    // Tylko w kompilacji testowej: potok zamiast myszy.
    if let Some(fake) = option_env!("GWAREK_TEST_MOUSE") {
        return vec![fake.into()];
    }
    let Ok(dir) = std::fs::read_dir("/sys/class/input") else { return Vec::new() };
    dir.flatten()
        .filter(|e| {
            let has = |kind: &str| std::fs::read_to_string(e.path().join("device/capabilities").join(kind)).unwrap_or_default();
            e.file_name().to_string_lossy().starts_with("event") && is_mouse(&has("key"), &has("rel"))
        })
        .map(|e| Path::new("/dev/input").join(e.file_name()))
        .collect()
}

/// `key` i `rel` to maski bitowe z sysfs: słowa szesnastkowe, najstarsze pierwsze.
fn is_mouse(key: &str, rel: &str) -> bool {
    let word = |mask: &str, n: usize| mask.split_whitespace().rev().nth(n).and_then(|w| u64::from_str_radix(w, 16).ok()).unwrap_or(0);
    let buttons = word(key, BTN_LEFT as usize / 64) >> (BTN_LEFT % 64);
    // Klawiatura z przyciskami myszy ma też litery: tych nie ruszamy.
    let letters = word(key, 0) >> 16 & 0x3ff;
    buttons & 1 != 0 && buttons & 0xfff8 != 0 && word(rel, 0) & 3 == 3 && letters == 0
}

pub fn access() -> Access {
    let mice = mice();
    if mice.is_empty() {
        Access::Missing
    } else if mice.iter().any(|p| File::open(p).is_ok()) {
        Access::Ok
    } else {
        Access::Denied
    }
}

/// Pyta o hasło administratora i otwiera albo zamyka dostęp do myszy.
pub fn allow(on: bool) -> Result<()> {
    let script = if on {
        format!("printf '%s\\n' '{RULE_TEXT}' > {RULE} && chmod 644 {RULE} && udevadm control --reload && udevadm trigger --settle --action=change --subsystem-match=input --property-match=ID_INPUT_MOUSE=1")
    } else {
        let nodes: Vec<_> = mice().iter().map(|p| p.display().to_string()).collect();
        format!("rm -f {RULE} && udevadm control --reload && setfacl -b {}", nodes.join(" "))
    };
    let status = std::process::Command::new("pkexec").args(["/bin/sh", "-c", &script]).status().context("nie mogę zapytać o hasło (brak pkexec)")?;
    // 126: użytkownik zamknął okno z hasłem, 127: hasło się nie zgadza.
    ensure!(!matches!(status.code(), Some(126 | 127)), "bez hasła administratora się nie uda");
    ensure!(status.success(), "system nie zmienił dostępu do myszy ({status})");
    if on {
        // Uprawnienia pojawiają się chwilę po regule.
        for _ in 0..20 {
            if access() == Access::Ok {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        anyhow::bail!("dostęp jeszcze nie działa, podłącz mysz ponownie");
    }
    Ok(())
}

/// Czy reguła jest już w systemie.
pub fn allowed() -> bool {
    Path::new(RULE).exists()
}

fn listen(wanted: &Mutex<Wanted>, mut woken: UnixStream, report: &dyn Fn(Event)) {
    let mut devices: HashMap<PathBuf, Device> = HashMap::new();
    let mut scanned: Option<Instant> = None;
    // Która mysz trzyma teraz przycisk: gdy zniknie, nagranie nie może wisieć.
    let mut down: Option<PathBuf> = None;
    loop {
        let (button, picking, closing) = {
            let w = wanted.lock().unwrap();
            (w.button, w.picking, w.closing)
        };
        let idle = closing || (button.is_none() && !picking);
        if idle {
            devices.clear();
            scanned = None;
        } else if scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
            let found = mice();
            devices.retain(|p, _| found.contains(p));
            for path in found {
                if !devices.contains_key(&path) {
                    if let Ok(d) = Device::open(&path) {
                        devices.insert(path, d);
                    }
                }
            }
            scanned = Some(Instant::now());
        }
        devices.values_mut().for_each(|d| d.take(button));
        if down.as_ref().is_some_and(|p| !devices.contains_key(p)) {
            down = None;
            report(Event::Key(Key::Up, Instant::now()));
        }
        if closing {
            return;
        }

        let paths: Vec<PathBuf> = devices.keys().cloned().collect();
        let mut fds: Vec<libc::pollfd> = std::iter::once(woken.as_raw_fd())
            .chain(paths.iter().map(|p| devices[p].file.as_raw_fd()))
            .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 })
            .collect();
        let timeout = if idle { -1 } else { RESCAN.as_millis() as i32 };
        // SAFETY: wskaźnik i długość opisują żywy wektor.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) };
        let at = Instant::now();
        while matches!(woken.read(&mut [0; 16]), Ok(1..)) {}
        for (path, _) in paths.iter().zip(&fds[1..]).filter(|(_, fd)| fd.revents != 0) {
            let Some(changes) = devices.get_mut(path).and_then(Device::read) else {
                devices.remove(path);
                continue;
            };
            for (code, pressed) in changes {
                if picking {
                    if pressed {
                        report(Event::Picked(code));
                    }
                } else if Some(code) == button && pressed && down.is_none() {
                    down = Some(path.clone());
                    report(Event::Key(Key::Down, at));
                }
                if !pressed && Some(code) == button && down.as_ref() == Some(path) {
                    down = None;
                    report(Event::Key(Key::Up, at));
                }
            }
        }
    }
}

/// Diagnostyka: pokazuje dodatkowe przyciski, opcjonalnie przejmuje jeden z nich.
pub fn probe(button: Option<u16>, seconds: u64) -> Result<()> {
    println!("dostęp: {:?}, myszy: {:?}", access(), mice());
    let begun = Instant::now();
    let mouse = Mouse::start(move |e| match e {
        Event::Key(k, _) => println!("{:?} {k:?}", begun.elapsed()),
        Event::Picked(code) => println!("{:?} przycisk {code:#x}", begun.elapsed()),
    })?;
    mouse.set(button);
    mouse.pick(button.is_none());
    std::thread::sleep(Duration::from_secs(seconds));
    mouse.close();
    println!("koniec");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rozpoznaje_myszy_po_opisie_z_sysfs() {
        // Corsair Harpoon, mysz z odbiornika Keychron, zwykła trzyprzyciskowa, klawiatura.
        assert!(is_mouse("ffffffff0000 0 0 0 0", "1943"));
        assert!(is_mouse("ff0000 0 0 0 0", "1943"));
        assert!(!is_mouse("70000 0 0 0 0", "3"));
        assert!(!is_mouse("ff0000 0 1130ffb8b17d007 ffff7bfad951dfff ffbeffdfffefffff fffffffffffffffe", "1943"));
        assert!(!is_mouse("ff0000 0 0 0 0", "0"));
    }

    #[test]
    fn tylko_dodatkowe_przyciski() {
        assert_eq!(standard(0x90001), Some(0x110));
        assert_eq!(standard(0x90004), Some(0x113));
        assert_eq!(standard(0x90011), None);
        assert_eq!(standard(0xc00e9), None);
        assert!(!usable(0x112) && usable(0x113) && !usable(SINK));
    }
}
