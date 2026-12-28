//! Mikrofon przez `pw-record`: wybór urządzenia, usuwanie przydźwięku i poziom dla pigułki.
use crate::engine::{Engine, RATE};
use anyhow::{Context, Result};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt};
use tokio::process::{Child, Command};

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Source {
    pub name: String,
    pub label: String,
}

pub async fn sources() -> Result<Vec<Source>> {
    let out = Command::new("pw-dump").output().await.context("nie mogę uruchomić pw-dump")?;
    let nodes: serde_json::Value = serde_json::from_slice(&out.stdout).context("pw-dump: zły format")?;
    Ok(parse_sources(&nodes))
}

fn parse_sources(nodes: &serde_json::Value) -> Vec<Source> {
    let prop = |n: &serde_json::Value, k: &str| n["info"]["props"][k].as_str().map(str::to_owned);
    nodes
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| prop(n, "media.class").as_deref() == Some("Audio/Source"))
        .filter_map(|n| {
            let name = prop(n, "node.name")?;
            let label = prop(n, "node.description").unwrap_or_else(|| name.clone());
            Some(Source { name, label })
        })
        .collect()
}

/// Osobny mikrofon USB prawie zawsze szumi mniej niż wbudowany w laptop.
/// `None` oznacza domyślny mikrofon systemu.
pub fn choose(sources: &[Source], wanted: Option<&str>) -> Result<Option<Source>> {
    if let Some(w) = wanted {
        if w == "default" {
            return Ok(None);
        }
        let w = w.to_lowercase();
        let hit = sources.iter().find(|s| s.name.to_lowercase().contains(&w) || s.label.to_lowercase().contains(&w));
        return hit.cloned().map(Some).with_context(|| format!("nie ma mikrofonu pasującego do „{w}”"));
    }
    let camera = |s: &Source| {
        let l = s.label.to_lowercase();
        l.contains("camera") || l.contains("webcam")
    };
    Ok(sources.iter().find(|s| s.name.starts_with("alsa_input.usb") && !camera(s)).cloned())
}

/// Usuwa składową stałą i buczenie poniżej głosu (filtr górnoprzepustowy ok. 60 Hz).
#[derive(Default)]
struct HighPass {
    x: f32,
    y: f32,
}

impl HighPass {
    fn run(&mut self, x: f32) -> f32 {
        let y = x - self.x + 0.9764 * self.y;
        (self.x, self.y) = (x, y);
        y
    }
}

/// Głośność 0..1 dla słupków: od -55 do -15 dBFS.
pub fn level(samples: &[f32]) -> f32 {
    ((rms_db(samples) + 55.0) / 40.0).clamp(0.0, 1.0)
}

fn rms_db(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32;
    10.0 * (power + 1e-10).log10()
}

pub struct Mic {
    since: Instant,
    child: Child,
    pump: tokio::task::JoinHandle<Option<Duration>>,
}

impl Mic {
    pub fn open(target: Option<&str>, since: Instant, mut sink: impl FnMut(Vec<f32>) + Send + 'static) -> Result<Self> {
        let mut cmd = Command::new("stdbuf");
        // Bez stdbuf pw-record oddaje dźwięk co 128 ms i gubi końcówkę ostatniego słowa.
        cmd.args(["-o0", "pw-record", "--rate", "16000", "--channels", "1", "--format", "s16", "--latency", "20ms", "--raw"]);
        if let Some(t) = target {
            cmd.args(["--target", t]);
        }
        let mut child = cmd
            .arg("-")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("nie mogę uruchomić pw-record")?;
        let mut out = child.stdout.take().context("brak dźwięku z pw-record")?;
        let pump = tokio::spawn(async move {
            let (mut buf, mut have, mut first) = ([0u8; 4096], 0, None);
            let mut filter: Option<HighPass> = None;
            while let Ok(n) = out.read(&mut buf[have..]).await {
                if n == 0 {
                    break;
                }
                first.get_or_insert_with(|| since.elapsed());
                have += n;
                let whole = have & !1;
                let raw = buf[..whole].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0);
                let samples = raw
                    .map(|x| filter.get_or_insert_with(|| HighPass { x, y: 0.0 }).run(x))
                    .collect();
                sink(samples);
                buf.copy_within(whole..have, 0);
                have -= whole;
            }
            first
        });
        Ok(Self { since, child, pump })
    }

    pub fn since(&self) -> Instant {
        self.since
    }

    /// Zwraca czas od `since` do pierwszego dźwięku.
    pub async fn close(mut self) -> Option<Duration> {
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
        self.pump.await.ok().flatten()
    }
}

