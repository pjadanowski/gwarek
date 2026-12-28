// Okno główne: Start, Słownik, Styl, Ustawienia i pierwsze uruchomienie.
import { birdSvg } from "./bird.js";

const { invoke } = window.__TAURI__.core, { listen } = window.__TAURI__.event;
const $ = (s, r = document) => r.querySelector(s);
const app = $("#app"), toast = $("#toast");
const WIN = navigator.userAgent.includes("Windows"), SUPER = WIN ? "Win" : "Super";
const STEP = 200, TYPING = 40; // słów na minutę na klawiaturze, do porównania
const PATHS = {
  home: '<path d="M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z"/>',
  book: '<path d="M5 18V5.5A1.5 1.5 0 0 1 6.5 4H18a1 1 0 0 1 1 1v15H7a2 2 0 0 1 0-4h12"/>',
  pen: '<path d="M4 20l1-4L16 5l3 3L8 19zM14 7l3 3"/>',
  sliders: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  up: '<path d="M12 19V6M6 12l6-6 6 6"/>',
  search: '<circle cx="11" cy="11" r="6"/><path d="M20 20l-4.5-4.5"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  text: '<path d="M4 6h16M4 12h16M4 18h9"/>', speed: '<path d="M4 18a9 9 0 1 1 16 0M12 15l4-5"/>',
  bolt: '<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>', clock: '<circle cx="12" cy="12" r="8"/><path d="M12 7.5V12l3 2"/>',
};
const icon = (n) => `<svg class="i" viewBox="0 0 24 24" aria-hidden="true">${PATHS[n]}</svg>`;

/** Element z właściwości i dzieci. Teksty użytkownika zawsze przez textContent, nigdy przez innerHTML. */
const el = (tag, props = {}, ...kids) => {
  const { attrs = {}, ...rest } = props, e = Object.assign(document.createElement(tag), rest);
  for (const [k, v] of Object.entries(attrs)) if (v != null) e.setAttribute(k, v);
  e.append(...kids.filter((k) => k != null));
  return e;
};
const raw = (html) => { const t = document.createElement("template"); t.innerHTML = html; return t.content; };
const plain = (s) => s.toLocaleLowerCase("pl");
const plural = (n, one, few, many) => (n === 1 ? one : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? few : many);

let settings, status, entries = [], totals = [], page = "start", limit = STEP, query = "", step = 2, undo = null, toastTimer = 0, waiting = 0, metering = false, update = {};
const open = new Set();

async function save(change) {
  const next = structuredClone(settings);
  change(next);
  try { settings = await invoke("settings_set", { settings: next }); applyTheme(); return true; }
  catch (e) { say(`Nie udało się zapisać: ${e}`); return false; }
}
function applyTheme() {
  if (settings.theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = settings.theme;
}
const keycaps = (keys) => el("span", { className: "keys" }, ...(keys || `${SUPER}+Alt+Spacja`).split("+").map((k) => el("kbd", { textContent: k.trim() })));

function say(message, onUndo) {
  undo = onUndo;
  toast.firstElementChild.textContent = message;
  toast.lastElementChild.hidden = !onUndo;
  toast.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { toast.hidden = true; }, 6000);
}
toast.lastElementChild.onclick = async () => {
  toast.hidden = true;
  try { await undo?.(); } catch (e) { say(`Nie udało się cofnąć: ${e}`); }
};

function ask(title, text, action, danger = true) {
  const d = $("#confirm");
  $("h2", d).textContent = title;
  $("p", d).textContent = text;
  const yes = $("[value=yes]", d);
  yes.textContent = action;
  yes.className = `btn ${danger ? "danger" : "main"}`;
  d.returnValue = "no";
  d.showModal();
  return new Promise((done) => { d.onclose = () => done(d.returnValue === "yes"); });
}

// ---------- szkielet ----------

const TABS = [["start", "Start", "home"], ["slownik", "Słownik", "book"], ["styl", "Styl", "pen"], ["ustawienia", "Ustawienia", "sliders"]];
const inFirst = () => !settings.welcomed || status.phase === "model";

function draw() {
  meter(false);
  if (inFirst()) return drawFirst();
  const go = (id) => () => { page = id; query = ""; limit = STEP; draw(); };
  const side = el("div", { className: "side" },
    el("div", { className: "logo" }, raw(`<span>${birdSvg(34)}</span><b>Gwarek</b>`)),
    el("nav", { className: "tabs", ariaLabel: "Gwarek" }, ...TABS.map(([id, name, i]) =>
      el("button", { className: "tab", onclick: go(id), title: name, attrs: { "aria-current": id === page ? "page" : null } }, raw(`${icon(i)}<b>${name}</b>`)))),
    el("button", { className: "tab new", id: "new", hidden: true, onclick: () => invoke("update_install") }),
    el("div", { className: "status" }));
  const main = el("main", { tabIndex: -1 }, PAGES[page]());
  app.replaceChildren(el("div", { className: "shell" }, side, main));
  drawStatus();
  drawUpdate();
  if (page === "start") feed();
}

