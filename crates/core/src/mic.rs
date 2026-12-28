//! Mikrofon: wybór urządzenia, usuwanie przydźwięku i poziom dla pigułki.
use crate::engine::{Engine, RATE};
pub use crate::recorder::{sources, Mic};
use anyhow::{Context, Result};
use std::time::{Duration, Instant};
use tokio::io::AsyncBufReadExt;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Source {
    pub name: String,
    pub label: String,
    #[serde(skip)]
    pub usb: bool,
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
        ["camera", "webcam", "kamera"].iter().any(|c| l.contains(c))
    };
    Ok(sources.iter().find(|s| s.usb && !camera(s)).cloned())
}

/// Usuwa składową stałą i buczenie poniżej głosu (filtr górnoprzepustowy ok. 60 Hz).
#[derive(Default)]
pub(crate) struct HighPass {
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

/// Próbki 16-bitowe na liczby dla modelu. Filtr startuje od pierwszej próbki, bez trzasku.
pub(crate) fn convert(bytes: &[u8], filter: &mut Option<HighPass>) -> Vec<f32> {
    let raw = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0);
    raw.map(|x| filter.get_or_insert_with(|| HighPass { x, y: 0.0 }).run(x)).collect()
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
        Source { name: name.into(), label: label.into(), usb: name.contains("usb") }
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
