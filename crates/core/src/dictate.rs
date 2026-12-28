//! Pętla dyktowania: skrót lub kliknięcie -> mikrofon -> tekst -> wklejenie.
use crate::desktop::{Key, PasteKeys, Paster};
use crate::history::History;
use crate::keyboard::{modifiers, Held};
use crate::engine::{models_dir, Engine, Msg, Outcome};
use crate::mic::{self, Mic, Source};
use crate::settings::Store;
use anyhow::{Context, Result};
use serde::Serialize;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};

/// Krótsze wciśnięcie włącza tryb bez trzymania.
const TAP: Duration = Duration::from_millis(300);
/// Mikrofon oddaje dźwięk z opóźnieniem, więc ostatnie słowo musi jeszcze dopłynąć.
const TAIL: Duration = Duration::from_millis(80);
/// Zapomniane nagrywanie kończy się samo.
const MAX_RECORDING: Duration = Duration::from_secs(180);

/// Flagi z terminala. Mają pierwszeństwo przed ustawieniami.
pub struct Options {
    pub trigger: Option<String>,
    pub paste: PasteKeys,
    pub mic: Option<String>,
    pub threads: i32,
    /// Po tylu sekundach ciszy kończy się nagrywanie bez trzymania; 0 wyłącza.
    pub auto_stop: Option<f32>,
}

impl Options {
    /// `--trigger=`, `--paste=`, `--mic=`, `--threads=`, `--auto-stop=`
    pub fn from_args(args: &[String]) -> Result<Self> {
        let opt = |name: &str| args.iter().find_map(|a| a.strip_prefix(&format!("--{name}=")));
        Ok(Self {
            trigger: opt("trigger").map(str::to_owned),
            paste: match opt("paste").unwrap_or("auto") {
                "auto" => PasteKeys::Auto,
                "ctrl-v" => PasteKeys::CtrlV,
                "ctrl-shift-v" => PasteKeys::CtrlShiftV,
                "shift-insert" => PasteKeys::ShiftInsert,
                other => anyhow::bail!("nieznany sposób wklejania: {other}"),
            },
            mic: opt("mic").map(str::to_owned),
            threads: opt("threads").and_then(|v| v.parse().ok()).unwrap_or(4),
            auto_stop: opt("auto-stop").and_then(|v| v.parse().ok()),
        })
    }
}

/// Co pokazuje pigułka.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Ui {
    /// Pierwsze uruchomienie nie jest skończone; pigułka odsyła do okna.
    Setup,
    Loading { label: String },
    Ready { keys: String, mic: String },
    /// Zmienił się skrót albo mikrofon.
    Changed { keys: String, mic: String },
    Listening,
    Handsfree,
    Level { value: f32 },
    Working,
    /// Przybył wpis w historii.
    Saved,
    Done { text: String },
    Info { text: String },
    Error { text: String },
    Cancelled,
}

/// Polecenia z pigułki.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Toggle,
    /// Wybrany przycisk myszy.
    Mouse(Key, Instant),
    Cancel,
    /// Zmieniono ustawienia: sprawdź mikrofon i skrót.
    Reload,
}

pub type Report = Arc<dyn Fn(Ui) + Send + Sync>;

/// Wkleja, a gdy GNOME zamknął sesję, łączy się ponownie i próbuje jeszcze raz.
async fn paste(paster: &mut Option<Paster>, text: &str, keys: PasteKeys) -> Result<Option<Instant>> {
    for _ in 0..2 {
        if paster.as_ref().is_none_or(Paster::is_closed) {
            *paster = None; // najpierw kończymy starą sesję
            *paster = Some(Paster::new().await?);
        }
        let Some(p) = paster.as_ref() else { continue };
        match p.paste(text, keys).await {
            Ok(done) => return Ok(done),
            Err(e) => {
                println!("  sesja wklejania nie odpowiada ({e:#}), łączę ponownie");
                *paster = None;
            }
        }
    }
    anyhow::bail!("wklejanie nie działa mimo ponownego połączenia")
}