function drawStatus() {
  const box = $(".status");
  if (!box) return;
  const name = { ready: "Gotowy do słuchania", error: "Nie działa", loading: status.note ?? "Uruchamiam" }[status.phase] ?? "Czekam";
  box.dataset.phase = status.phase;
  box.replaceChildren(el("b", { textContent: name }), status.phase === "ready" ? status.mic ?? "" : "");
  const hint = $("#hint");
  // Dopóki GNOME nie potwierdzi skrótu, nie wiemy, jaki jest.
  if (status.keys) hint?.replaceChildren("Przytrzymaj ", keycaps(status.keys), " i mów. Tekst wklei się tam, gdzie masz kursor.");
  else hint?.replaceChildren("Za chwilę będzie można mówić.");
  const alert = $("#alert");
  if (alert) {
    const failed = status.phase === "error";
    // Z zapamiętaną zgodą trwa to chwilę, więc nie straszymy od razu.
    alert.hidden = !failed;
    $("button", alert).hidden = !failed;
    $("span", alert).textContent = failed ? `Gwarek nie może słuchać: ${status.error}` : "GNOME czeka na Twoją zgodę. Okno z pytaniem może być schowane pod spodem.";
    clearTimeout(waiting);
    if (status.phase === "loading" && status.note?.includes("GNOME")) waiting = setTimeout(() => { alert.hidden = false; }, 2500);
  }
}

// ---------- Start ----------

function start() {
  const hour = new Date().getHours();
  const search = el("input", { className: "field", type: "search", value: query, placeholder: "Szukaj w tekstach", ariaLabel: "Szukaj w tekstach", autocomplete: "off", spellcheck: false,
    id: "search", oninput: (e) => { query = e.target.value; limit = STEP; feed(); } });
  return el("div", { className: "page" },
    el("div", { className: "alert", id: "alert", hidden: true, attrs: { role: "alert" } }, el("span", { className: "grow" }),
      el("button", { className: "btn main", textContent: "Spróbuj ponownie", onclick: () => invoke("go", { step: "retry" }) })),
    el("div", { className: "hello" }, el("div", { className: "grow" }, el("h1", { textContent: hour >= 18 || hour < 5 ? "Dobry wieczór" : "Dzień dobry" }), el("p", { id: "hint" })), raw(birdSvg(96))),
    stats(),
    el("div", { className: "recent" }, el("h2", { textContent: "Ostatnie teksty" }), el("label", { className: "search" }, raw(icon("search")), search)),
    el("div", { className: "feed", id: "feed" }));
}

function stats() {
  const now = new Date(), monday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - ((now.getDay() + 6) % 7)).getTime();
  const week = totals.filter((t) => t.at >= monday), sum = (k) => week.reduce((s, t) => s + (t[k] ?? 0), 0);
  const words = sum("words"), minutes = sum("audio_ms") / 6e4, saved = Math.max(0, words / TYPING - minutes);
  const waits = week.map((t) => t.wait_ms).filter((w) => w != null).sort((a, b) => a - b), wait = waits[waits.length >> 1];
  const time = saved >= 90 ? `${(saved / 60).toLocaleString("pl", { maximumFractionDigits: 1 })} godz.` : `${Math.round(saved)} min`;
  const cell = (i, name, value, title = "") => el("div", { title }, el("dt", {}, raw(icon(i)), name), el("dd", { textContent: value }));
  return el("dl", { className: "stats card", id: "stats" },
    cell("text", "W tym tygodniu", `${words.toLocaleString("pl")} ${plural(words, "słowo", "słowa", "słów")}`),
    cell("speed", "Tempo mówienia", minutes ? `${Math.round(words / minutes)} na min` : "–", "Słowa na minutę nagrania, razem z pauzami"),
    cell("clock", "Mniej pisania o", words ? time : "–", `Wobec pisania ${TYPING} słów na minutę`),
    cell("bolt", "Czekanie na tekst", wait != null ? `${(wait / 1000).toLocaleString("pl", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} s` : "–", "Od puszczenia klawiszy do gotowego tekstu, zwykle"));
}

const day = (ms) => {
  const d = new Date(ms), now = new Date(), midnight = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate());
  const ago = Math.round((midnight(now) - midnight(d)) / 864e5);
  if (ago === 0) return "Dzisiaj";
  if (ago === 1) return "Wczoraj";
  return d.toLocaleDateString("pl", { weekday: "long", day: "numeric", month: "long", ...(d.getFullYear() !== now.getFullYear() && { year: "numeric" }) });
};
/** Tekst zaznaczony w tym wpisie albo pusty. */
function selectedIn(node) {
  const s = getSelection();
  return s.rangeCount && node.contains(s.anchorNode) && node.contains(s.focusNode) ? s.toString().trim() : "";
}

