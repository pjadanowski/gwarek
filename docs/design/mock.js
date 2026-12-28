// Klikalna makieta. Dane są przykładowe; nic nie nagrywa i niczego nie zapisuje poza adresem strony.
const $ = (s, r = document) => r.querySelector(s);
const esc = (s) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const P = {
  home: '<path d="M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z"/>',
  book: '<path d="M5 4h13a1 1 0 0 1 1 1v15H6.500a2 2 0 0 1 0-4H19M5 4v14"/>',
  pen: '<path d="M4 20l1-4L16 5l3 3L8 19zM14 7l3 3"/>',
  sliders: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  search: '<circle cx="11" cy="11" r="6"/><path d="M20 20l-4.500-4.500"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  check: '<path d="M5 12.500l4.500 4.500L19 7.500"/>', x: '<path d="M6 6l12 12M18 6L6 18"/>', bang: '<path d="M12 5v8M12 18v.1"/>',
  text: '<path d="M4 6h16M4 12h16M4 18h9"/>', speed: '<path d="M4 18a9 9 0 1 1 16 0M12 15l4-5"/>', bolt: '<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>', clock: '<circle cx="12" cy="12" r="8"/><path d="M12 7.500V12l3 2"/>',
};
const icon = (n) => `<svg class="i" viewBox="0 0 24 24" aria-hidden="true">${P[n]}</svg>`;
// Kształt ptaka z Myny (MIT, zob. NOTICE.md); kolory prawdziwego gwarka: czarny z połyskiem, pomarańczowy dziób, żółte płaty.
let uid = 0;
const bird = (size, { open = 0, shut = false } = {}) => {
  const id = "b" + uid++;
  return `<svg class="bird" width="${size}" height="${size}" viewBox="0 0 104 100" aria-hidden="true"><clipPath id="${id}"><ellipse cx="50" cy="52" rx="36" ry="36"/></clipPath>
  <path class="ink" d="M18 60L2 70Q6 76 20 74Z"/><path d="M42 84V95L47 96M58 84V95L63 96" stroke="#F2A900" stroke-width="3.400" fill="none" stroke-linecap="round"/>
  <ellipse cx="50" cy="52" rx="36" ry="36" fill="#1F5F59"/><g clip-path="url(#${id})"><ellipse class="ink" cx="53" cy="20" rx="49" ry="38"/></g>
  <rect x="24" y="61" width="20" height="10" rx="5" fill="#fff" transform="rotate(-24 34 66)"/>
  <path d="M55 36Q66 27 76 36Q80 46 72 51Q58 50 55 36Z" fill="#FFC93C"/>
  ${shut ? '<path d="M59 39H69" stroke="#0F1C1B" stroke-width="2.600" stroke-linecap="round"/>' : '<circle cx="64" cy="38" r="5.600" fill="#fff"/><circle cx="65.500" cy="38.300" r="3.400" fill="#0F1C1B"/><circle cx="66.700" cy="36.500" r="1.100" fill="#fff"/>'}
  <path d="M76 48L96 ${49 + 9 * open}Q86 ${54 + 9 * open} 76 53Z" fill="#E0700A"/><path d="M76 40Q92 40 100 ${47.5 - 2 * open}L76 48Z" fill="#FF9A2E"/></svg>`;
};

const KEYS = ["Super", "Alt", "Spacja"].map((k) => `<kbd>${k}</kbd>`).join("");
const [dir, theme, scene, page] = location.hash.slice(1).split("/");
const S = { dir: dir || "a", theme: theme || "light", scene: scene || "app", page: page || "start", step: 0, prog: 38, update: true, toast: null, q: "",
  notice: true, version: "0.1.0", rules: { fill: true, rep: true, cmd: true, dot: false },
  words: [["profi linker", "Profilinker"], ["tałri", "Tauri"], ["gołnome", "GNOME"], ["pe er", "PR"]],
  log: [
    { d: "Dzisiaj", t: "16:42", s: 7, x: "Hej, szybka sprawa: demo przenieśliśmy na piątek na piętnastą, więc mamy dodatkowy dzień na poprawki." },
    { d: "Dzisiaj", t: "15:10", s: 9, x: "Napisz funkcję w Pythonie, która bierze listę dat i zwraca najdłuższy ciąg kolejnych dni. Dodaj typy i kilka testów." },
    { d: "Dzisiaj", t: "14:05", s: 4, x: "Jasne, rozumiem. Przełóżmy to na przyszły tydzień." },
    { d: "Dzisiaj", t: "11:32", s: 21, x: "Dzięki za prezentację. Trzy rzeczy na piątek:\n1. Slajd z cennikiem dajmy na początek.\n2. Skróćmy część o historii projektu.\n3. Dodajmy jeden przykład od klienta." },
    { d: "Wczoraj", t: "18:20", s: 5, x: "Kup mleko, chleb i coś na kolację, będę koło dziewiętnastej." },
    { d: "Wczoraj", t: "09:47", s: 8, x: "Sprawdziłem błąd z logowaniem. Sesja wygasa po godzinie, bo serwer ma inną strefę czasową." },
  ] };

