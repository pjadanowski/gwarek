#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod update;

use gwarek_core::desktop;
use gwarek_core::dictate::{self, Cmd, Options, Ui};
use gwarek_core::history::{Entry, History};
use gwarek_core::mic::{self, Mic, Source};
use gwarek_core::mouse::{self, Mouse};
use gwarek_core::settings::{Settings, Store};
use gwarek_core::totals::Total;
use gwarek_core::{models, text as rules, totals};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::{mpsc, Notify};

const WIDTH: f64 = 640.0;
/// GTK nie robi niższych okien. Pigułka jest przy dolnej krawędzi, reszta jest przezroczysta.
const HEIGHT: f64 = 200.0;

struct Pill {
    cmds: mpsc::UnboundedSender<Cmd>,
    ready: Arc<Notify>,
    place: Mutex<Place>,
}

#[derive(Default)]
struct Place {
    /// Środek pigułki na ekranie.
    center: [f64; 2],
    /// Jak daleko od środka użytkownik ją złapał.
    grip: Option<[f64; 2]>,
}

/// Zgody użytkownika z pierwszego uruchomienia; bez nich nic się samo nie dzieje.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Go {
    Download,
    Consent,
    Retry,
}

/// Co okno wie o silniku.
#[derive(Clone, Default, serde::Serialize)]
struct Status {
    /// `model`, `consent`, `loading`, `ready` albo `error`.
    phase: &'static str,
    /// Nazwa skrótu, którą GNOME faktycznie przypisał.
    keys: Option<String>,
    mic: Option<String>,
    error: Option<String>,
    /// Na co teraz czeka, tak jak na pigułce.
    note: Option<String>,
    downloading: bool,
}

struct Engine {
    status: Mutex<Status>,
    go: mpsc::UnboundedSender<Go>,
    /// Otwarty tylko na czas próby mikrofonu.
    meter: tokio::sync::Mutex<Option<Mic>>,
}

fn set_status(app: &AppHandle, change: impl FnOnce(&mut Status)) {
    let engine = app.state::<Engine>();
    let mut status = engine.status.lock().unwrap();
    change(&mut status);
    let _ = app.emit_to("main", "status", status.clone());
}

