//! Pomiar bez mikrofonu: pliki WAV płyną przez ten sam silnik co prawdziwe dyktowanie.
use crate::engine::{timed, Engine, Msg, RATE};
use anyhow::{Context, Result};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const CHUNK: usize = RATE / 50;

fn read(path: &str) -> Result<Vec<f32>> {
    let w = sherpa_onnx::Wave::read(path).with_context(|| format!("nie mogę odczytać {path}"))?;
    anyhow::ensure!(w.sample_rate() as usize == RATE, "{path}: wymagane 16 kHz");
    Ok(w.samples().to_vec())
}

/// Ucina ciszę na końcu: najgorszy przypadek, klawisz puszczony zaraz po ostatnim słowie.
fn cut_tail(engine: &mut Engine, audio: &mut Vec<f32>) {
    engine.start();
    let mut last = audio.len();
    for (i, c) in audio.chunks(512).enumerate() {
        engine.probe_vad(c);
        if engine.speaking() {
            last = (i + 1) * 512;
        }
    }
    audio.truncate(last);
}

pub fn run(files: &[String], realtime: bool, join: usize, threads: i32) -> Result<()> {
    let (engine, ms) = timed(|| Engine::load(threads));
    let mut engine = engine?;
    eprintln!("model gotowy po {ms} ms");
    let mut clips = Vec::new();
    for group in files.chunks(join.max(1)) {
        let mut audio = Vec::new();
        for f in group {
            audio.extend(read(f)?);
        }
        if realtime {
            cut_tail(&mut engine, &mut audio);
        }
        clips.push(audio);
    }
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || engine.serve(rx, tokio::sync::mpsc::unbounded_channel().0));
    let mut lat = Vec::new();
    for audio in &clips {
        tx.send(Msg::Start(0, 0.0))?;
        let begin = Instant::now();
        for (i, c) in audio.chunks(CHUNK).enumerate() {
            tx.send(Msg::Audio(c.to_vec()))?;
            if realtime {
                let due = begin + Duration::from_millis((i as u64 + 1) * 20);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
            }
        }
        let released = Instant::now();
        let (otx, orx) = oneshot::channel();
        tx.send(Msg::Stop(otx))?;
        let out = orx.blocking_recv()?;
        let ms = released.elapsed().as_millis() as u64;
        lat.push(ms);
        if realtime {
            eprintln!("{:>5.1} s mowy, {} fragm., na zapas: {}, po puszczeniu {ms} ms",
                out.audio_ms as f32 / 1000.0, out.segments, out.speculative);
        }
        println!("{}", out.text);
    }
    drop(tx);
    let _ = worker.join();
    if realtime {
        lat.sort_unstable();
        eprintln!("mediana {} ms, najgorzej {} ms", lat[lat.len() / 2], lat[lat.len() - 1]);
    }
    Ok(())
}