/// Porównanie mikrofonów głosem użytkownika. Nic nie jest zapisywane.
pub async fn test(threads: i32) -> Result<()> {
    println!("Wczytuję model...");
    let mut engine = tokio::task::spawn_blocking(move || Engine::load(threads)).await??;
    let list = sources().await?;
    anyhow::ensure!(!list.is_empty(), "system nie widzi żadnego mikrofonu");
    let auto = choose(&list, None)?;
    println!("Za każdym razem przeczytaj na głos to samo zdanie, np.:");
    println!("  „Jutro o dziesiątej mam spotkanie, a potem piszę raport dla zespołu.”\n");
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    for s in &list {
        let mark = if auto.as_ref() == Some(s) { " (wybierany automatycznie)" } else { "" };
        println!("{}{mark}\n  Enter = nagraj 6 sekund, s + Enter = pomiń", s.label);
        match lines.next_line().await? {
            None => break,
            Some(l) if l.trim() == "s" => continue,
            Some(_) => {}
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mic = Mic::open(Some(&s.name), Instant::now(), move |a| {
            let _ = tx.send(a);
        })?;
        println!("  ● mów...");
        tokio::time::sleep(Duration::from_secs(6)).await;
        mic.close().await;
        let mut audio = Vec::new();
        while let Ok(a) = rx.try_recv() {
            audio.extend(a);
        }
        let mut loud: Vec<f32> = audio.chunks(RATE / 50).skip(10).map(rms_db).collect();
        if loud.is_empty() {
            println!("  brak dźwięku\n");
            continue;
        }
        loud.sort_by(f32::total_cmp);
        let (noise, voice) = (loud[loud.len() / 10], loud[loud.len() * 9 / 10]);
        let text = tokio::task::block_in_place(|| {
            engine.start();
            engine.push(&audio, false);
            engine.finish().text
        });
        println!("  głos {voice:.0} dB, tło {noise:.0} dB, różnica {:.0} dB", voice - noise);
        println!("  {}\n", if text.is_empty() { "(nic nie rozpoznano)" } else { &text });
    }
    println!("Najlepszy mikrofon to ten z największą różnicą i najlepszym tekstem. Wybór: --mic=fragment-nazwy");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(name: &str, label: &str) -> Source {
        Source { name: name.into(), label: label.into() }
    }

    #[test]
    fn prefers_usb_microphone_over_builtin_and_camera() {
        let list = [
            src("alsa_input.pci-0000", "Wbudowany dźwięk"),
            src("alsa_input.usb-Cam", "REDRAGON Live Camera"),
            src("alsa_input.usb-AKG", "AKG Ara USB Microphone Mono"),
        ];
        assert_eq!(choose(&list, None).unwrap().unwrap().name, "alsa_input.usb-AKG");
        assert_eq!(choose(&list, Some("wbudowany")).unwrap().unwrap().name, "alsa_input.pci-0000");
        assert!(choose(&list, Some("default")).unwrap().is_none());
        assert!(choose(&list, Some("nie ma")).is_err());
        assert!(choose(&list[..2], None).unwrap().is_none());
    }

    #[test]
    fn high_pass_removes_offset_but_keeps_voice() {
        let mut f = HighPass::default();
        let out: Vec<f32> = (0..RATE)
            .map(|i| f.run(0.1 + 0.1 * (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin()))
            .skip(RATE / 2)
            .collect();
        let mean = out.iter().sum::<f32>() / out.len() as f32;
        let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(mean.abs() < 1e-3 && peak > 0.095, "{mean} {peak}");
    }
}
