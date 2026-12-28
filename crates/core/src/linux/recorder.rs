//! Mikrofon przez programy PipeWire: `pw-dump` i `pw-record`.
use crate::mic::{convert, Source};
use anyhow::{Context, Result};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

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
            Some(Source { usb: name.starts_with("alsa_input.usb"), name, label })
        })
        .collect()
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
            let mut filter = None;
            while let Ok(n) = out.read(&mut buf[have..]).await {
                if n == 0 {
                    break;
                }
                first.get_or_insert_with(|| since.elapsed());
                have += n;
                let whole = have & !1;
                sink(convert(&buf[..whole], &mut filter));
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
