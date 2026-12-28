//! Wirtualna klawiatura przez libei. W odróżnieniu od zwykłych wywołań portalu widzi też
//! klawisze trzymane przez użytkownika, więc może poczekać, aż puści skrót.
use crate::system::Held;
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