const updateBar = () => S.update && S.scene !== "update" && S.version === "0.1.0" ? `<div class="update"><span class="grow"><b>Gwarek 0.2.0 jest gotowy.</b> Szybszy start i poprawki wklejania.</span><button class="btn main" data-do="install">Zaktualizuj</button><button class="icon" data-do="hideUpdate" aria-label="Ukryj">${icon("x")}</button></div>` : "";
function entries(list) {
  if (!list.length) return S.q ? `<div class="empty"><b>Nic nie znaleziono</b>Spróbuj krótszego słowa.</div>` : `<div class="empty"><b>Tu pojawią się Twoje teksty</b>Przytrzymaj <span class="keys">${KEYS}</span> i powiedz coś.</div>`;
  const days = [...new Set(list.map((e) => e.d))];
  return days.map((d) => `<h3 class="day">${d}</h3><div class="list">${list.filter((e) => e.d === d).map((e) => `<article class="entry"><time>${e.t}</time><div><p>${esc(e.x)}</p></div><div class="row"><button class="icon" data-do="copy" data-i="${S.log.indexOf(e)}" aria-label="Kopiuj" title="Kopiuj">${icon("copy")}</button><button class="icon" data-do="del" data-i="${S.log.indexOf(e)}" aria-label="Usuń" title="Usuń">${icon("trash")}</button></div></article>`).join("")}</div>`).join("");
}
const found = (l) => l.filter((e) => e.x.toLowerCase().includes(S.q.toLowerCase()));
const search = `<label class="search">${icon("search")}<input class="field" id="q" type="search" placeholder="Szukaj w tekstach" aria-label="Szukaj w tekstach"></label>`;
const feed = () => entries(found(S.dir === "b" && !S.q ? S.log.slice(1) : S.log));

