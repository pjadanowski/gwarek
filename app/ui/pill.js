// Pigułka. Układ, wymiary i animacje wzorowane na Mynie (MIT, zob. NOTICE.md).
import { drawBird } from "./bird.js";

const H = 46, HEAD = 38, SHADOW = 18, LEAD = 8 + HEAD + 12, PAD = 16;
const BARS = 9, BAR_W = 3.5, BAR_GAP = 3, BARS_W = BARS * BAR_W + (BARS - 1) * BAR_GAP;
const DOTS_W = 31, IDLE_W = 54, IDLE_H = 10;
const HOLD = { done: 2, info: 3, error: 4.5, cancelled: 0.9 };
const LIVE = ["listening", "handsfree"];
const FONT = 'Figtree, "Ubuntu Sans", "Segoe UI", system-ui, sans-serif';
const F = { label: `600 14px ${FONT}`, soft: `400 13px ${FONT}`, small: `600 12px ${FONT}`, key: `700 11px ${FONT}` };
// Barwa całej pigułki mówi, co się dzieje: widać ją kątem oka.
const DARK = [18, 33, 31], LIVE_BG = [255, 190, 77], DONE_BG = [14, 112, 80], ERROR_BG = [176, 52, 43];
const TEXT = "#F0F6F4", TEXT2 = "rgba(240,246,244,.72)", INK = "#1B1206", ACCENT = "#FF9A2E", ALSO = "  jest też w schowku";

const canvas = document.getElementById("pill");
const c = canvas.getContext("2d");
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const tauri = window.__TAURI__;
const send = (cmd, args) => tauri?.core.invoke(cmd, args).catch(console.error);

let state = "loading", label = "Uruchamiam", keys = `${navigator.userAgent.includes("Windows") ? "Win" : "Super"}+Alt+Spacja`;
let w = IDLE_W, h = IDLE_H, opacity = 0, collapse = 0, check = 0, phase = 0, blink = 0, blinkT = -1;
let level = 0, smooth = 0, beak = 0, levels = Array(BARS).fill(0), bars = Array(BARS).fill(0), lastPush = 0;
let bg = [...DARK], setup = false, moved = 0;
let since = 0, holdUntil = 0, hovered = false, overStop = false, last = 0, running = false, sentRegion = "";
let anchor = null, grab = null, dragged = false, asked = false; // środek pigułki w oknie i przesuwanie jej myszą

const width = (text, font) => { c.font = font; return c.measureText(text).width; };
const keyList = () => keys.split("+").map((k) => k.trim()).filter(Boolean);
const elapsed = () => Math.floor((performance.now() - since) / 1000);
const clock = () => `${Math.floor(elapsed() / 60)}:${String(elapsed() % 60).padStart(2, "0")}`;

function elide(text, max) {
  if (width(text, F.label) <= max) return text;
  let end = text.length;
  while (end > 1 && width(text.slice(0, end).trimEnd() + "…", F.label) > max) end--;
  return text.slice(0, end).trimEnd() + "…";
}

function target() {
  if (state === "idle") {
    if (!hovered) return [IDLE_W, IDLE_H];
    if (setup) return [LEAD + width("Dokończ ustawianie Gwarka", F.label) + PAD + 4, H];
    const k = keyList().reduce((s, x) => s + width(x, F.key) + 18, 0);
    return [LEAD + width("Kliknij i mów", F.label) + width("  albo przytrzymaj  ", F.soft) + k + PAD - 4, H];
  }
  if (state === "listening") return [LEAD + BARS_W + PAD, H];
  if (state === "handsfree") return [LEAD + BARS_W + 10 + width("0:00", F.small) + 12 + 30 + 8, H];
  if (state === "working" || state === "loading") return [LEAD + DOTS_W + 12 + width(label, F.label) + PAD + 4, H];
  const also = state === "done" ? width(ALSO, F.soft) : 0;
  return [LEAD + Math.min(440 - also, width(label, F.label)) + also + PAD + 6, H];
}

const tone = () => (LIVE.includes(state) ? LIVE_BG : state === "done" ? DONE_BG : state === "error" ? ERROR_BG : DARK);

export function show(event) {
  if (event.state === "level") { level = event.value; return; }
  if (event.state !== "changed") setup = event.state === "setup";
  if (setup) { state = "idle"; since = holdUntil = 0; return wake(); }
  if (event.state === "changed") { keys = event.keys; return wake(); }
  if (event.state === "ready") {
    keys = event.keys || keys;
    label = `Gotowe: ${event.mic}`;
    state = "info";
  } else {
    state = event.state;
    label = (event.text ?? event.label ?? "").replace(/\s+/g, " ").trim();
    if (state === "working") label = "Piszę";
    if (state === "cancelled") label = "Anulowane";
  }
  if (LIVE.includes(state)) {
    // Przejście z trzymania na tryb bez trzymania to wciąż to samo nagranie.
    if (!since) { since = performance.now(); levels.fill(0); bars.fill(0); level = smooth = beak = 0; }
  } else since = 0;
  check = 0;
  overStop = false;
  holdUntil = HOLD[state] ? performance.now() + HOLD[state] * 1000 : 0;
  wake();
}