#[derive(serde::Deserialize)]
struct Region {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[tauri::command(async)]
fn toggle(app: AppHandle, pill: State<Pill>, engine: State<Engine>) -> Reply<()> {
    if matches!(engine.status.lock().unwrap().phase, "model" | "consent") {
        return text(open_main(&app, "start"));
    }
    text(pill.cmds.send(Cmd::Toggle).map_err(Into::into))
}

#[tauri::command]
fn cancel(pill: State<Pill>) {
    let _ = pill.cmds.send(Cmd::Cancel);
}

#[tauri::command]
fn pill_ready(window: WebviewWindow, pill: State<Pill>, store: State<Arc<Store>>) {
    let _ = place(&window, wanted_place(&store.get()));
    pill.ready.notify_one();
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Drag {
    Start,
    Move,
    End,
}

/// Przesuwanie pigułki myszą. Nie jest `async`, żeby kroki szły po kolei.
#[tauri::command]
fn pill_drag(window: WebviewWindow, pill: State<Pill>, store: State<Arc<Store>>, step: Drag) -> Reply<()> {
    let at = text(window.cursor_position().map_err(Into::into))?;
    let grip = {
        let mut p = pill.place.lock().unwrap();
        if matches!(step, Drag::Start) {
            // Samo naciśnięcie: pigułka rusza się dopiero, gdy kursor odjedzie.
            p.grip = Some([at.x - p.center[0], at.y - p.center[1]]);
            return Ok(());
        }
        p.grip
    };
    let Some(grip) = grip else { return Ok(()) };
    text(place(&window, Some([at.x - grip[0], at.y - grip[1]])).map_err(Into::into))?;
    if matches!(step, Drag::End) {
        let center = {
            let mut p = pill.place.lock().unwrap();
            p.grip = None;
            p.center.map(|v| v.round() as i32)
        };
        text(store.update(|s| s.pill = Some(center)))?;
        let _ = window.emit_to("main", "settings", ());
    }
    Ok(())
}

#[tauri::command]
fn status(engine: State<Engine>) -> Status {
    engine.status.lock().unwrap().clone()
}

#[tauri::command]
fn go(engine: State<Engine>, step: Go) {
    let _ = engine.go.send(step);
}

#[tauri::command]
fn version() -> &'static str {
    gwarek_core::update::VERSION
}

#[tauri::command(async)]
fn mouse_access() -> mouse::Access {
    mouse::access()
}

/// Pyta o hasło administratora, więc woła to tylko przycisk w ustawieniach.
#[tauri::command(async)]
fn mouse_allow() -> Reply<()> {
    text(mouse::allow(true))
}

/// Usuwa przycisk razem z dostępem do myszy.
#[tauri::command(async)]
fn mouse_forbid(app: AppHandle, store: State<Arc<Store>>) -> Reply<Settings> {
    text(mouse::allow(false))?;
    let new = text(store.update(|s| s.mouse = None))?;
    app.state::<Mouse>().set(None);
    Ok(new)
}

#[tauri::command]
fn mouse_allowed() -> bool {
    mouse::allowed()
}

#[tauri::command]
fn mouse_pick(mouse: State<Mouse>, on: bool) {
    mouse.pick(on);
}

/// Przed końcem programu: przycisk myszy wraca do zwykłej pracy.
fn cleanup(app: &AppHandle) {
    app.state::<Mouse>().close();
}

type Reply<T> = Result<T, String>;

fn text<T>(r: anyhow::Result<T>) -> Reply<T> {
    r.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn settings_get(store: State<Arc<Store>>) -> Settings {
    store.get()
}

#[tauri::command(async)]
fn settings_set(app: AppHandle, store: State<Arc<Store>>, history: State<Arc<History>>, settings: Settings) -> Reply<Settings> {
    let old = store.get();
    let new = text(store.update(|s| *s = settings))?;
    if old.theme != new.theme {
        app.set_theme(theme(&new));
    }
    if old.keep_days != new.keep_days && text(history.prune(new.keep_days))? {
        let _ = app.emit_to("main", "history", ());
    }
    if old.mouse != new.mouse {
        app.state::<Mouse>().set(new.mouse);
    }
    if old.pill != new.pill {
        if let Some(window) = app.get_webview_window("pill") {
            text(place(&window, wanted_place(&new)).map_err(Into::into))?;
        }
    }
    if old.mic != new.mic || old.trigger != new.trigger {
        let _ = app.state::<Pill>().cmds.send(Cmd::Reload);
    }
    Ok(new)
}

fn theme(s: &Settings) -> Option<tauri::Theme> {
    match s.theme.as_str() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// Podgląd reguł na przykładowym zdaniu, tym samym kodem co przy dyktowaniu.
#[tauri::command]
fn preview(settings: Settings, sample: String) -> String {
    rules::clean(&sample, &settings.style, &settings.words)
}

#[tauri::command(async)]
fn autostart(on: Option<bool>) -> Reply<bool> {
    if let Some(on) = on {
        text(desktop::set_autostart(on))?;
    }
    Ok(desktop::autostart())
}

#[tauri::command]
async fn mics() -> Reply<Vec<Source>> {
    text(mic::sources().await)
}

/// Próba mikrofonu: głośność trafia do okna, dźwięk nigdzie. Sama kończy się po 20 s.
#[tauri::command]
async fn meter(app: AppHandle, on: bool) -> Reply<()> {
    let engine = app.state::<Engine>();
    let mut open = engine.meter.lock().await;
    if let Some(old) = open.take() {
        old.close().await;
    }
    if !on {
        return Ok(());
    }
    let list = text(mic::sources().await)?;
    let wanted = app.state::<Arc<Store>>().get().mic;
    let source = text(mic::choose(&list, wanted.as_deref()).or_else(|_| mic::choose(&list, None)))?;
    let (out, begun) = (app.clone(), Instant::now());
    let mut window = Vec::new();
    let mic = Mic::open(source.as_ref().map(|s| s.name.as_str()), begun, move |samples| {
        window.extend_from_slice(&samples);
        if window.len() >= gwarek_core::engine::RATE / 20 {
            let _ = out.emit_to("main", "meter", mic::level(&window));
            window.clear();
        }
    });
    *open = Some(text(mic)?);
    drop(open);
    let later = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let engine = later.state::<Engine>();
        let mut open = engine.meter.lock().await;
        // Mógł już zacząć się nowy test; ten zegar dotyczy tylko starego.
        if open.as_ref().is_some_and(|m| m.since() == begun) {
            if let Some(m) = open.take() {
                m.close().await;
            }
            let _ = later.emit_to("main", "meter_end", ());
        }
    });
    Ok(())
}

#[tauri::command(async)]
fn totals_list() -> Reply<Vec<Total>> {
    text(totals::list())
}

#[tauri::command(async)]
fn history_list(history: State<Arc<History>>) -> Reply<Vec<Entry>> {
    text(history.list())
}

#[tauri::command(async)]
fn history_delete(history: State<Arc<History>>, id: u64) -> Reply<()> {
    text(history.delete(id))
}

#[tauri::command(async)]
fn history_restore(history: State<Arc<History>>, entry: Entry) -> Reply<()> {
    text(history.insert(&entry))
}

#[tauri::command(async)]
fn history_clear(history: State<Arc<History>>) -> Reply<()> {
    text(history.clear())
}

#[tauri::command]
fn copy_text(text: String) {
    #[cfg(target_os = "linux")]
    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&text);
    #[cfg(windows)]
    if let Err(e) = desktop::set_clipboard(&text) {
        eprintln!("Gwarek: {e:#}");
    }
}

