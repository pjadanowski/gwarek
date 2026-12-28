//! Rozpoznawanie w trakcie mówienia: gotowe fragmenty są przetwarzane na pauzach,
//! więc po puszczeniu klawisza zostaje tylko końcówka.
use anyhow::{Context, Result};
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig, SileroVadModelConfig,
    VadModelConfig, VoiceActivityDetector,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

pub const RATE: usize = 16_000;
const WINDOW: usize = 512;
/// Pauza, po której końcówka jest rozpoznawana na zapas.
const SPECULATE_AFTER: usize = RATE / 5;
/// Fragment dłuższy niż to zamykamy na najbliższej pauzie.
const CUT_LEN: usize = RATE * 6;
const CUT_PAUSE: usize = RATE * 2 / 5;
/// Powyżej tej długości wystarcza bardzo krótka pauza.
const LONG_LEN: usize = RATE * 15;
const LONG_PAUSE: usize = RATE / 5;
/// Tyle ciszy po mowie należy jeszcze do fragmentu; reszta zaczyna następny,
/// żeby żaden dźwięk nie był rozpoznany dwa razy.
const KEEP_AFTER: usize = RATE / 10;

pub fn models_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("brak zmiennej HOME")?;
    Ok(Path::new(&home).join(".local/share/gwarek/models"))
}

/// Ultra to v3 po dodatkowym treningu: ta sama szybkość, nieco mniej błędów.
pub fn model_dir() -> Result<PathBuf> {
    let dir = models_dir()?;
    ["parakeet-tdt-0.6b-ultra-int8", "parakeet-tdt-0.6b-v3-int8"]
        .iter()
        .map(|m| dir.join(m))
        .find(|m| m.is_dir())
        .with_context(|| format!("brak modelu w {}", dir.display()))
}

pub struct Outcome {
    pub text: String,
    pub audio_ms: u64,
    pub segments: usize,
    /// Końcówka była gotowa, zanim użytkownik skończył.
    pub speculative: bool,
}

/// Kiedy nagranie bez trzymania klawisza kończy się samo (w sekundach ciszy).
pub const NO_SPEECH: f32 = 8.0;

pub enum Msg {
    /// Numer nagrania, żeby spóźniona wiadomość o ciszy nie zatrzymała następnego,
    /// i po ilu sekundach ciszy skończyć (0 = nigdy).
    Start(u64, f32),
    Audio(Vec<f32>),
    Stop(oneshot::Sender<Outcome>),
}

pub struct Engine {
    recognizer: OfflineRecognizer,
    vad: VoiceActivityDetector,
    window: Vec<f32>,
    /// Dźwięk, którego jeszcze nie zamknęliśmy w gotowym fragmencie.
    pending: Vec<f32>,
    /// Koniec ostatniej wykrytej mowy w `pending`.
    speech_end: Option<usize>,
    guess: Option<(usize, String)>,
    done: Vec<String>,
    total: usize,
    /// Próbki od końca mowy i czy w ogóle padło jakieś słowo.
    quiet: usize,
    heard: bool,
}

