//! Mikrofon przez WASAPI. System sam przelicza dźwięk na 16 kHz mono.
use crate::mic::{convert, Source};
use anyhow::{anyhow, Context, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_EnumeratorName, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, PROPERTYKEY};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

fn devices() -> Result<IMMDeviceEnumerator> {
    // SAFETY: COM uruchamiamy na bieżącym wątku; ponowne wywołanie nie szkodzi.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        Ok(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?)
    }
}

fn id(device: &IMMDevice) -> Result<String> {
    // SAFETY: napis zwalniamy po skopiowaniu.
    unsafe {
        let raw = device.GetId()?;
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0 as _));
        Ok(id?)
    }
}

fn list() -> Result<Vec<Source>> {
    let all = devices()?;
    // SAFETY: zwykłe wywołania COM na żywych obiektach.
    unsafe {
        let default = all.GetDefaultAudioEndpoint(eCapture, eConsole).ok().and_then(|d| id(&d).ok());
        let found = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut out = Vec::new();
        for i in 0..found.GetCount()? {
            let device = found.Item(i)?;
            let store = device.OpenPropertyStore(STGM_READ)?;
            let text = |key: &PROPERTYKEY| store.GetValue(key).map(|v| v.to_string()).unwrap_or_default();
            let name = id(&device)?;
            let label = Some(text(&PKEY_Device_FriendlyName)).filter(|l| !l.is_empty()).unwrap_or_else(|| name.clone());
            out.push(Source { usb: text(&PKEY_Device_EnumeratorName) == "USB", name, label });
        }
        // Z kilku mikrofonów USB wygrywa ten, który użytkownik ustawił w systemie.
        out.sort_by_key(|s| Some(&s.name) != default.as_ref());
        Ok(out)
    }
}

pub async fn sources() -> Result<Vec<Source>> {
    tokio::task::spawn_blocking(list).await?.context("nie mogę odczytać listy mikrofonów")
}

struct Capture {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    event: HANDLE,
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: uchwyt jest nasz i nikt go już nie używa.
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

impl Capture {
    fn open(target: Option<&str>) -> windows::core::Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: crate::engine::RATE as u32,
            nAvgBytesPerSec: crate::engine::RATE as u32 * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: `format` żyje przez całe Initialize, a zdarzenie tak długo jak Capture.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = match target {
                Some(id) => all.GetDevice(&HSTRING::from(id))?,
                None => all.GetDefaultAudioEndpoint(eCapture, eConsole)?,
            };
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
            let reader = client.GetService()?;
            let capture = Self { client, reader, event: CreateEventW(None, false, false, None)? };
            capture.client.SetEventHandle(capture.event)?;
            capture.client.Start()?;
            Ok(capture)
        }
    }

    /// Wszystko, co czeka w buforze. Błąd oznacza zwykle odłączony mikrofon.
    fn read(&self, mut sink: impl FnMut(&[u8])) -> windows::core::Result<()> {
        // SAFETY: wskaźnik jest ważny do ReleaseBuffer, a jego długość podaje system.
        unsafe {
            while self.reader.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let bytes = frames as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    sink(&vec![0; bytes]);
                } else {
                    sink(std::slice::from_raw_parts(data, bytes));
                }
                self.reader.ReleaseBuffer(frames)?;
            }
            Ok(())
        }
    }
}

fn explain(e: windows::core::Error) -> anyhow::Error {
    if e.code() == E_ACCESSDENIED {
        return anyhow!("Windows blokuje mikrofon: Ustawienia > Prywatność i zabezpieczenia > Mikrofon");
    }
    anyhow!("Nie mogę włączyć mikrofonu ({})", e.message())
}

/// Zapomniany mikrofon nie może nagrywać w tle, więc wyłącza go też samo zniknięcie `Mic`.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub struct Mic {
    since: Instant,
    stop: Stop,
    thread: std::thread::JoinHandle<Option<Duration>>,
}

impl Mic {
    pub fn open(target: Option<&str>, since: Instant, mut sink: impl FnMut(Vec<f32>) + Send + 'static) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, target) = (stop.clone(), target.map(str::to_owned));
        let (tx, opened) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new().name("mic".into()).spawn(move || {
            let capture = match Capture::open(target.as_deref()) {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(Err(explain(e)));
                    return None;
                }
            };
            let _ = tx.send(Ok(()));
            let (mut first, mut filter) = (None, None);
            loop {
                // SAFETY: zdarzenie żyje tak długo jak `capture`.
                unsafe { WaitForSingleObject(capture.event, 50) };
                let last = stopped.load(Ordering::Relaxed);
                let result = capture.read(|bytes| {
                    first.get_or_insert_with(|| since.elapsed());
                    sink(convert(bytes, &mut filter));
                });
                if last || result.is_err() {
                    return first;
                }
            }
        })?;
        opened.recv().context("mikrofon nie wystartował")??;
        Ok(Self { since, stop: Stop(stop), thread })
    }

    pub fn since(&self) -> Instant {
        self.since
    }

    /// Zwraca czas od `since` do pierwszego dźwięku.
    pub async fn close(self) -> Option<Duration> {
        drop(self.stop);
        let thread = self.thread;
        tokio::task::spawn_blocking(move || thread.join().ok().flatten()).await.ok().flatten()
    }
}