#[tauri::command(async)]
fn show_main(app: AppHandle) -> Reply<()> {
    text(open_main(&app, "start"))
}

/// Z menu i innych zdarzeń: w Windowsie tworzenie okna wprost stamtąd zawiesza program.
fn show_page(app: &AppHandle, page: &str) {
    let (app, page) = (app.clone(), page.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = open_main(&app, &page) {
            eprintln!("Gwarek: {e:#}");
        }
    });
}

fn open_main(app: &AppHandle, page: &str) -> anyhow::Result<()> {
    let window = match app.get_webview_window("main") {
        Some(w) => {
            w.emit_to("main", "page", page)?;
            w
        }
        None => {
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(format!("main.html#{page}").into()))
                .title("Gwarek")
                .inner_size(1000.0, 720.0)
                .min_inner_size(560.0, 440.0)
                .center()
                .build()?;
            let handle = app.clone();
            window.on_window_event(move |e| {
                if matches!(e, tauri::WindowEvent::Destroyed) {
                    let app = handle.clone();
                    tauri::async_runtime::spawn(async move { meter(app, false).await });
                }
            });
            window
        }
    };
    window.unminimize()?;
    window.show()?;
    window.set_focus()?;
    Ok(())
}

/// Poza tym prostokątem kliknięcia trafiają do okna pod spodem.
#[tauri::command]
fn set_region(window: WebviewWindow, region: Region) {
    #[cfg(target_os = "linux")]
    {
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            use gtk::prelude::WidgetExt;
            if let Ok(gtk_window) = w.gtk_window() {
                let rect = gtk::cairo::RectangleInt::new(region.x, region.y, region.w, region.h);
                gtk_window.input_shape_combine_region(Some(&gtk::cairo::Region::create_rectangle(&rect)));
            }
        });
    }
    #[cfg(windows)]
    {
        *window.state::<Hole>().0.lock().unwrap() = [region.x, region.y, region.w, region.h];
    }
}