const pages = {
  start: () => S.dir === "a" ? `<div class="page">${updateBar()}
    <div class="hello"><div class="grow"><h1>Dobry wieczór</h1><p>Przytrzymaj <span class="keys">${KEYS}</span> i mów. Tekst wpisze się tam, gdzie masz kursor.</p></div>${bird(92)}</div>
    <dl class="stats num"><div><dt>${icon("text")}W tym tygodniu</dt><dd>1992 słowa</dd></div><div><dt>${icon("speed")}Tempo mówienia</dt><dd>132 na min</dd></div><div title="Wobec pisania 40 słów na minutę"><dt>${icon("clock")}Mniej pisania o</dt><dd>35 min</dd></div><div title="Od puszczenia klawiszy do gotowego tekstu"><dt>${icon("bolt")}Czekanie na tekst</dt><dd>0,16 s</dd></div></dl>
    <div class="recent"><h2>Ostatnie teksty</h2>${search}</div><div id="feed">${feed()}</div></div>`
  : `${S.log[0] ? `<section class="last"><div class="cols"><div><p class="soft">Ostatnio powiedziane, ${S.log[0].d.toLowerCase()} o ${S.log[0].t}</p><blockquote>${esc(S.log[0].x)}</blockquote><div class="row"><button class="btn" data-do="copy" data-i="0">${icon("copy")}Kopiuj</button><button class="btn bare" data-do="go" data-page="slownik">Popraw słowo</button></div></div>${bird(128)}</div></section>` : ""}
    <div class="page">${updateBar()}<p class="sum num">W tym tygodniu <b>1992 słowa</b> w tempie <b>132 na minutę</b>. To o <b>35 minut</b> mniej pisania. Na tekst czekasz średnio <b>0,16 s</b>.</p>${search}<div id="feed">${feed()}</div></div>`,
  slownik: () => `<div class="page"><h1>Słownik</h1><p class="lead">Nazwy i terminy, które Gwarek ma zapisywać po Twojemu. Działa od następnego dyktowania.</p>
    <form class="row" id="add" style="margin:20px 0 14px"><input class="field grow" name="from" placeholder="Gwarek pisze, np. gołnome" aria-label="Gwarek pisze" required><input class="field grow" name="to" placeholder="Ma być, np. GNOME" aria-label="Ma być" required><button class="btn main">Dodaj</button></form>
    <div class="list"><table class="words"><thead><tr><th>Gwarek pisze</th><th>Ma być</th><th></th></tr></thead><tbody>${S.words.map(([a, b], i) => `<tr><td class="soft">${esc(a)}</td><td><b>${esc(b)}</b></td><td><button class="icon" data-do="delWord" data-i="${i}" aria-label="Usuń ${esc(b)}">${icon("trash")}</button></td></tr>`).join("")}</tbody></table>${S.words.length ? "" : `<div class="empty"><b>Słownik jest pusty</b>Dodaj pierwszą nazwę powyżej.</div>`}</div></div>`,
  styl: () => { const r = S.rules, sw = (k, t, d) => `<label class="set"><span class="grow"><b>${t}</b><small>${d}</small></span><input class="sw" type="checkbox" role="switch" data-rule="${k}" ${r[k] ? "checked" : ""}></label>`;
    return `<div class="page"><h1>Styl</h1><p class="lead">Co Gwarek poprawia, zanim wklei tekst. Wszystko dzieje się na tym komputerze.</p>
    <div class="preview"><div><h3>Mówisz</h3><p>yyy cześć, wyślę to to jutro rano nowa linia eee pozdrawiam</p></div><div aria-live="polite"><h3>Gwarek wpisuje</h3><p>${esc(styled())}</p></div></div>
    <div class="list" style="margin-top:18px">${sw("fill", "Usuwaj „yyy” i „eee”", "Dźwięki namysłu znikają z tekstu.")}${sw("rep", "Usuwaj powtórzone słowa", "„to to jutro” zmienia się w „to jutro”.")}${sw("cmd", "Komendy głosowe", "„Nowa linia” i „nowy akapit” łamią tekst.")}${sw("dot", "Bez kropki na końcu", "Dobre do krótkich wiadomości na czacie.")}</div></div>`; },
  ustawienia: () => { const set = (t, d, c, tag = "div") => `<${tag} class="set"><span class="grow"><b>${t}</b>${d ? `<small>${d}</small>` : ""}</span>${c}</${tag}>`, on = '<input class="sw" type="checkbox" role="switch" checked>', off = '<input class="sw" type="checkbox" role="switch">', sel = (l, ...o) => `<select class="field" aria-label="${l}">${o.map((x) => `<option>${x}</option>`).join("")}</select>`;
    return `<div class="page"><h1>Ustawienia</h1>
    <div class="group"><h2>Dyktowanie</h2><div class="list">${set("Skrót", "Przytrzymaj, żeby mówić. Stuknij, żeby nagrywać bez trzymania.", `<span class="keys">${KEYS}</span><button class="btn" data-do="say" data-text="Tu otworzy się okno skrótów GNOME">Zmień</button>`)}${set("Mikrofon", `Powiedz coś, żeby sprawdzić poziom.<span class="meter" aria-hidden="true">${"<i></i>".repeat(16)}</span>`, sel("Mikrofon", "Automatycznie (AKG Ara)", "AKG Ara USB", "Wbudowany"))}${set("Zatrzymaj po ciszy", "Tylko w trybie bez trzymania.", `<output class="num" id="sil">2,0 s</output><input type="range" min="1" max="6" step="0.5" value="2" aria-label="Długość ciszy w sekundach">`)}</div></div>
    <div class="group"><h2>Program</h2><div class="list">${set("Uruchamiaj po zalogowaniu", "", on, "label")}${set("Motyw", "", sel("Motyw", "Jak w systemie", "Jasny", "Ciemny"))}</div></div>
    <div class="group"><h2>Prywatność</h2><div class="list">${set("Zapisuj historię", "Tylko na tym komputerze. Dźwięku Gwarek nie zapisuje.", on, "label")}${set("Usuwaj stare teksty", "", sel("Usuwaj stare teksty", "Nigdy", "Po 30 dniach", "Po 7 dniach"))}${set("Cała historia", "", `<button class="btn" data-do="clear" style="color:var(--bad)">Usuń wszystko</button>`)}</div></div>
    <div class="group"><h2>Aktualizacje</h2><div class="list">${set(`Gwarek <span class="num">${S.version}</span>`, S.version === "0.1.0" ? "Wersja 0.2.0 jest pobrana i gotowa." : "Masz najnowszą wersję.", S.version === "0.1.0" ? `<button class="btn main" data-do="install">Zaktualizuj</button>` : `<button class="btn" data-do="say" data-text="Masz najnowszą wersję">Sprawdź teraz</button>`)}${set("Sprawdzaj automatycznie", "Nowa wersja pobiera się w tle. Instaluje się dopiero po Twoim kliknięciu.", on, "label")}</div></div></div>`; },
};
function styled() {
  const r = S.rules; let t = "yyy cześć, wyślę to to jutro rano nowa linia eee pozdrawiam";
  if (r.fill) t = t.replace(/\b(yyy|eee) /g, "");
  if (r.rep) t = t.replace("to to", "to");
  if (r.cmd) t = t.replace(/ nowa linia (eee )?(.)/, (_, e, c) => "\n" + (e ? "Eee " + c : c.toUpperCase()));
  return t[0].toUpperCase() + t.slice(1) + (r.dot ? "" : ".");
}