impl Engine {
    pub fn load(threads: i32) -> Result<Self> {
        let model = model_dir()?;
        let path = |p: PathBuf| -> Result<Option<String>> {
            anyhow::ensure!(p.is_file(), "brak pliku modelu: {}", p.display());
            Ok(Some(p.to_string_lossy().into_owned()))
        };
        let mut cfg = OfflineRecognizerConfig::default();
        cfg.model_config.transducer = OfflineTransducerModelConfig {
            encoder: path(model.join("encoder.int8.onnx"))?,
            decoder: path(model.join("decoder.int8.onnx"))?,
            joiner: path(model.join("joiner.int8.onnx"))?,
        };
        cfg.model_config.tokens = path(model.join("tokens.txt"))?;
        cfg.model_config.model_type = Some("nemo_transducer".into());
        cfg.model_config.num_threads = threads;
        let recognizer = OfflineRecognizer::create(&cfg).context("nie udało się wczytać Parakeeta")?;
        let vad_cfg = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: path(models_dir()?.join("silero_vad.onnx"))?,
                threshold: 0.5,
                min_silence_duration: 0.1,
                min_speech_duration: 0.1,
                window_size: WINDOW as i32,
                max_speech_duration: 600.0,
            },
            sample_rate: RATE as i32,
            num_threads: 1,
            ..Default::default()
        };
        let vad = VoiceActivityDetector::create(&vad_cfg, 30.0).context("nie udało się wczytać VAD")?;
        let engine = Self {
            recognizer,
            vad,
            window: Vec::new(),
            pending: Vec::new(),
            speech_end: None,
            guess: None,
            done: Vec::new(),
            total: 0,
            quiet: 0,
            heard: false,
        };
        // Pierwsze wywołanie jest wolniejsze, więc robimy je przed pierwszym dyktowaniem.
        engine.decode(&vec![0.0; RATE]);
        Ok(engine)
    }

    fn decode(&self, samples: &[f32]) -> String {
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(RATE as i32, samples);
        self.recognizer.decode(&stream);
        stream.get_result().map(|r| r.text.trim().to_owned()).unwrap_or_default()
    }

    pub fn start(&mut self) {
        self.vad.reset();
        self.vad.clear();
        self.window.clear();
        self.pending.clear();
        self.speech_end = None;
        self.guess = None;
        self.done.clear();
        self.total = 0;
        self.quiet = 0;
        self.heard = false;
    }

    fn ingest(&mut self, samples: &[f32]) {
        self.total += samples.len();
        self.window.extend_from_slice(samples);
        while self.window.len() >= WINDOW {
            let w: Vec<f32> = self.window.drain(..WINDOW).collect();
            self.vad.accept_waveform(&w);
            while !self.vad.is_empty() {
                self.vad.pop(); // segmenty składamy sami, tu liczy się tylko detected()
            }
            self.pending.extend_from_slice(&w);
            if self.vad.detected() {
                self.speech_end = Some(self.pending.len());
                self.guess = None;
                self.heard = true;
                self.quiet = 0;
            } else {
                self.quiet += WINDOW;
            }
        }
    }

    /// `caught_up`: w kolejce nie czeka już dźwięk, więc jest czas na pracę na zapas.
    pub fn push(&mut self, samples: &[f32], caught_up: bool) {
        self.ingest(samples);
        let Some(end) = self.speech_end else {
            // Cisza przed mową: zostawiamy pół sekundy, żeby nie uciąć początku.
            let extra = self.pending.len().saturating_sub(RATE / 2);
            self.pending.drain(..extra);
            return;
        };
        let pause = self.pending.len() - end;
        if (end >= CUT_LEN && pause >= CUT_PAUSE) || (end >= LONG_LEN && pause >= LONG_PAUSE) {
            let text = self.take_guess(end);
            self.done.push(text);
            self.pending.drain(..end + KEEP_AFTER);
            self.speech_end = None;
        } else if caught_up && pause >= SPECULATE_AFTER && self.guess.is_none() {
            let text = self.decode(&self.pending[..end + KEEP_AFTER]);
            self.guess = Some((end, text));
        }
    }

    fn take_guess(&mut self, end: usize) -> String {
        match self.guess.take() {
            Some((e, text)) if e == end => text,
            _ => self.decode(&self.pending[..self.pending.len().min(end + KEEP_AFTER)]),
        }
    }

    /// Samo wykrywanie mowy, bez rozpoznawania (na potrzeby pomiaru).
    pub fn probe_vad(&mut self, samples: &[f32]) {
        self.ingest(samples);
    }

    pub fn speaking(&self) -> bool {
        self.vad.detected()
    }

    pub fn finish(&mut self) -> Outcome {
        let rest = std::mem::take(&mut self.window);
        self.pending.extend_from_slice(&rest);
        let mut speculative = false;
        if let Some(end) = self.speech_end {
            speculative = self.guess.is_some();
            let text = self.take_guess(end);
            self.done.push(text);
        }
        let parts: Vec<&str> = self.done.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
        Outcome {
            text: parts.join(" "),
            audio_ms: (self.total * 1000 / RATE) as u64,
            segments: parts.len(),
            speculative,
        }
    }

    /// `silence` dostaje numer nagrania, gdy po mowie zapadnie umówiona cisza.
    pub fn serve(mut self, rx: mpsc::Receiver<Msg>, silence: UnboundedSender<u64>) {
        let mut active = false;
        let mut waiting = None;
        let mut auto_stop = 0.0;
        let mut next = None;
        while let Some(msg) = next.take().or_else(|| rx.recv().ok()) {
            match msg {
                Msg::Start(id, limit) => {
                    self.start();
                    auto_stop = limit;
                    waiting = (auto_stop > 0.0).then_some(id);
                    active = true;
                }
                Msg::Audio(a) if active => {
                    next = rx.try_recv().ok();
                    self.push(&a, next.is_none());
                    let limit = if self.heard { auto_stop } else { NO_SPEECH.max(auto_stop) };
                    if self.quiet as f32 >= limit * RATE as f32 {
                        if let Some(id) = waiting.take() {
                            let _ = silence.send(id);
                        }
                    }
                }
                Msg::Audio(_) => {}
                Msg::Stop(reply) => {
                    active = false;
                    let _ = reply.send(self.finish());
                }
            }
        }
    }
}

pub fn timed<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let t = Instant::now();
    let v = f();
    (v, t.elapsed().as_millis() as u64)
}