/// Windows przepuszcza kliknięcia przez całe okno albo wcale, więc przełączamy to,
/// gdy kursor wjeżdża na pigułkę i z niej zjeżdża.
#[cfg(windows)]
#[derive(Default)]
struct Hole(Mutex<[i32; 4]>);

#[cfg(windows)]
fn watch_cursor(window: WebviewWindow) -> anyhow::Result<()> {
    window.set_ignore_cursor_events(true)?;
    let handle = window.hwnd()?.0 as isize;
    std::thread::spawn(move || {
        let mut inside = false;
        loop {
            std::thread::sleep(Duration::from_millis(40));
            let area = *window.state::<Hole>().0.lock().unwrap();
            let now = desktop::cursor_over(handle, area);
            if now != inside {
                inside = now;
                if window.set_ignore_cursor_events(!now).is_err() {
                    return;
                }
                if !now {
                    let _ = window.emit_to("pill", "leave", ());
                }
            }
        }
    });
    Ok(())
}

/// Najmniejsza odległość środka pigułki od brzegu ekranu: z boku i z góry lub dołu.
const EDGE: [f64; 2] = [44.0, 23.0];
/// Tak blisko środka ekranu pigułka sama się wyrównuje.
const SNAP: f64 = 14.0;

fn wanted_place(s: &Settings) -> Option<[f64; 2]> {
    s.pill.map(|p| p.map(f64::from))
}

/// Stawia pigułkę środkiem w danym punkcie ekranu albo na środku dołu. Okno jest szersze
/// od niej i nie wystaje za ekran, więc pigułka dowiaduje się, w którym jego miejscu ma być.
fn place(window: &WebviewWindow, center: Option<[f64; 2]>) -> tauri::Result<()> {
    // Monitor mógł zostać odłączony; wtedy pigułka wraca na środek dołu głównego.
    let on = |p: &[f64; 2]| {
        window.available_monitors().ok()?.into_iter().find(|m| {
            let (at, size) = (m.position(), m.size());
            let inside = |v: f64, from: i32, len: u32| v >= f64::from(from) && v < f64::from(from) + f64::from(len);
            inside(p[0], at.x, size.width) && inside(p[1], at.y, size.height)
        })
    };
    let found = center.and_then(|p| on(&p).map(|m| (m, Some(p))));
    let Some((m, center)) = found.or(window.primary_monitor()?.map(|m| (m, None))) else { return Ok(()) };
    let (area, scale) = (m.work_area(), m.scale_factor());
    let from = [f64::from(area.position.x), f64::from(area.position.y)];
    let size = [f64::from(area.size.width), f64::from(area.size.height)];
    let middle = from[0] + size[0] / 2.0;
    let mut c = center.unwrap_or([middle, f64::INFINITY]);
    if (c[0] - middle).abs() < SNAP * scale {
        c[0] = middle;
    }
    let own = [WIDTH * scale, HEIGHT * scale];
    let mut corner = [0.0; 2];
    for i in 0..2 {
        let edge = EDGE[i] * scale;
        c[i] = c[i].min(from[i] + size[i] - edge).max(from[i] + edge);
        // W pionie pigułka stoi nisko w oknie, bo tak stała zawsze; w poziomie na środku.
        let lead = if i == 0 { own[0] / 2.0 } else { own[1] - edge };
        corner[i] = (c[i] - lead).min(from[i] + size[i] - own[i]).max(from[i]).round();
    }
    window.set_position(tauri::PhysicalPosition::new(corner[0] as i32, corner[1] as i32))?;
    window.state::<Pill>().place.lock().unwrap().center = c;
    window.emit_to("pill", "anchor", [(c[0] - corner[0]) / scale, (c[1] - corner[1]) / scale])
}