function row(entry) {
  const text = el("div", { className: "text", textContent: entry.text });
  const copy = el("button", { className: "btn copy", textContent: "Kopiuj" });
  copy.onmousedown = (e) => e.preventDefault(); // bez tego kliknięcie skasowałoby zaznaczenie
  copy.onclick = async () => {
    try {
      await invoke("copy_text", { text: selectedIn(text) || entry.text });
      copy.textContent = "Gotowe";
      copy.className = "btn copy ok";
    } catch (e) { say(`Nie udało się skopiować: ${e}`); }
    setTimeout(() => { copy.className = "btn copy"; copy.textContent = "Kopiuj"; markSelection(); }, 1200);
  };
  const remove = el("button", { className: "icon red", ariaLabel: "Usuń", title: "Usuń" }, raw(icon("trash")));
  remove.onclick = async () => {
    try { await invoke("history_delete", { id: entry.id }); } catch (e) { return say(`Nie udało się usunąć: ${e}`); }
    await load(true);
    say("Usunięto tekst", async () => { await invoke("history_restore", { entry }); await load(true); });
  };
  const at = new Date(entry.id);
  const time = el("time", { textContent: at.toLocaleTimeString("pl", { hour: "2-digit", minute: "2-digit" }), title: at.toLocaleString("pl") });
  return el("article", {}, time, text, el("div", { className: "actions" }, copy, remove));
}

function feed() {
  const box = $("#feed");
  if (!box) return;
  const wanted = plain(query.trim()), hits = wanted ? entries.filter((e) => plain(e.text).includes(wanted)) : entries;
  if (!hits.length) {
    const [title, text] = wanted ? ["Nic nie znalazłem", "Spróbuj innego słowa."] : settings.save_history ? ["Jeszcze nic tu nie ma", "Podyktowane teksty pojawią się tutaj."] : ["Historia jest wyłączona", "Możesz ją włączyć w Ustawieniach."];
    box.replaceChildren(el("div", { className: "empty" }, el("b", { textContent: title }), text));
    return;
  }
  const groups = [];
  for (const e of hits.slice(0, limit)) {
    const name = day(e.id);
    if (groups.at(-1)?.name !== name) groups.push({ name, rows: [] });
    groups.at(-1).rows.push([e, row(e)]);
  }
  box.replaceChildren(...groups.flatMap((g) => [el("h3", { className: "day", textContent: g.name }), el("div", { className: "card" }, ...g.rows.map((r) => r[1]))]));
  for (const [e, article] of groups.flatMap((g) => g.rows)) fold(e, article);
  if (hits.length > limit) box.append(el("button", { className: "btn older", textContent: "Pokaż starsze", onclick: () => { limit += STEP; feed(); } }));
}

function fold(entry, article) {
  const text = $(".text", article);
  text.classList.add("short");
  if (text.scrollHeight <= text.clientHeight + 2) return text.classList.remove("short");
  const more = el("button", { className: "more" });
  const set = (isOpen) => {
    text.classList.toggle("short", !isOpen);
    more.textContent = isOpen ? "Zwiń" : "Pokaż całość";
    isOpen ? open.add(entry.id) : open.delete(entry.id);
  };
  more.onclick = () => set(!open.has(entry.id));
  set(open.has(entry.id));
  article.append(more);
}

function markSelection() {
  for (const a of document.querySelectorAll("article")) {
    const copy = $(".copy", a), partial = !!selectedIn($(".text", a));
    if (copy.classList.contains("ok")) continue;
    copy.classList.toggle("partial", partial);
    copy.textContent = partial ? "Zaznaczone" : "Kopiuj";
    copy.title = partial ? "Kopiuj zaznaczony fragment" : "";
  }
}

async function load(force = false) {
  try { [entries, totals] = await Promise.all([invoke("history_list"), invoke("totals_list")]); }
  catch (e) { say(`Nie udało się wczytać historii: ${e}`); }
  const box = $("#feed");
  if (!box) return;
  const redraw = () => {
    const main = $("main"), top = main?.scrollTop;
    $("#stats")?.replaceWith(stats());
    feed();
    if (main) main.scrollTop = top;
  };
  // Nowy wpis nie może zabrać zaznaczenia, które ktoś właśnie robi.
  const s = getSelection();
  if (force || s.isCollapsed || !box.contains(s.anchorNode)) return redraw();
  document.addEventListener("selectionchange", function later() {
    if (!getSelection().isCollapsed) return;
    document.removeEventListener("selectionchange", later);
    redraw();
  });
}

// ---------- Słownik ----------

