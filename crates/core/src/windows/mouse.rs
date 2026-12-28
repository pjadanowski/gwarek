//! Przycisk myszy jako drugi skrót. Windows pokazuje programom dwa boczne przyciski bez pytania o zgodę.
use crate::hooks;
use crate::system::Key;
use anyhow::Result;
use std::time::{Duration, Instant};

pub fn usable(code: u16) -> bool {
    (0x113..=0x114).contains(&code)
}

pub enum Event {
    /// Wybrany przycisk wciśnięto albo puszczono.
    Key(Key, Instant),
    /// Przycisk naciśnięty podczas wybierania w ustawieniach.
    Picked(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Ok,
}

pub struct Mouse;

impl Mouse {
    pub fn start(report: impl Fn(Event) + Send + 'static) -> Result<Self> {
        hooks::mouse(|m| m.report = Some(Box::new(report)))?;
        Ok(Self)
    }

    fn change(&self, f: impl FnOnce(&mut hooks::Buttons)) {
        if let Err(e) = hooks::mouse(f) {
            eprintln!("Gwarek: mysz: {e:#}");
        }
    }

    pub fn set(&self, button: Option<u16>) {
        self.change(|m| m.set(button.filter(|&b| usable(b))));
    }

    pub fn pick(&self, on: bool) {
        self.change(|m| m.picking = on);
    }

    pub fn close(&self) {
        self.set(None);
    }
}

pub fn access() -> Access {
    Access::Ok
}

pub fn allow(_on: bool) -> Result<()> {
    Ok(())
}

pub fn allowed() -> bool {
    false
}

/// Diagnostyka: pokazuje dodatkowe przyciski, opcjonalnie przejmuje jeden z nich.
pub fn probe(button: Option<u16>, seconds: u64) -> Result<()> {
    let begun = Instant::now();
    let mouse = Mouse::start(move |e| match e {
        Event::Key(k, _) => println!("{:?} {k:?}", begun.elapsed()),
        Event::Picked(code) => println!("{:?} przycisk {code:#x}", begun.elapsed()),
    })?;
    mouse.set(button);
    mouse.pick(button.is_none());
    std::thread::sleep(Duration::from_secs(seconds));
    mouse.close();
    println!("koniec");
    Ok(())
}