const TABS = [["start", "Start", "home"], ["slownik", "Słownik", "book"], ["styl", "Styl", "pen"], ["ustawienia", "Ustawienia", "sliders"]];
const frame = (body) => `<div class="window"><div class="bar"><span></span><span>Gwarek</span><i>${icon("x")}</i></div>${body}</div>`;
const app = () => frame(`<div class="shell"><div class="side"><div class="logo">${S.dir === "a" ? `<span>${bird(32)}</span>` : bird(36)}<b>Gwarek</b></div><nav class="tabs" aria-label="Gwarek">${TABS.map(([id, t, i]) => `<button class="tab" data-do="go" data-page="${id}" ${S.page === id ? 'aria-current="page"' : ""} title="${t}">${icon(i)}<b>${t}</b></button>`).join("")}</nav><div class="status"><b>Gotowy do słuchania</b>${S.dir === "a" ? "AKG Ara USB" : `<span class="keys">${KEYS}</span>`}</div></div><main>${pages[S.page]()}</main></div>`);

const bars = `<span class="bars">${[5, 2, 7, 1, 4, 6, 3, 8, 2].map((d) => `<i style="animation-delay:-${d * 130}ms"></i>`).join("")}</span>`;
const dots = `<span class="dots">${[0, 1, 2].map((d) => `<i style="animation-delay:${d * 140}ms"></i>`).join("")}</span>`;
const face = (h) => `<span class="face">${h}</span>`;
const PILL = {
  idle: ["Spoczynek", "Cienki pasek. Po najechaniu rozwija się w „Kliknij i mów”.", "", "<i></i><i></i><i></i>"],
  hover: ["Po najechaniu", "Podpowiada skrót.", "", `${face(bird(30))}<span>Kliknij i mów <span class="sub">albo przytrzymaj Super Alt Spacja</span></span>`],
  loading: ["Ładowanie", "Tylko przy starcie programu.", "", `${face(bird(30))}${dots}<span class="sub">Uruchamiam</span>`],
  listening: ["Trzymanie", "Słupki pokazują głos. Puszczenie klawiszy kończy.", "live", `${face(bird(30, { open: 1 }))}${bars}`],
  handsfree: ["Bez trzymania", "Czas i przycisk stop. Kliknięcie gdziekolwiek zatrzymuje.", "live", `${face(bird(30, { open: 1 }))}${bars}<span class="num">0:12</span><span class="stop"></span>`],
  working: ["Pisze", "Zwykle krócej niż ćwierć sekundy.", "", `${face(bird(30))}${dots}<span class="sub">Piszę</span>`],
  done: ["Gotowe", "Nie obiecuje, że tekst trafił do okna, bo Gwarek tego nie wie.", "", `${face(icon("check"))}<span class="t">Demo przenieśliśmy na piątek <span class="sub">· jest też w schowku</span></span>`],
  info: ["Informacja", "Na przykład po zmianie mikrofonu.", "", `${face(bird(30))}<span>Mikrofon: AKG Ara USB</span>`],
  error: ["Błąd", "Mówi, co się stało i co zrobić.", "", `${face(icon("bang"))}<span>Nie słyszę mikrofonu. Sprawdź kabel.</span>`],
  cancelled: ["Anulowane", "Prawy przycisk myszy w trakcie nagrania.", "", `${face(bird(30, { shut: true }))}<span class="sub">Anulowane</span>`],
};
const pill = (s, tag = "span", more = "") => `<${tag} class="pill ${s} ${PILL[s][2]}" ${more}>${PILL[s][3]}</${tag}>`;
const sheet = () => `<div class="sheet"><h1>Pigułka we wszystkich stanach</h1><p class="lead">Na dole ekranu jest działająca: kliknij ją, żeby zacząć i skończyć.</p><ul>${Object.keys(PILL).map((k) => `<li><span>${pill(k)}</span><span><b>${PILL[k][0]}</b><small>${PILL[k][1]}</small></span></li>`).join("")}</ul></div>`;