function wake() {
  if (!running) { running = true; last = performance.now(); requestAnimationFrame(tick); }
}

const ease = (from, to, dt, tau) => {
  if (calm.matches || Math.abs(to - from) < 0.3 * (tau < 0.05 ? 1 : 0.01)) return to;
  return from + (to - from) * (1 - Math.exp(-dt / tau));
};

function tick(now) {
  // Klatka ma czas swojego początku, a ten bywa wcześniejszy niż obudzenie. Ujemny krok kurczyłby
  // pigułkę zamiast ją powiększać, a przy ujemnej wysokości rysowanie kończy się błędem.
  const dt = Math.max(0, Math.min(0.05, (now - last) / 1000));
  last = Math.max(last, now);
  phase += dt;
  if (holdUntil && now > holdUntil && !hovered) { holdUntil = 0; state = "idle"; }
  // Zniknięcie myszy bywa niezauważone, gdy okno w tej samej chwili zmienia kształt.
  if (hovered && state === "idle" && now - moved > 4000) hovered = false;
  const [tw, th] = target();
  w = ease(w, tw, dt, 0.045);
  h = ease(h, th, dt, 0.045);
  opacity = Math.min(1, opacity + dt / 0.12);
  collapse = ease(collapse, state === "working" ? 1 : 0, dt, 0.06);
  if (state === "done") check = calm.matches ? 1 : Math.min(1, check + dt / 0.25);
  if (LIVE.includes(state)) {
    smooth = level > smooth ? level : smooth * 0.88 + level * 0.12;
    // Dziób zamyka się szybciej niż opadają słupki, więc rusza się w rytm sylab.
    beak += (Math.min(1, Math.max(0, level - 0.12) * 1.7) - beak) * Math.min(1, dt / 0.045);
    if (now - lastPush > 50) { levels.push(smooth); levels.shift(); lastPush = now; }
    for (let i = 0; i < BARS; i++) {
      // Najnowszy poziom jest w środku, starsze rozchodzą się łagodnie na boki.
      const j = Math.abs(i - (BARS - 1) / 2);
      bars[i] += (Math.sqrt(levels[Math.max(0, BARS - 1 - Math.round(j))]) * (1 - (j / BARS) * 0.7) - bars[i]) * Math.min(1, dt / 0.05);
    }
  }
  const to = tone();
  bg = bg.map((v, i) => (calm.matches || Math.abs(to[i] - v) < 1 ? to[i] : v + (to[i] - v) * (1 - Math.exp(-dt / 0.06))));
  if (!calm.matches && blinkT < 0 && Math.random() < dt * 0.35) blinkT = 0;
  if (blinkT >= 0) {
    blinkT += dt;
    blink = Math.sin(Math.min(1, blinkT / 0.16) * Math.PI);
    if (blinkT > 0.16) { blinkT = -1; blink = 0; }
  }
  // Błąd w jednej klatce nie może na zawsze zatrzymać pigułki.
  try { paint(); region(); } catch (e) { console.error(e); }
  // Spoczywający pasek nie potrzebuje klatek.
  if (state === "idle" && !hovered && w === tw && h === th && opacity === 1 && bg.every((v, i) => v === to[i])) { blinkT = -1; blink = 0; running = false; return; }
  requestAnimationFrame(tick);
}

/** Pigułka rośnie od swojego środka, ale nie wychodzi poza okno, czyli i poza ekran. */
const inside = (v, size, all) => Math.max(SHADOW, Math.min(all - SHADOW - size, v - size / 2));
function box() {
  const [x, y] = anchor ?? [innerWidth / 2, innerHeight - SHADOW - IDLE_H / 2];
  return { x: inside(x, w, innerWidth), y: inside(y, h, innerHeight) };
}

/** Mysz łapie tylko sama pigułka i tylko wtedy, gdy jest w co kliknąć. Nagranie zawsze da się zatrzymać. */
function region() {
  const b = box(), active = state === "idle" || LIVE.includes(state);
  const extra = state === "idle" && !hovered ? 8 : 0;
  // W trakcie przesuwania kursor może wyprzedzić pigułkę i nie wolno go zgubić.
  const r = dragged ? { x: -5000, y: -5000, w: 10000, h: 10000 } : active
    ? { x: Math.floor(b.x - extra), y: Math.floor(b.y - extra), w: Math.ceil(w + 2 * extra), h: Math.ceil(h + 2 * extra) }
    : { x: 0, y: 0, w: 0, h: 0 };
  const key = `${r.x},${r.y},${r.w},${r.h}`;
  if (key !== sentRegion) { sentRegion = key; send("set_region", { region: r }); }
  if (!active && !dragged) hovered = false;
}