fn build_pill(app: &AppHandle) -> anyhow::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, "pill", WebviewUrl::App("index.html".into()))
        .title("Gwarek")
        .inner_size(WIDTH, HEIGHT)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::GtkWindowExt;
        let w = window.gtk_window()?;
        // Typ „powiadomienie”: zawsze na wierzchu i nigdy nie zabiera fokusu.
        w.set_type_hint(gtk::gdk::WindowTypeHint::Notification);
        w.set_accept_focus(false);
        w.set_focus_on_map(false);
    }
    let wanted = wanted_place(&app.state::<Arc<Store>>().get());
    place(&window, wanted)?;
    window.show()?;
    place(&window, wanted)?;
    #[cfg(windows)]
    watch_cursor(window.clone())?;
    Ok(window)
}

/// Pokazuje kolejno wszystkie stany, bez mikrofonu i bez zgód GNOME.
async fn demo(ui: dictate::Report) {
    let wait = |ms| tokio::time::sleep(Duration::from_millis(ms));
    loop {
        ui(Ui::Ready { keys: "Super+Alt+Spacja".into(), mic: "AKG Ara USB Microphone".into() });
        wait(5000).await;
        for state in [Ui::Listening, Ui::Handsfree] {
            ui(state);
            for i in 0..75 {
                let t = i as f32 / 7.0;
                ui(Ui::Level { value: (t.sin() * 0.4 + 0.5) * (t * 0.31).sin().abs() });
                wait(40).await;
            }
        }
        ui(Ui::Working);
        wait(1500).await;
        ui(Ui::Done { text: "Hej, szybka sprawa: demo przenieśliśmy na piątek na piętnastą.".into() });
        wait(3000).await;
        ui(Ui::Error { text: "Nie udało się wkleić".into() });
        wait(6000).await;
    }
}

fn save_icon() -> anyhow::Result<std::path::PathBuf> {
    let icon = desktop::data_dir()?.join("gwarek.png");
    std::fs::write(&icon, include_bytes!("../icons/icon.png"))?;
    Ok(icon)
}

/// Kończy program na prośbę systemu, żeby zdążył posprzątać.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
            return std::future::pending().await;
        };
        tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
    }
    #[cfg(not(unix))]
    std::future::pending::<()>().await
}

/// Czeka na konkretną zgodę; podwójne kliknięcie poprzedniej się nie liczy.
async fn wait_for(rx: &mut mpsc::UnboundedReceiver<Go>, step: Go) {
    while let Some(got) = rx.recv().await {
        if got == step {
            return;
        }
    }
    std::future::pending().await
}

/// Od uruchomienia do dyktowania: model, zgody, silnik. Wraca dopiero przy zamykaniu programu.
async fn work(
    app: AppHandle,
    opts: Options,
    ui: dictate::Report,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
    mut steps: mpsc::UnboundedReceiver<Go>,
) {
    let (store, history) = (app.state::<Arc<Store>>().inner().clone(), app.state::<Arc<History>>().inner().clone());
    while !models::ready() {
        set_status(&app, |s| s.phase = "model");
        ui(Ui::Setup);
        wait_for(&mut steps, Go::Download).await;
        set_status(&app, |s| (s.downloading, s.error) = (true, None));
        let out = app.clone();
        let done = tokio::task::spawn_blocking(move || {
            models::download(|have, all| {
                let _ = out.emit_to("main", "download", (have, all));
            })
        });
        let error = match done.await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(format!("{e:#}")),
            Err(e) => Some(e.to_string()),
        };
        set_status(&app, |s| (s.downloading, s.error) = (false, error));
    }
    // Tylko GNOME pyta o zgody, które trzeba najpierw zapowiedzieć.
    if cfg!(target_os = "linux") && !store.get().welcomed {
        set_status(&app, |s| s.phase = "consent");
        ui(Ui::Setup);
        wait_for(&mut steps, Go::Consent).await;
    }
    loop {
        set_status(&app, |s| (s.phase, s.error) = ("loading", None));
        while cmds.try_recv().is_ok() {} // kliknięcia sprzed gotowości
        let result = async {
            desktop::register_as(Some(&save_icon()?)).await?;
            dictate::run(&opts, store.clone(), history.clone(), ui.clone(), &mut cmds).await
        };
        let Err(e) = result.await else { return };
        eprintln!("Gwarek: {e:#}");
        ui(Ui::Error { text: format!("{e:#}") });
        set_status(&app, |s| (s.phase, s.error) = ("error", Some(format!("{e:#}"))));
        tokio::select! {
            _ = wait_for(&mut steps, Go::Retry) => {}
            Some(_) = cmds.recv() => {}
        }
    }
}

fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--version") {
        println!("{}", gwarek_core::update::VERSION);
        return Ok(());
    }
    // Instalator dodaje Gwarka do menu aplikacji, zanim ktoś go pierwszy raz uruchomi.
    #[cfg(target_os = "linux")]
    if std::env::args().any(|a| a == "--register") {
        return desktop::add_to_menu(&save_icon()?);
    }
    #[cfg(windows)]
    if let Some(pid) = std::env::args().find_map(|a| a.strip_prefix("--after=")?.parse().ok()) {
        desktop::wait_for_exit(pid);
    }
    // GNOME nie pozwala oknom Waylanda stać na wierzchu ani wybrać miejsca; oknom X11 pozwala.
    #[cfg(target_os = "linux")]
    std::env::set_var("GDK_BACKEND", "x11");

    // Ostrzeżenie dla programistów, że biblioteka ikony ma następcę. Użytkownikowi nic nie mówi.
    #[cfg(target_os = "linux")]
    gtk::glib::log_set_handler(Some("libayatana-appindicator"), gtk::glib::LogLevels::LEVEL_WARNING, false, false, |_, _, _| {});

    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_demo = args.iter().any(|a| a == "--demo");
    let opts = Mutex::new(Some(Options::from_args(&args)?));
    let (cmds, rx) = mpsc::unbounded_channel();
    let rx = Mutex::new(Some(rx));
    let ready = Arc::new(Notify::new());
    let presses = cmds.clone();
    let (picked, mut picks) = mpsc::unbounded_channel();
    let mouse = Mouse::start(move |e| match e {
        mouse::Event::Key(key, at) => drop(presses.send(Cmd::Mouse(key, at))),
        mouse::Event::Picked(code) => drop(picked.send(code)),
    })?;
    let updated = args.iter().any(|a| a == "--updated");

    let hidden = args.iter().any(|a| a == "--hidden");
    let store = Arc::new(Store::open()?);
    let history = Arc::new(History::open()?);
    let (go_tx, go_rx) = mpsc::unbounded_channel();
    let go_rx = Mutex::new(Some(go_rx));
    if let Err(e) = totals::backfill(&history).and_then(|()| history.prune(store.get().keep_days)) {
        eprintln!("Gwarek: {e:#}");
    }
    tauri::Builder::default()
        // Biblioteka okien rejestruje „surowe wejście”, a wtedy Windows omija nasze zaczepy (`hooks.rs`),
        // gdy aktywne jest okno Gwarka: skrót i przycisk myszy przestają tam działać.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        // Drugie uruchomienie pokazuje okno pierwszego, zamiast słuchać podwójnie.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_page(app, "start");
        }))
        .manage(Pill { cmds, ready: ready.clone(), place: Default::default() })
        .manage(Engine {
            status: Mutex::new(Status { phase: "loading", ..Default::default() }),
            go: go_tx,
            meter: Default::default(),
        })
        .manage(mouse)
        .manage(update::Updates::default())
        .manage(store.clone())
        .manage(history.clone())
        .invoke_handler(tauri::generate_handler![
            toggle, cancel, pill_ready, pill_drag, set_region, status, go, version, show_main, copy_text,
            settings_get, settings_set, preview, autostart, mics, meter, totals_list, mouse_access, mouse_allow, mouse_allowed, mouse_forbid, mouse_pick,
            update::update_status, update::update_check, update::update_install, history_list, history_delete, history_restore, history_clear
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(windows)]
            handle.manage(Hole::default());
            build_pill(&handle)?;
            if !is_demo {
                handle.state::<Mouse>().set(store.get().mouse);
            }
            let out = handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(code) = picks.recv().await {
                    let _ = out.emit_to("main", "mouse", code);
                }
            });
            // Ctrl+C w terminalu i wylogowanie też mają oddać przycisk myszy.
            let out = handle.clone();
            tauri::async_runtime::spawn(async move {
                stop_signal().await;
                out.exit(0);
            });
            app.set_theme(theme(&store.get()));
            // Bez dokończonego ustawiania program nic nie robi, więc okno musi się pokazać.
            if !is_demo && (!hidden || !store.get().welcomed) {
                open_main(&handle, "start")?;
            }
            let show = MenuItem::with_id(app, "start", "Otwórz Gwarka", true, None::<&str>)?;
            let settings = MenuItem::with_id(app, "ustawienia", "Ustawienia", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Zakończ Gwarka", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &settings, &quit])?;
            *handle.state::<update::Updates>().menu.lock().unwrap() = Some(menu.clone());
            let mut tray = TrayIconBuilder::new()
                .tooltip("Gwarek")
                .menu(&menu)
                .on_menu_event(|app, e| {
                    if e.id() == "quit" {
                        app.exit(0);
                    } else if e.id() == "update" {
                        tauri::async_runtime::spawn(update::install(app.clone()));
                    } else {
                        show_page(app, e.id().as_ref());
                    }
                })
                // Linux i tak pokazuje tylko menu; w Windowsie lewy przycisk otwiera okno.
                .show_menu_on_left_click(cfg!(target_os = "linux"))
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show_page(tray.app_handle(), "start");
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            let out = handle.clone();
            let busy = handle.state::<update::Updates>().busy.clone();
            let ui: dictate::Report = Arc::new(move |u| {
                match &u {
                    Ui::Listening | Ui::Handsfree | Ui::Working => busy.store(true, Ordering::Relaxed),
                    Ui::Done { .. } | Ui::Info { .. } | Ui::Error { .. } | Ui::Cancelled => busy.store(false, Ordering::Relaxed),
                    _ => {}
                }
                if let Ui::Ready { keys, mic } | Ui::Changed { keys, mic } = &u {
                    set_status(&out, |s| {
                        (s.phase, s.keys, s.mic) = ("ready", Some(keys.clone()), Some(mic.clone()));
                    });
                }
                if let Ui::Loading { label } = &u {
                    set_status(&out, |s| s.note = Some(label.clone()));
                }
                let _ = match u {
                    Ui::Saved => out.emit_to("main", "history", ()),
                    u => out.emit_to("pill", "ui", u),
                };
            });
            let (opts, rx, steps) = (opts.lock().unwrap().take(), rx.lock().unwrap().take(), go_rx.lock().unwrap().take());
            tauri::async_runtime::spawn(async move {
                ready.notified().await;
                if is_demo {
                    return demo(ui).await;
                }
                if let (Some(opts), Some(rx), Some(steps)) = (opts, rx, steps) {
                    tauri::async_runtime::spawn(update::watch(handle.clone()));
                    if updated {
                        tauri::async_runtime::spawn(async {
                            tokio::time::sleep(Duration::from_secs(3)).await;
                            update::announce().await;
                        });
                    }
                    work(handle, opts, ui, rx, steps).await;
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())?
        .run(|app, e| {
            if matches!(e, tauri::RunEvent::Exit) {
                cleanup(app);
            }
        });
    Ok(())
}