const STEPS = ["Model mowy", "Zgody systemu", "Mikrofon", "Pierwsze zdanie"];
const steps = [
  () => `<h2>Pobieram model mowy</h2><p>640 MB, tylko raz. Dzięki niemu mowa jest rozpoznawana na Twoim komputerze i działa bez internetu.</p><div class="prog" role="progressbar" aria-valuenow="${S.prog}" aria-valuemin="0" aria-valuemax="100"><i style="width:${S.prog}%"></i></div><p class="soft num" id="pt">${Math.round(6.4 * S.prog)} z 640 MB</p>`,
  () => `<h2>GNOME zapyta o dwie rzeczy</h2><p><b>Skrót klawiszowy</b>, żeby Gwarek wiedział, kiedy słuchać.</p><p><b>Sterowanie klawiaturą</b>, żeby wkleić tekst w miejscu kursora. Bez tej zgody tekst trafi tylko do schowka.</p><p class="soft">Ekran nie jest nagrywany.</p>`,
  () => `<h2>Powiedz coś</h2><p>Jeśli kwadraciki się poruszają, mikrofon działa.</p><select class="field" aria-label="Mikrofon"><option>AKG Ara USB</option><option>Wbudowany</option></select><span class="meter">${"<i></i>".repeat(24)}</span>`,
  () => `<h2>Przytrzymaj skrót i powiedz zdanie</h2><p><span class="keys">${KEYS}</span></p><div class="try soft" contenteditable role="textbox" aria-label="Pole próbne">Tekst pojawi się tutaj.</div>`,
];
const first = () => frame(`<div class="first"><aside>${bird(84)}<h1>Mów, a&nbsp;Gwarek zapisze</h1><ol>${STEPS.map((t, i) => `<li ${i === S.step ? 'aria-current="step"' : ""}><span>${i < S.step ? icon("check") : i + 1}</span>${t}</li>`).join("")}</ol></aside><section>${steps[S.step]()}<div class="foot">${S.step ? '<button class="btn" data-do="step" data-n="-1">Wstecz</button>' : ""}<button class="btn main" data-do="step" data-n="1">${["Dalej", "Pokaż pytania", "Dalej", "Zacznij używać"][S.step]}</button></div></section></div>`);

const update = () => app() + (S.notice ? `<div class="notice" role="alertdialog" aria-label="Aktualizacja"><div class="row"><span class="ic">${bird(36)}</span><div><b>Gwarek 0.2.0 jest gotowy</b><br>Szybszy start i poprawki wklejania. Aktualizacja potrwa kilka sekund.</div></div><div class="acts"><button data-do="later">Później</button><button data-do="install">Zaktualizuj</button></div></div>` : "") + `<div class="traymenu" role="menu" aria-label="Menu ikony na górnym pasku">${S.version === "0.1.0" ? '<button role="menuitem" data-do="install"><b>Zaktualizuj do 0.2.0</b></button><hr>' : ""}<button role="menuitem" data-do="go" data-page="start">Otwórz Gwarka</button><button role="menuitem" data-do="go" data-page="ustawienia">Ustawienia</button><hr><button role="menuitem">Zakończ</button></div>`;

let live = "idle", timer = [];
function setLive(s) { live = s; const el = $("#live"); if (el) el.outerHTML = pill(s, "button", 'id="live" data-do="mic" aria-label="Pigułka: ' + PILL[s][0] + '"'); }
const later = (f, ms) => timer.push(setTimeout(f, ms));