function capsule(x, y, cw, ch, r, color) {
  c.beginPath();
  c.roundRect(x, y, cw, ch, r);
  c.fillStyle = color;
  c.fill();
}

function text(s, x, cy, font, color, align = "left") {
  c.font = font;
  c.fillStyle = color;
  c.textAlign = align;
  c.textBaseline = "middle";
  c.fillText(s, x, cy + 1);
}

function paint() {
  const dpr = devicePixelRatio || 1;
  if (canvas.width !== Math.round(innerWidth * dpr) || canvas.height !== Math.round(innerHeight * dpr)) {
    canvas.width = Math.round(innerWidth * dpr);
    canvas.height = Math.round(innerHeight * dpr);
  }
  c.setTransform(dpr, 0, 0, dpr, 0, 0);
  c.clearRect(0, 0, innerWidth, innerHeight);
  c.globalAlpha = opacity;
  const { x, y } = box(), cy = y + h / 2;
  c.save();
  c.shadowColor = "rgba(0,0,0,.28)";
  c.shadowBlur = (h > 24 ? 14 : 6) * dpr;
  c.shadowOffsetY = 3.5 * dpr;
  capsule(x, y, w, h, h / 2, `rgb(${bg.map(Math.round)})`);
  c.restore();
  c.beginPath();
  c.roundRect(x + 0.5, y + 0.5, w - 1, h - 1, (h - 1) / 2);
  c.strokeStyle = "rgba(255,255,255,.12)";
  c.lineWidth = 1;
  c.stroke();
  c.save();
  c.beginPath();
  c.roundRect(x, y, w, h, h / 2);
  c.clip();
  if (state === "idle") idle(x, cy);
  else content(x, cy);
  c.restore();
}

function bird(x, cy, pose) {
  const r = Math.min(17, h / 2 - 6);
  if (r <= 0) return;
  // Jasny krążek: na ciemnym tle ginie czarna głowa, na bursztynowym pomarańczowy dziób.
  const live = LIVE.includes(state);
  c.fillStyle = live ? "#FFF6E3" : "#DCE9E6";
  c.beginPath(); c.arc(x + 23, cy, live ? r + 1.5 : r, 0, 7); c.fill();
  const size = r * (live ? 1.95 : 1.75);
  drawBird(c, x + 23 - size / 2, cy - size / 2, size, { blink, ...pose });
}

function idle(x, cy) {
  const k = Math.max(0, Math.min(1, (h - IDLE_H) / (H - IDLE_H)));
  if (k < 0.35) {
    c.fillStyle = `rgba(255,255,255,${0.43 * (1 - k / 0.35)})`;
    for (let i = -2; i <= 2; i++) { c.beginPath(); c.arc(x + w / 2 + i * 7, cy, 1.4, 0, 7); c.fill(); }
    return;
  }
  c.globalAlpha = opacity * Math.min(1, (k - 0.35) / 0.5);
  bird(x, cy, { look: 0.4 });
  let tx = x + LEAD;
  if (setup) return text("Dokończ ustawianie Gwarka", tx, cy, F.label, TEXT);
  text("Kliknij i mów", tx, cy, F.label, TEXT);
  tx += width("Kliknij i mów", F.label);
  text("  albo przytrzymaj  ", tx, cy, F.soft, TEXT2);
  tx += width("  albo przytrzymaj  ", F.soft);
  for (const key of keyList()) {
    const kw = width(key, F.key) + 14;
    capsule(tx, cy - 9.5, kw, 21, 6, "rgba(255,255,255,.12)");
    capsule(tx, cy - 11, kw, 21, 6, "rgba(255,255,255,.09)");
    text(key, tx + kw / 2, cy - 0.5, F.key, TEXT, "center");
    tx += kw + 4;
  }
}