/// Awaryjnie, bez sesji portalu: żeby podyktowany tekst nie przepadł.
async fn copy(text: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new("wl-copy").stdin(std::process::Stdio::piped()).spawn()?;
    child.stdin.take().context("wl-copy bez wejścia")?.write_all(text.as_bytes()).await?;
    let status = tokio::time::timeout(Duration::from_secs(2), child.wait()).await??;
    anyhow::ensure!(status.success(), "wl-copy: {status}");
    Ok(())
}

/// GNOME nie zgłasza puszczenia skrótu, gdy Super lub Alt puszczono przed Spacją,
/// więc sami patrzymy, czy modyfikatory skrótu są jeszcze trzymane.
async fn modifier_released(held: &mut Option<watch::Receiver<Held>>, mask: u32, since: Instant) {
    // Wieść o wciśnięciu Super i Alt idzie inną drogą niż skrót i może się chwilę spóźnić.
    tokio::time::sleep_until((since + Duration::from_millis(100)).into()).await;
    if let Some(rx) = held {
        if rx.wait_for(|h| h.released(mask)).await.is_ok() {
            return;
        }
    }
    std::future::pending().await
}

/// Mikrofon z flagi musi istnieć; ten z ustawień może być akurat odłączony.
fn pick(list: &[Source], opts: &Options, store: &Store) -> Result<Option<Source>> {
    if opts.mic.is_some() {
        return mic::choose(list, opts.mic.as_deref());
    }
    let wanted = store.get().mic;
    mic::choose(list, wanted.as_deref()).or_else(|_| mic::choose(list, None))
}

fn mic_name(source: &Option<Source>) -> String {
    source.as_ref().map_or("domyślny mikrofon systemu".into(), |s| s.label.clone())
}