function render(keep) {
  const top = keep ? $("main")?.scrollTop : 0;
  Object.assign(document.documentElement.dataset, { dir: S.dir, theme: S.theme });
  history.replaceState(null, "", `#${S.dir}/${S.theme}/${S.scene}/${S.page}`);
  const pick = (k, o) => `<div>${o.map(([v, t]) => `<button data-set="${k}" data-v="${v}" aria-pressed="${S[k] === v}">${t}</button>`).join("")}</div>`;
  $("#review").innerHTML = pick("dir", [["a", "A: Panel boczny"], ["b", "B: Ostatnie słowo"]]) + pick("scene", [["app", "Panel"], ["pill", "Pigułka"], ["first", "Pierwsze uruchomienie"], ["update", "Aktualizacja"]]) + pick("theme", [["light", "Jasny"], ["dark", "Ciemny"]]);
  $("#scene").innerHTML = { app, pill: sheet, first, update }[S.scene]() + pill(live, "button", 'id="live" data-do="mic" aria-label="Pigułka"') + (S.toast ? `<div id="toast" role="status">${S.toast.t}${S.toast.undo ? '<button data-do="undo">Cofnij</button>' : ""}</div>` : "");
  if ($("#q")) $("#q").value = S.q;
  if (keep && $("main")) $("main").scrollTop = top;
}
let toastTimer;
function toast(t, undo) { S.toast = { t, undo }; clearTimeout(toastTimer); toastTimer = setTimeout(() => { S.toast = null; $("#toast")?.remove(); }, 4000); render(true); }

const act = {
  go: (d) => { S.page = d.page; S.q = ""; render(); },
  copy: (d) => { navigator.clipboard?.writeText(S.log[d.i].x).catch(() => {}); toast("Skopiowano"); },
  del: (d) => { const old = [...S.log]; S.log.splice(d.i, 1); toast("Usunięto tekst", () => { S.log = old; }); },
  clear: () => { const old = S.log; S.log = []; toast("Usunięto całą historię", () => { S.log = old; }); },
  delWord: (d) => { const old = [...S.words]; S.words.splice(d.i, 1); toast("Usunięto ze słownika", () => { S.words = old; }); },
  undo: () => { S.toast?.undo(); S.toast = null; render(true); },
  say: (d) => toast(d.text), hideUpdate: () => { S.update = false; render(true); }, later: () => { S.notice = false; render(true); },
  install: () => { S.notice = false; toast("Aktualizuję i uruchamiam ponownie…"); later(() => { S.version = "0.2.0"; toast("Zaktualizowano do 0.2.0"); }, 1600); },
  step: (d) => { S.step += +d.n; if (S.step > 3) { S.step = 0; S.scene = "app"; S.page = "start"; } render(); },
  mic: () => { timer.forEach(clearTimeout); timer = []; if (PILL[live][2]) { setLive("working"); later(() => setLive("done"), 500); later(() => setLive("idle"), 3000); } else setLive("handsfree"); },
};
document.addEventListener("click", (e) => {
  const b = e.target.closest("[data-set],[data-do]"); if (!b) return;
  if (b.dataset.set) { S[b.dataset.set] = b.dataset.v; if (b.dataset.v === "update") { S.notice = true; S.version = "0.1.0"; } return render(); }
  act[b.dataset.do](b.dataset);
});
document.addEventListener("input", (e) => {
  if (e.target.id === "q") { S.q = e.target.value; $("#feed").innerHTML = feed(); }
  if (e.target.type === "range") $("#sil").textContent = (+e.target.value).toFixed(1).replace(".", ",") + " s";
  if (e.target.dataset.rule) { const k = e.target.dataset.rule; S.rules[k] = e.target.checked; render(true); $(`[data-rule=${k}]`).focus(); }
});
document.addEventListener("submit", (e) => { e.preventDefault(); const f = new FormData(e.target); S.words.unshift([f.get("from"), f.get("to")]); render(true); $("#add input").focus(); });
document.addEventListener("contextmenu", (e) => { if (e.target.closest("#live") && PILL[live][2]) { e.preventDefault(); setLive("cancelled"); later(() => setLive("idle"), 900); } });
setInterval(() => {
  const n = 4 + Math.random() * 9;
  document.querySelectorAll(".meter").forEach((m) => [...m.children].forEach((x, i) => x.classList.toggle("on", i < n)));
  const bar = $(".prog i"); if (bar && S.prog < 100) { S.prog = Math.min(100, S.prog + 0.5); bar.style.width = S.prog + "%"; $("#pt").textContent = `${Math.round(6.4 * S.prog)} z 640 MB`; }
}, 160);
render();