function content(x, cy) {
  const tx = x + LEAD;
  if (state === "working" || state === "loading") {
    bird(x, cy, { look: Math.sin(phase * 1.7) * 0.8, wing: calm.matches ? 0 : Math.max(0, Math.sin(phase * 11)) * 0.6 });
    for (let i = 0; i < 3; i++) {
      const k = Math.max(0, Math.sin(phase * 7 - i * 0.9));
      c.fillStyle = `rgba(255,154,46,${0.45 + 0.55 * k})`;
      c.beginPath();
      c.arc(tx + 3.5 + i * 12, cy - 4 * k, 3.5, 0, 7);
      c.fill();
    }
    text(label + "…", tx + DOTS_W + 12, cy, F.label, TEXT2);
    return;
  }
  if (LIVE.includes(state)) {
    bird(x, cy, { beak });
    for (let i = 0; i < BARS; i++) {
      const bh = 4 + 20 * bars[i];
      capsule(tx + i * (BAR_W + BAR_GAP), cy - bh / 2, BAR_W, bh, BAR_W / 2, INK);
    }
    if (state === "handsfree") {
      text(clock(), tx + BARS_W + 10, cy, F.small, INK);
      const sx = x + w - 8 - 15;
      c.fillStyle = overStop ? "rgba(27,18,6,.24)" : "rgba(27,18,6,.13)";
      c.beginPath();
      c.arc(sx, cy, 15, 0, 7);
      c.fill();
      capsule(sx - 5, cy - 5, 10, 10, 3, INK);
    }
    return;
  }
  const r = (HEAD - 6) / 2, hx = x + 9 + r;
  c.lineCap = c.lineJoin = "round";
  c.strokeStyle = "#fff";
  c.lineWidth = 2.6;
  if (state === "done") {
    const len = 5.9 + 12.3;
    c.setLineDash([len * check, 99]);
    c.beginPath(); c.moveTo(hx - 6, cy + 0.5); c.lineTo(hx - 1.8, cy + 4.6); c.lineTo(hx + 6.5, cy - 4.5);
    if (check > 0) c.stroke();
    c.setLineDash([]);
  } else if (state === "error") {
    c.beginPath(); c.moveTo(hx, cy - r + 7); c.lineTo(hx, cy + 2); c.stroke();
    c.beginPath(); c.arc(hx, cy + r - 7.5, 1.3, 0, 7); c.fillStyle = "#fff"; c.fill();
  } else bird(x, cy, state === "cancelled" ? { blink: 1 } : { look: 0.3 });
  const also = state === "done" ? width(ALSO, F.soft) : 0;
  const shown = elide(label, Math.max(20, w - LEAD - PAD + 4 - also));
  text(shown, tx, cy, F.label, state === "cancelled" ? TEXT2 : TEXT);
  if (also) { const end = tx + width(shown, F.label); text(ALSO, end, cy, F.soft, "rgba(255,255,255,.82)"); }
}

canvas.addEventListener("mouseleave", () => { hovered = overStop = false; wake(); });
canvas.addEventListener("mousemove", (e) => {
  // Zaraz po przesuwaniu przychodzą jeszcze ruchy spoza pigułki.
  const b = box();
  hovered = dragged || (e.clientX >= b.x - 9 && e.clientX <= b.x + w + 9 && e.clientY >= b.y - 9 && e.clientY <= b.y + h + 9);
  moved = performance.now();
  overStop = LIVE.includes(state);
  canvas.style.cursor = dragged ? "grabbing" : state === "idle" || overStop ? "pointer" : "default";
  wake();
});
canvas.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  grab = [e.screenX, e.screenY];
  dragged = false;
  canvas.setPointerCapture(e.pointerId);
  send("pill_drag", { step: "start" }); // zapamiętuje, za które miejsce trzyma kursor
});
canvas.addEventListener("pointermove", (e) => {
  if (!grab) return;
  if (!dragged) {
    // Drżąca ręka przy kliknięciu to jeszcze nie przesuwanie.
    if (Math.hypot(e.screenX - grab[0], e.screenY - grab[1]) < 6) return;
    dragged = true;
    region();
  }
  if (asked) return;
  asked = true;
  requestAnimationFrame(() => { asked = false; if (grab) send("pill_drag", { step: "move" }); });
});
function drop() {
  if (grab && dragged) {
    send("pill_drag", { step: "end" });
    // Kliknięcie przychodzi zaraz po puszczeniu przycisku i nie ma wtedy włączyć nagrywania.
    setTimeout(() => { dragged = hovered = false; canvas.style.cursor = ""; wake(); region(); }, 50);
  }
  grab = null;
}
canvas.addEventListener("pointerup", drop);
canvas.addEventListener("pointercancel", drop);
canvas.addEventListener("click", () => { if (dragged) return; if (state === "idle" || LIVE.includes(state)) send("toggle"); });
canvas.addEventListener("contextmenu", (e) => { e.preventDefault(); send(LIVE.includes(state) ? "cancel" : "show_main"); });

Promise.all([400, 600, 700].map((n) => document.fonts.load(`${n} 14px Figtree`, "aż"))).catch(() => {}).then(async () => {
  await tauri?.event.listen("ui", (e) => show(e.payload));
  await tauri?.event.listen("anchor", (e) => { anchor = e.payload; wake(); });
  // Windows: pod przezroczystym oknem przeglądarka nie widzi, że kursor już zjechał.
  await tauri?.event.listen("leave", () => { if (dragged) return; hovered = overStop = false; wake(); });
  wake();
  send("pill_ready");
});
