//! Wirtualna klawiatura przez libei. W odróżnieniu od zwykłych wywołań portalu widzi też
//! klawisze trzymane przez użytkownika, więc może poczekać, aż puści skrót.
use anyhow::{Context, Result};
use futures_util::StreamExt;
use reis::ei;
use reis::event::{Connection, Device, DeviceCapability, EiEvent};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};

/// Caps Lock i Num Lock nie przeszkadzają we wklejaniu.
const LOCKS: u32 = 0x2 | 0x10;
/// Dłużej nie czekamy na puszczenie klawiszy; tekst zostaje wtedy w schowku.
const PATIENCE: Duration = Duration::from_secs(3);

/// Modyfikatory trzymane teraz i wszystkie widziane dotąd (maski XKB).
#[derive(Clone, Copy, Default)]
pub struct Held {
    now: u32,
    ever: u32,
    /// Kiedy ostatnio któryś puszczono.
    let_go: Option<Instant>,
}

impl Held {
    fn update(&mut self, now: u32) {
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
        "Super" => 0x40,
        _ => 0,
    };
    shortcut.split('+').map(bit).sum()
}

struct Press {
    keys: &'static [u32],
    until: Instant,
    reply: oneshot::Sender<bool>,
}

pub struct Keyboard {
    tx: mpsc::UnboundedSender<Press>,
    held: watch::Receiver<Held>,
}

impl Keyboard {
    pub async fn connect(fd: OwnedFd) -> Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        let (ready_tx, ready) = oneshot::channel();
        let (held_tx, held) = watch::channel(Held::default());
        // Strumień zdarzeń reis nie jest Send, dlatego ma własny wątek.
        std::thread::spawn(move || {
            let run = || -> Result<()> {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
                rt.block_on(serve(UnixStream::from(fd), rx, ready_tx, held_tx))
            };
            if let Err(e) = run() {
                eprintln!("  klawiatura: {e:#}");
            }
        });
        tokio::time::timeout(Duration::from_secs(3), ready)
            .await
            .context("GNOME nie udostępnił klawiatury na czas")?
            .context("GNOME nie udostępnił klawiatury")?;
        Ok(Self { tx, held })
    }

    /// Modyfikatory (Super, Alt...), które użytkownik właśnie trzyma.
    pub fn held(&self) -> watch::Receiver<Held> {
        self.held.clone()
    }

    /// Wciska klawisze (kody evdev), gdy użytkownik puści Super, Alt itd.
    /// `false`: nie puścił ich na czas i nic nie wciśnięto.
    pub async fn press(&self, keys: &'static [u32]) -> Result<bool> {
        let (reply, done) = oneshot::channel();
        self.tx.send(Press { keys, until: Instant::now() + PATIENCE, reply }).ok().context("klawiatura rozłączona")?;
        done.await.context("klawiatura rozłączona")
    }
}

async fn serve(
    socket: UnixStream,
    mut rx: mpsc::UnboundedReceiver<Press>,
    ready: oneshot::Sender<()>,
    report: watch::Sender<Held>,
) -> Result<()> {
    let context = ei::Context::new(socket)?;
    let (conn, mut events) = context.handshake_tokio("gwarek", ei::handshake::ContextType::Sender).await?;
    let mut ready = Some(ready);
    let mut device: Option<Device> = None;
    let mut held = 0;
    let mut waiting: Option<Press> = None;
    let mut sequence = 0;
    loop {
        let until = waiting.as_ref().map_or_else(Instant::now, |p| p.until);
        tokio::select! {
            event = events.next() => match event.context("GNOME zamknął klawiaturę")?? {
                EiEvent::SeatAdded(e) => {
                    e.seat.bind_capabilities(DeviceCapability::Keyboard.into());
                    conn.flush()?;
                }
                // Po zmianie układu klawiatury GNOME tworzy urządzenie od nowa.
                EiEvent::DeviceResumed(e) if e.device.has_capability(DeviceCapability::Keyboard) => {
                    device = Some(e.device);
                    if let Some(r) = ready.take() {
                        let _ = r.send(());
                    }
                }
                EiEvent::DevicePaused(e) if device.as_ref() == Some(&e.device) => device = None,
                EiEvent::DeviceRemoved(e) if device.as_ref() == Some(&e.device) => device = None,
                EiEvent::KeyboardModifiers(e) => {
                    held = e.depressed & !LOCKS;
                    report.send_modify(|h| h.update(held));
                }
                EiEvent::Disconnected(_) => anyhow::bail!("GNOME rozłączył klawiaturę"),
                _ => {}
            },
            press = rx.recv() => match press {
                Some(p) => waiting = Some(p),
                None => return Ok(()),
            },
            _ = tokio::time::sleep_until(until.into()), if waiting.is_some() => {
                if let Some(p) = waiting.take() {
                    let _ = p.reply.send(false);
                }
            }
        }
        if held != 0 {
            continue;
        }
        if let (Some(d), true) = (&device, waiting.is_some()) {
            sequence += 1;
            let Some(p) = waiting.take() else { continue };
            tap(&conn, d, p.keys, sequence)?;
            let _ = p.reply.send(true);
        }
    }
}

fn tap(conn: &Connection, device: &Device, keys: &[u32], sequence: u32) -> Result<()> {
    use ei::keyboard::KeyState::{Press, Released};
    let keyboard = device.interface::<ei::Keyboard>().context("urządzenie bez klawiatury")?;
    let raw = device.device();
    raw.start_emulating(conn.serial(), sequence);
    let down = keys.iter().map(|k| (*k, Press));
    let up = keys.iter().rev().map(|k| (*k, Released));
    for (key, state) in down.chain(up) {
        keyboard.key(key, state);
        raw.frame(conn.serial(), now_us());
    }
    raw.stop_emulating(conn.serial());
    conn.flush()?;
    Ok(())
}

/// libei oczekuje czasu CLOCK_MONOTONIC w mikrosekundach; /proc/uptime byłby zbyt zgrubny.
fn now_us() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_released_shortcut_modifiers() {
        let mask = modifiers("Super+Alt+Spacja");
        assert_eq!(mask, 0x48);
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
        let mask = 0x48;
        let first = Instant::now();
        let mut held = Held::default();
        assert!(!held.is_repeat(mask, first, first + PATIENCE));
        held.update(mask);
        assert!(held.is_repeat(mask, first, first + PATIENCE));
        std::thread::sleep(Duration::from_millis(2));
        held.update(0);
        assert!(!held.is_repeat(mask, first, first + PATIENCE));
        assert!(held.is_repeat(mask, first, first + Duration::from_millis(1)));
    }
}