function dictionary() {
  const from = el("input", { className: "field grow", placeholder: "Gwarek pisze, np. gołnome", ariaLabel: "Gwarek pisze", required: true, maxLength: 80 });
  const to = el("input", { className: "field grow", placeholder: "Ma być, np. GNOME", ariaLabel: "Ma być", required: true, maxLength: 200 });
  const add = async (e) => {
    e.preventDefault();
    const word = { from: from.value.trim(), to: to.value.trim() };
    if (!word.from || !word.to) return;
    // To samo wyrażenie drugi raz zastępuje poprzednie.
    if (await save((s) => { s.words = [word, ...s.words.filter((w) => plain(w.from) !== plain(word.from))]; })) { draw(); $("form.add input").focus(); }
  };
  const remove = (word) => async () => {
    const before = settings.words;
    if (!(await save((s) => { s.words = s.words.filter((w) => w.from !== word.from); }))) return;
    draw();
    say("Usunięto ze słownika", async () => { await save((s) => { s.words = before; }); draw(); });
  };
  const rows = settings.words.map((w) => el("tr", {}, el("td", { className: "soft", textContent: w.from }), el("td", {}, el("b", { textContent: w.to })),
    el("td", {}, el("button", { className: "icon red", ariaLabel: `Usuń ${w.from}`, title: "Usuń", onclick: remove(w) }, raw(icon("trash"))))));
  return el("div", { className: "page" }, el("h1", { textContent: "Słownik" }),
    el("p", { className: "lead", textContent: "Nazwy i terminy, które Gwarek ma zapisywać po Twojemu. Odmienione formy, np. „GNOME’a”, dodaj osobno." }),
    el("form", { className: "add", onsubmit: add }, from, to, el("button", { className: "btn main", textContent: "Dodaj" })),
    el("div", { className: "card" }, rows.length
      ? el("table", {}, raw("<thead><tr><th>Gwarek pisze</th><th>Ma być</th><th></th></tr></thead>"), el("tbody", {}, ...rows))
      : el("div", { className: "empty" }, el("b", { textContent: "Słownik jest pusty" }), "Dodaj powyżej pierwszą nazwę, którą Gwarek zapisuje źle.")));
}

// ---------- Styl ----------

const SAMPLE = "Yyy, cześć, wyślę to to jutro rano nowa linia eee, pozdrawiam.";
const setting = (title, note, control, tag = "div") => el(tag, { className: "set" }, el("span", { className: "grow" }, el("b", { textContent: title }), note ? el("small", {}, note) : null), ...[control].flat());
const toggle = (checked, onchange) => el("input", { type: "checkbox", className: "sw", checked, onchange, attrs: { role: "switch" } });

function style() {
  const result = el("p");
  const show = async () => { result.textContent = await invoke("preview", { settings, sample: SAMPLE }); };
  const rule = (key, title, note) => setting(title, note, toggle(settings.style[key], async (e) => {
    if (!(await save((s) => { s.style[key] = e.target.checked; }))) e.target.checked = settings.style[key];
    show();
  }), "label");
  show();
  return el("div", { className: "page" }, el("h1", { textContent: "Styl" }),
    el("p", { className: "lead", textContent: "Co Gwarek poprawia, zanim wklei tekst. Wszystko dzieje się na tym komputerze." }),
    el("div", { className: "preview card" }, el("div", {}, el("h3", { textContent: "Mówisz" }), el("p", { textContent: SAMPLE })), el("div", { ariaLive: "polite" }, el("h3", { textContent: "Gwarek wpisuje" }), result)),
    el("div", { className: "card" },
      rule("fillers", "Usuwaj „yyy”, „eee” i „hmm”", "Dźwięki namysłu znikają z tekstu."),
      rule("repeats", "Usuwaj powtórzone słowa", "„to to jutro” zmienia się w „to jutro”. Liczby zostają. Wyłącz, jeśli mówisz „bardzo bardzo”."),
      rule("commands", "Komendy głosowe", "„Nowa linia”, „nowy wiersz” i „nowy akapit” łamią tekst."),
      rule("no_final_dot", "Bez kropki na końcu", "Dobre do krótkich wiadomości na czacie.")));
}

// ---------- Ustawienia ----------

const bar = () => el("span", { className: "meter", ariaHidden: "true" }, el("i"));
async function meter(on) {
  if (!on && !metering) return;
  metering = on;
  try { await invoke("meter", { on }); } catch (e) { metering = false; say(`Mikrofon nie działa: ${e}`); }
}

function micSelect(after) {
  const select = el("select", { className: "field", ariaLabel: "Mikrofon", style: "width:260px" });
  const options = [["", "Wybieraj automatycznie"], ["default", "Domyślny w systemie"]];
  const fill = () => { select.replaceChildren(...options.map(([value, name]) => el("option", { value, textContent: name }))); select.value = settings.mic ?? ""; };
  fill();
  invoke("mics").then((list) => {
    options.push(...list.map((m) => [m.name, m.label]));
    if (settings.mic && !options.some(([v]) => v === settings.mic)) options.push([settings.mic, "Zapisany mikrofon (odłączony)"]);
    fill();
  }).catch((e) => say(`Nie widzę mikrofonów: ${e}`));
  select.onchange = async () => { await save((s) => { s.mic = select.value || null; }); after?.(); };
  return select;
}