pub async fn run(
    opts: &Options,
    store: Arc<Store>,
    history: Arc<History>,
    ui: Report,
    cmds: &mut mpsc::UnboundedReceiver<Cmd>,
) -> Result<()> {
    ui(Ui::Loading { label: "Wczytuję model".into() });
    let threads = opts.threads;
    let engine = tokio::task::spawn_blocking(move || Engine::load(threads)).await??;
    let (tx, rx) = std::sync::mpsc::channel();
    let (quiet, mut silence) = mpsc::unbounded_channel();
    std::thread::spawn(move || engine.serve(rx, quiet));
    ui(Ui::Loading { label: "Czekam na zgodę GNOME".into() });
    // GNOME odmawia sesji m.in. przy zablokowanym ekranie; wtedy spróbujemy przy wklejaniu.
    let mut paster = match Paster::new().await {
        Ok(p) => Some(p),
        Err(e) => {
            eprintln!("Wklejanie jeszcze niedostępne: {e:#}");
            None
        }
    };
    let mut trigger = opts.trigger.clone().unwrap_or_else(|| store.get().trigger);
    let (mut label, mut keys) = crate::desktop::shortcut(&trigger).await?;
    let mut source = pick(&mic::sources().await?, opts, &store)?;
    let mut mask = modifiers(&label);
    ui(Ui::Ready { keys: label.clone(), mic: mic_name(&source) });
    // GNOME pyta o nowy skrót w osobnym oknie. W tym czasie stary dalej działa.
    let (rebound_tx, mut rebound) = mpsc::unbounded_channel();

    let mut active: Option<(Mic, Instant)> = None;
    let mut held = None;
    let mut last_down = None;
    let mut hands_free = false;
    // Nagranie zaczęte myszą kończy mysz; modyfikatory klawiatury nic tu nie znaczą.
    let mut by_mouse = false;
    let mut number = 0;
    let mut rescan = false;
    loop {
        if std::mem::take(&mut rescan) {
            // Mikrofon można podłączyć w trakcie pracy. Sprawdzamy między dyktowaniami,
            // żeby nie opóźniać początku nagrania.
            if let Ok(s) = mic::sources().await.and_then(|l| pick(&l, opts, &store)) {
                if s != source {
                    source = s;
                    ui(Ui::Changed { keys: label.clone(), mic: mic_name(&source) });
                }
            }
        }
        let pressed = active.as_ref().map_or_else(Instant::now, |(_, since)| *since);
        let limit = active.as_ref().map_or_else(Instant::now, |(_, since)| *since + MAX_RECORDING);
        let (key, at) = tokio::select! {
            e = keys.recv() => {
                let (key, at) = e.context("portal skrótów przestał działać")?;
                let previous = std::mem::replace(&mut last_down, (key == Key::Down).then_some(at));
                if let (Key::Down, Some(before), Some(p)) = (key, previous, &paster) {
                    if p.held().borrow().is_repeat(mask, before, at) {
                        continue;
                    }
                }
                if active.is_none() {
                    by_mouse = false;
                } else if key == Key::Up && by_mouse {
                    continue;
                }
                (key, at)
            }
            c = cmds.recv() => match c {
                None => return Ok(()),
                Some(Cmd::Toggle) => {
                    hands_free = true;
                    (Key::Down, Instant::now())
                }
                Some(Cmd::Mouse(key, at)) => {
                    if active.is_none() {
                        by_mouse = true;
                    } else if key == Key::Up && !by_mouse {
                        continue;
                    }
                    (key, at)
                }
                Some(Cmd::Cancel) => {
                    if let Some((mic, _)) = active.take() {
                        mic.close().await;
                        ui(Ui::Cancelled);
                    }
                    hands_free = false;
                    continue;
                }
                Some(Cmd::Reload) => {
                    rescan = active.is_none();
                    let wanted = store.get().trigger;
                    if opts.trigger.is_none() && wanted != trigger {
                        let tx = rebound_tx.clone();
                        tokio::spawn(async move {
                            let result = crate::desktop::shortcut(&wanted).await;
                            let _ = tx.send((wanted, result));
                        });
                    }
                    continue;
                }
            },
            Some((wanted, result)) = rebound.recv() => {
                match result {
                    Ok((l, k)) => {
                        (trigger, label, keys) = (wanted, l, k);
                        mask = modifiers(&label);
                        last_down = None;
                    }
                    Err(e) => {
                        eprintln!("  nowy skrót: {e:#}");
                        store.update(|s| s.trigger = trigger.clone())?;
                        ui(Ui::Error { text: "Skrót bez zmian, GNOME go nie przyjął".into() });
                    }
                }
                ui(Ui::Changed { keys: label.clone(), mic: mic_name(&source) });
                continue;
            }
            _ = modifier_released(&mut held, mask, pressed), if active.is_some() && !hands_free && !by_mouse => (Key::Up, Instant::now()),
            Some(id) = silence.recv() => {
                if !hands_free || active.is_none() || id != number {
                    continue;
                }
                (Key::Down, Instant::now())
            }
            _ = tokio::time::sleep_until(limit.into()), if active.is_some() => {
                hands_free = true;
                (Key::Down, Instant::now())
            }
        };
        match (key, &active) {
            (Key::Down, None) => {
                number += 1;
                tx.send(Msg::Start(number, opts.auto_stop.unwrap_or_else(|| store.get().auto_stop)))?;
                let (audio, meter) = (tx.clone(), ui.clone());
                let mut window = Vec::new();
                let mic = Mic::open(source.as_ref().map(|s| s.name.as_str()), at, move |samples| {
                    window.extend_from_slice(&samples);
                    if window.len() >= crate::engine::RATE / 25 {
                        meter(Ui::Level { value: mic::level(&window) });
                        window.clear();
                    }
                    let _ = audio.send(Msg::Audio(samples));
                });
                match mic {
                    Ok(mic) => {
                        active = Some((mic, at));
                        held = paster.as_ref().map(Paster::held);
                        ui(if hands_free { Ui::Handsfree } else { Ui::Listening });
                    }
                    Err(e) => {
                        hands_free = false;
                        ui(Ui::Error { text: format!("{e:#}") });
                    }
                }
                continue;
            }
            (Key::Up, Some((_, since))) if !hands_free && at - *since < TAP => {
                hands_free = true;
                ui(Ui::Handsfree);
                continue;
            }
            (Key::Up, Some(_)) if !hands_free => {}
            (Key::Down, Some(_)) if hands_free => {}
            _ => continue,
        }
        hands_free = false;
        rescan = true;
        let Some((mic, _)) = active.take() else { continue };
        tokio::time::sleep(TAIL).await;
        let first = mic.close().await;
        ui(Ui::Working);
        let (otx, orx) = oneshot::channel();
        tx.send(Msg::Stop(otx))?;
        let mut out = orx.await?;
        let settings = store.get();
        out.text = crate::text::clean(&out.text, &settings.style, &settings.words);
        let text_ms = at.elapsed().as_millis() as u64;
        if first.is_none() {
            ui(Ui::Error { text: "Mikrofon nie oddał dźwięku".into() });
            continue;
        }
        if out.text.is_empty() {
            ui(Ui::Info { text: "Nic nie usłyszałem. Mikrofon wyciszony?".into() });
            continue;
        }
        // Przed wklejeniem, żeby tekst nie przepadł, cokolwiek się dalej stanie.
        if settings.save_history {
            if let Err(e) = history.add(&out.text, out.audio_ms) {
                eprintln!("  nie zapisałem w historii: {e:#}");
            }
        }
        if let Err(e) = crate::totals::add(&out.text, out.audio_ms, text_ms) {
            eprintln!("  nie zapisałem statystyk: {e:#}");
        }
        ui(Ui::Saved);
        let pasted = match paste(&mut paster, &out.text, opts.paste).await {
            Ok(done) => done.map(|t| (t - at).as_millis() as u64),
            Err(e) => {
                eprintln!("  nie wkleiłem: {e:#}");
                ui(match copy(&out.text).await {
                    Ok(()) => Ui::Info { text: "Nie wkleiłem. Tekst jest w schowku".into() },
                    Err(_) => Ui::Error { text: "Nie udało się wkleić".into() },
                });
                continue;
            }
        };
        println!("  tekst po {text_ms} ms, wklejony po {} ms", pasted.map_or("-".into(), |v| v.to_string()));
        ui(match pasted {
            Some(_) => Ui::Done { text: out.text.clone() },
            None => Ui::Info { text: "Nie wkleiłem. Tekst jest w schowku".into() },
        });
        log(&out, first, text_ms, pasted)?;
        match history.prune(settings.keep_days) {
            Ok(true) => ui(Ui::Saved),
            Ok(false) => {}
            Err(e) => eprintln!("  nie usunąłem starych tekstów: {e:#}"),
        }
    }
}

