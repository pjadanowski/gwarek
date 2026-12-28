use gwarek_core::dictate::{Options, Ui};
use gwarek_core::{bench, desktop, dictate, history::History, mic, settings::Store};
use std::sync::Arc;

const HELP: &str = "gwarek-probe: narzędzie diagnostyczne Gwarka

  mic-test                          porównaj mikrofony swoim głosem
  run [--mic=nazwa] [--trigger=LOGO+ALT+space] [--paste=auto|ctrl-v|ctrl-shift-v|shift-insert] [--auto-stop=2]
  check                             czy portale odpowiadają (bez okien ze zgodą)
  mouse [--button=0x113] [--seconds=20] dodatkowe przyciski myszy; z --button przejmuje jeden z nich
  stats                             czasy z dotychczasowych dyktowań
  bench [--realtime] [--join=N] pliki.wav";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = Options::from_args(&args)?;
    let rt = tokio::runtime::Runtime::new()?;
    match args.first().map(String::as_str) {
        Some("mic-test") => rt.block_on(mic::test(opts.threads)),
        Some("check") => rt.block_on(desktop::check()),
        Some("run") => rt.block_on(async {
            desktop::register().await?;
            let (_keep, mut cmds) = tokio::sync::mpsc::unbounded_channel();
            let show = Arc::new(|u: Ui| {
                if !matches!(u, Ui::Level { .. } | Ui::Saved) {
                    println!("{u:?}");
                }
            });
            tokio::select! {
                r = dictate::run(&opts, Arc::new(Store::open()?), Arc::new(History::open()?), show, &mut cmds) => r,
                _ = tokio::signal::ctrl_c() => Ok(()),
            }
        }),
        Some("mouse") => {
            let opt = |name: &str| args.iter().find_map(|a| a.strip_prefix(name)?.strip_prefix('='));
            let button = opt("--button").map(|b| u16::from_str_radix(b.trim_start_matches("0x"), 16)).transpose()?;
            gwarek_core::mouse::probe(button, opt("--seconds").map_or(Ok(20), str::parse)?)
        }
        Some("stats") => dictate::stats(),
        Some("bench") => {
            let realtime = args.iter().any(|a| a == "--realtime");
            let join = args.iter().find_map(|a| a.strip_prefix("--join=")?.parse().ok()).unwrap_or(1);
            let files: Vec<String> = args[1..].iter().filter(|a| !a.starts_with("--")).cloned().collect();
            anyhow::ensure!(!files.is_empty(), "podaj pliki WAV");
            bench::run(&files, realtime, join, opts.threads)
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}