function settingsPage() {
  const pick = (label, value, options, onchange) => {
    const s = el("select", { className: "field", ariaLabel: label }, ...options.map(([v, name]) => el("option", { value: v, textContent: name })));
    s.value = value;
    s.onchange = () => onchange(s);
    return s;
  };
  const group = (name, ...rows) => el("div", { className: "group" }, el("h2", { textContent: name }), el("div", { className: "card" }, ...rows));
  const seconds = (v) => (v > 0 ? `${v.toLocaleString("pl", { minimumFractionDigits: 1 })} s` : "wyłączone");
  const out = el("output", { textContent: seconds(settings.auto_stop) });
  const range = el("input", { type: "range", min: 0, max: 6, step: 0.5, value: settings.auto_stop, ariaLabel: "Długość ciszy w sekundach",
    oninput: () => { out.textContent = seconds(+range.value); }, onchange: () => save((s) => { s.auto_stop = +range.value; }) });
  const test = el("button", { className: "btn", id: "test", textContent: "Sprawdź", onclick: async () => { await meter(!metering); test.textContent = metering ? "Zatrzymaj" : "Sprawdź"; if (!metering) level(0); } });
  const restart = () => { if (metering) meter(true); };
  const auto = toggle(false, async () => { try { auto.checked = await invoke("autostart", { on: auto.checked }); } catch (e) { auto.checked = !auto.checked; say(`Nie udało się: ${e}`); } });
  invoke("autostart", { on: null }).then((on) => { auto.checked = on; });
  const keep = pick("Usuwaj stare teksty", settings.keep_days, [[0, "Nigdy"], [30, "Po 30 dniach"], [7, "Po 7 dniach"], [1, "Po jednym dniu"]], async (s) => {
    const days = +s.value, old = days ? entries.filter((e) => e.id < Date.now() - days * 864e5).length : 0;
    if (old && !(await ask("Usunąć starsze teksty?", `Liczba tekstów do usunięcia teraz: ${old}. Tego nie da się cofnąć.`, "Usuń"))) { s.value = settings.keep_days; return; }
    await save((x) => { x.keep_days = days; });
  });
  const clear = el("button", { className: "btn red", textContent: "Usuń wszystko", onclick: async () => {
    if (!entries.length) return say("Historia jest już pusta");
    if (!(await ask("Usunąć całą historię?", `Liczba tekstów do usunięcia: ${entries.length}. Tego nie da się cofnąć.`, "Usuń wszystko"))) return;
    try { await invoke("history_clear"); await load(true); say("Historia jest pusta"); } catch (e) { say(`Nie udało się usunąć: ${e}`); }
  } });
  const about = el("p", { className: "about soft" });
  invoke("version").then((v) => { about.textContent = `Gwarek ${v}. Rozpoznawanie: Parakeet TDT (NVIDIA) i Parakeet Ultra (Moondream), CC-BY-4.0.`; });
  const checks = toggle(settings.check_updates, (e) => save((s) => { s.check_updates = e.target.checked; }));
  return el("div", { className: "page" }, el("h1", { textContent: "Ustawienia" }),
    group("Dyktowanie",
      setting("Skrót", "Przytrzymaj, żeby mówić. Stuknij, żeby nagrywać bez trzymania.", [el("span", { id: "keys" }, keycaps(status.keys)), el("button", { className: "btn", textContent: "Zmień", onclick: capture })]),
      setting("Przycisk myszy", "Działa obok skrótu, tak samo: przytrzymaj albo stuknij.", el("span", { id: "mouse", className: "pair" }, ...mouseButtons())),
      setting("Mikrofon", el("span", {}, "„Sprawdź” pokazuje poziom głosu. Nic nie jest nagrywane.", bar()), [micSelect(restart), test]),
      setting("Zatrzymaj po ciszy", "Tylko w trybie bez trzymania.", [out, range])),
    group("Program",
      setting("Uruchamiaj po zalogowaniu", "Bez otwierania tego okna.", auto, "label"),
      setting("Aktualizacje", el("span", { id: "upnote" }), el("button", { className: "btn", id: "upgo" })),
      setting("Sprawdzaj aktualizacje", "Co 6 godzin. Nowa wersja instaluje się dopiero po kliknięciu.", checks, "label"),
      setting("Położenie pigułki", "Przeciągnij ją myszą tam, gdzie Ci pasuje.", el("button", { className: "btn", id: "center", textContent: "Wróć na środek dołu", disabled: !settings.pill, onclick: async (e) => { if (await save((s) => { s.pill = null; })) e.target.disabled = true; } })),
      setting("Motyw", "", pick("Motyw", settings.theme, [["system", "Jak w systemie"], ["light", "Jasny"], ["dark", "Ciemny"]], (s) => save((x) => { x.theme = s.value; })))),
    group("Prywatność",
      setting("Zapisuj historię", "Tylko na tym komputerze. Dźwięku Gwarek nigdy nie zapisuje.", toggle(settings.save_history, (e) => save((s) => { s.save_history = e.target.checked; })), "label"),
      setting("Usuwaj stare teksty", "", keep),
      setting("Cała historia", "Statystyki zostają. Są w nich tylko liczby, bez treści.", clear)),
    about);
}