/// Pomiary szybkości: tylko czasy, bez treści.
fn log(out: &Outcome, first: Option<Duration>, text_ms: u64, pasted: Option<u64>) -> Result<()> {
    let path = models_dir()?.with_file_name("proba.tsv");
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let opt = |v: Option<u64>| v.map_or("-".into(), |v| v.to_string());
    writeln!(f, "{}\t{}\t{}\t{}\t{}\t{}", out.audio_ms, out.segments, out.speculative,
        opt(first.map(|d| d.as_millis() as u64)), text_ms, opt(pasted))?;
    Ok(())
}

pub fn stats() -> Result<()> {
    let path = models_dir()?.with_file_name("proba.tsv");
    let data = std::fs::read_to_string(&path).context("brak zapisanych prób")?;
    let col = |i: usize| -> Vec<u64> {
        let mut v: Vec<u64> = data.lines().filter_map(|l| l.split('\t').nth(i)?.parse().ok()).collect();
        v.sort_unstable();
        v
    };
    println!("dyktowań: {}, wklejonych: {}", data.lines().count(), col(5).len());
    for (name, i) in [("mikrofon gotowy", 3), ("tekst gotowy", 4), ("wklejone", 5)] {
        let v = col(i);
        if !v.is_empty() {
            println!("{name}: mediana {} ms, p90 {} ms, najgorzej {} ms", v[v.len() / 2], v[(v.len() * 9 / 10).min(v.len() - 1)], v[v.len() - 1]);
        }
    }
    Ok(())
}