// ---------- aktualizacje ----------

function drawUpdate() {
  const { phase, version, error, checked } = update, ready = phase === "ready", busy = ["checking", "downloading", "installing"].includes(phase);
  const side = $("#new"), note = $("#upnote"), go = $("#upgo");
  if (side) { side.hidden = !ready; side.title = `Zaktualizuj do ${version}`; side.replaceChildren(raw(icon("up")), el("b", { textContent: `Zaktualizuj do ${version}` })); }
  if (!note) return;
  note.textContent = error ?? (ready ? `Wersja ${version} jest gotowa. ${update.notes ?? ""}` : {
    off: "Ta kopia nie aktualizuje się sama. Zainstaluj Gwarka ze strony.", checking: "Sprawdzam…", downloading: `Pobieram wersję ${version}…`, installing: "Uruchamiam nową wersję…" }[phase]
    ?? (checked ? `Masz najnowszą wersję. Sprawdzono ${new Date(checked).toLocaleString("pl", { dateStyle: "short", timeStyle: "short" })}.` : "Jeszcze nie sprawdzano."));
  go.textContent = ready ? "Zaktualizuj" : "Sprawdź teraz";
  go.classList.toggle("main", ready);
  go.disabled = busy || phase === "off";
  go.onclick = () => invoke(ready ? "update_install" : "update_check");
}

// ---------- przycisk myszy ----------

const mouseName = (code) => ({ 0x113: "Boczny „wstecz”", 0x114: "Boczny „dalej”" }[code] ?? `Przycisk ${code - 0x10f}`);

function mouseButtons() {
  const set = settings.mouse != null;
  return [set ? el("span", { className: "keys" }, el("kbd", { textContent: mouseName(settings.mouse) })) : null,
    set ? el("button", { className: "btn", textContent: "Usuń", onclick: dropMouse }) : null,
    el("button", { className: "btn", textContent: set ? "Zmień" : "Ustaw", onclick: pickMouse })].filter(Boolean);
}
const drawMouse = () => $("#mouse")?.replaceChildren(...mouseButtons());

async function pickMouse() {
  const access = await invoke("mouse_access");
  if (access === "missing") return say("Nie widzę myszy z dodatkowymi przyciskami");
  if (access === "denied") {
    if (!(await ask("Zezwolić na odczyt myszy?", "GNOME nie przekazuje programom przycisków myszy, więc system zapyta o hasło administratora. Potem programy uruchomione na Twoim koncie będą mogły odczytywać ruchy i kliknięcia myszy. Klawiatury to nie dotyczy.", "Zezwól", false))) return;
    try { await invoke("mouse_allow"); } catch (e) { return say(`Nie udało się: ${e}`); }
  }
  const d = $("#capmouse"), pressed = $("#pressed"), ok = $(".main", d);
  let code = null;
  pressed.textContent = "Czekam na boczny albo inny dodatkowy przycisk…";
  ok.disabled = true;
  d.returnValue = "no";
  const stop = await listen("mouse", (e) => { code = e.payload; pressed.textContent = mouseName(code); ok.disabled = false; });
  d.onclose = async () => {
    stop();
    // Najpierw zapis: przy wyłączonym wybieraniu i braku przycisku mysz się zamyka.
    if (d.returnValue === "yes" && code != null && await save((s) => { s.mouse = code; })) say(`${mouseName(code)}: przytrzymaj i mów`);
    await invoke("mouse_pick", { on: false });
    drawMouse();
  };
  d.showModal();
  await invoke("mouse_pick", { on: true });
}

async function dropMouse() {
  if (!(await save((s) => { s.mouse = null; }))) return;
  drawMouse();
  if (await invoke("mouse_allowed") && await ask("Cofnąć też dostęp do myszy?", "Przycisk jest już usunięty. System zapyta o hasło administratora i zamknie programom odczyt myszy.", "Cofnij dostęp", false)) {
    try { settings = await invoke("mouse_forbid"); say("Dostęp do myszy cofnięty"); } catch (e) { say(`Nie udało się: ${e}`); }
  }
}
// Boczne przyciski cofałyby stronę w tym oknie.
for (const type of ["mousedown", "mouseup", "auxclick"]) addEventListener(type, (e) => { if (e.button > 2) e.preventDefault(); }, true);

// Nazwa klawisza dla portalu (xkb) i dla człowieka.
function keyName(code) {
  if (/^Key[A-Z]$/.test(code)) return [code[3].toLowerCase(), code[3]];
  if (/^Digit\d$/.test(code)) return [code[5], code[5]];
  if (/^F([1-9]|1[0-2])$/.test(code)) return [code, code];
  return { Space: ["space", "Spacja"], Insert: ["Insert", "Insert"], Home: ["Home", "Home"], End: ["End", "End"], Pause: ["Pause", "Pause"], ScrollLock: ["Scroll_Lock", "Scroll Lock"], ContextMenu: ["Menu", "Menu"], Delete: ["Delete", "Delete"], PageUp: ["Prior", "Page Up"], PageDown: ["Next", "Page Down"],
    ArrowUp: ["Up", "↑"], ArrowDown: ["Down", "↓"], ArrowLeft: ["Left", "←"], ArrowRight: ["Right", "→"], Backquote: ["grave", "`"], Minus: ["minus", "-"], Equal: ["equal", "="], Comma: ["comma", ","], Period: ["period", "."], Slash: ["slash", "/"], Semicolon: ["semicolon", ";"] }[code];
}

function capture() {
  const d = $("#capture"), heard = $("#heard"), ok = $(".main", d);
  let trigger = null, held = false;
  heard.textContent = "Na przykład Ctrl+Alt+G albo F9.";
  ok.disabled = true;
  // WebKitGTK nie ustawia metaKey dla klawisza Super, więc pilnujemy go sami.
  const isSuper = (e) => /^(Meta|OS|Super)/.test(e.code) || /^(Meta|OS|Super)/.test(e.key);
  const onUp = (e) => { if (isSuper(e)) held = false; };
  const onKey = (e) => {
    if (isSuper(e)) held = true;
    if (e.key === "Escape" || (["Tab", "Enter"].includes(e.key) && !e.ctrlKey && !e.altKey)) return;
    e.preventDefault();
    const mods = [[e.ctrlKey, "CTRL", "Ctrl"], [held || e.metaKey, "LOGO", SUPER], [e.altKey, "ALT", "Alt"], [e.shiftKey, "SHIFT", "Shift"]].filter((m) => m[0]);
    const key = keyName(e.code), alone = /^F\d+$|^(Pause|ScrollLock|ContextMenu|Insert)$/.test(e.code);
    const strong = mods.some((m) => m[1] !== "SHIFT");
    trigger = key && (strong || alone) ? [...mods.map((m) => m[1]), key[0]].join("+") : null;
    ok.disabled = !trigger;
    const shown = [...mods.map((m) => m[2]), key?.[1] ?? ""].filter(Boolean).join("+");
    heard.textContent = trigger ? shown : key ? `${shown}: dodaj Ctrl, Alt albo ${SUPER}` : shown || "Tego klawisza nie da się użyć";
  };
  d.addEventListener("keydown", onKey);
  d.addEventListener("keyup", onUp);
  d.returnValue = "no";
  d.onclose = async () => {
    d.removeEventListener("keydown", onKey);
    d.removeEventListener("keyup", onUp);
    if (d.returnValue !== "yes" || !trigger || trigger === settings.trigger) return;
    if (await save((s) => { s.trigger = trigger; })) say(WIN ? "Skrót zmieniony" : "Potwierdź skrót w oknie GNOME, jeśli się pojawi");
  };
  d.showModal();
  d.focus();
}

const PAGES = { start, slownik: dictionary, styl: style, ustawienia: settingsPage };

// ---------- pierwsze uruchomienie ----------

const STEPS = ["Model mowy", WIN ? "Uruchomienie" : "Zgody systemu", "Mikrofon", "Pierwsze zdanie"];
const firstStep = () => (status.phase === "model" ? 0 : status.phase === "ready" ? step : 1);

function drawFirst() {
  const at = firstStep(), wrong = status.error ? el("p", { className: "wrong", textContent: status.error, attrs: { role: "alert" } }) : null;
  const main = (textContent, onclick, disabled = false) => el("button", { className: "btn main", textContent, onclick, disabled });
  const move = (n) => () => { step = n; draw(); };
  const views = [
    () => [el("h2", { textContent: "Pobierz model mowy" }), el("p", { textContent: "488 MB, tylko raz. Dzięki niemu mowa jest rozpoznawana na tym komputerze i działa bez internetu." }),
      status.downloading ? el("div", { className: "prog", attrs: { role: "progressbar", "aria-label": "Pobieranie" } }, el("i")) : null,
      status.downloading ? el("p", { className: "soft", id: "bytes", textContent: "Łączę…" }) : null, wrong,
      el("div", { className: "foot" }, main(status.downloading ? "Pobieram…" : wrong ? "Wznów pobieranie" : "Pobierz", () => invoke("go", { step: "download" }), status.downloading))],
    WIN ? () => [el("h2", { textContent: status.phase === "error" ? "Gwarek się nie uruchomił" : "Wczytuję model" }), wrong ?? el("p", { textContent: "Trwa to kilka sekund i dzieje się tylko przy starcie programu." }),
      el("div", { className: "foot" }, status.phase === "error" ? main("Spróbuj ponownie", () => invoke("go", { step: "retry" })) : main("Chwila…", null, true))]
    : () => [el("h2", { textContent: "GNOME zapyta o dwie rzeczy" }),
      el("p", {}, el("b", { textContent: "Zdalny pulpit" }), ", żeby Gwarek mógł wkleić tekst w miejscu kursora. Włącz tam „Zdalne sterowanie” i kliknij „Udostępnij”. Bez tej zgody tekst trafi tylko do schowka."),
      el("p", {}, el("b", { textContent: "Skrót klawiszowy" }), ", żeby wiedział, kiedy słuchać."),
      el("p", { className: "soft", textContent: "Gwarek nie ogląda ani nie nagrywa ekranu." }), wrong,
      el("div", { className: "foot" }, status.phase === "consent" ? main("Pokaż pytania", () => invoke("go", { step: "consent" }))
        : status.phase === "error" ? main("Spróbuj ponownie", () => invoke("go", { step: "retry" })) : main("Czekam na zgody…", null, true))],
    () => [el("h2", { textContent: "Powiedz coś" }), el("p", { textContent: "Jeśli pasek się porusza, mikrofon działa. Nic nie jest nagrywane." }), micSelect(() => meter(true)), bar(),
      el("div", { className: "foot" }, main("Dalej", move(3)))],
    () => [el("h2", { textContent: "Przytrzymaj skrót i powiedz zdanie" }), el("p", {}, keycaps(status.keys)),
      el("textarea", { placeholder: "Kliknij tutaj, a potem mów. Tekst pojawi się po puszczeniu klawiszy.", ariaLabel: "Pole próbne" }),
      el("div", { className: "foot" }, el("button", { className: "btn", textContent: "Wstecz", onclick: move(2) }), main("Zacznij używać", async () => { if (await save((s) => { s.welcomed = true; })) { page = "start"; draw(); } }))],
  ];
  app.replaceChildren(el("div", { className: "first" },
    el("aside", {}, raw(birdSvg(92)), el("h1", { textContent: "Mów, a\u00a0Gwarek zapisze" }), el("ol", {}, ...STEPS.map((name, i) => el("li", { attrs: { "aria-current": i === at ? "step" : null } }, el("span", {}, i < at ? raw(icon("check")) : String(i + 1)), name)))),
    el("section", {}, ...views[at]().filter(Boolean))));
  if (at === 2) meter(true);
  if (at === 3) $("textarea").focus();
}

// ---------- zdarzenia ----------

const level = (v) => document.querySelectorAll(".meter i").forEach((i) => { i.style.transform = `translateX(${v * 100 - 100}%)`; });
document.documentElement.classList.toggle("win", WIN);
document.onselectionchange = markSelection;
document.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.key === "f" && $("#search")) { e.preventDefault(); $("#search").focus(); $("#search").select(); }
});
// Menu przeglądarki („Wczytaj ponownie”) nie pasuje do programu; w polach zostaje, bo ma „Wklej”.
document.oncontextmenu = (e) => { if (!e.target.closest("input, textarea")) e.preventDefault(); };
window.onfocus = () => { if (!$("#feed")?.contains(getSelection().anchorNode)) load(); };

await listen("status", async (e) => {
  const before = JSON.stringify([inFirst(), firstStep(), status.phase, status.downloading, status.error]);
  status = e.payload;
  settings = await invoke("settings_get"); // odrzucony skrót wraca do poprzedniego
  if (before !== JSON.stringify([inFirst(), firstStep(), status.phase, status.downloading, status.error]) && (inFirst() || $(".first"))) return draw();
  if (toast.textContent.startsWith("Potwierdź skrót")) toast.hidden = true;
  drawStatus();
  $("#keys")?.replaceChildren(keycaps(status.keys));
});
await listen("settings", async () => { settings = await invoke("settings_get"); if ($("#center")) $("#center").disabled = !settings.pill; });
await listen("update", (e) => { update = e.payload; drawUpdate(); });
await listen("download", ({ payload: [have, all] }) => {
  const fill = $(".prog i"), text = $("#bytes");
  if (!fill) return;
  fill.style.width = `${(have / all) * 100}%`;
  text.textContent = have < all ? `${Math.round(have / 1e6)} z ${Math.round(all / 1e6)} MB` : "Sprawdzam i rozpakowuję, zwykle około minuty…";
});
await listen("history", () => load());
await listen("page", (e) => { page = e.payload; if (!inFirst()) draw(); });
await listen("meter", (e) => level(e.payload));
await listen("meter_end", () => { metering = false; level(0); if (inFirst() && firstStep() === 2) return meter(true); if ($("#test")) $("#test").textContent = "Sprawdź"; });

page = PAGES[location.hash.slice(1)] ? location.hash.slice(1) : "start";
[settings, status, update] = await Promise.all([invoke("settings_get"), invoke("status"), invoke("update_status")]);
applyTheme();
draw();
await load();
