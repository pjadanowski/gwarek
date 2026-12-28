// Kształt ptaka przeniesiony z Myny (github.com/swole/myna), licencja MIT,
// Copyright (c) 2026 Myna contributors. Zob. NOTICE.md. Barwy prawdziwego gwarka są nasze.
const INK = "#0F1C1B", BODY = "#1F5F59", BEAK = "#FF9A2E", BEAK_DEEP = "#E0700A", YELLOW = "#FFC93C", LEGS = "#F2A900", MOUTH = "#8C2413";
const TAIL = "M18 60 L2 70 Q6 76 20 74 Z", PATCH = "M55 36 Q66 27 76 36 Q80 46 72 51 Q58 50 55 36 Z";
// Wnętrze, dolna i górna część; `o` to rozwarcie 0..1.
const beakPaths = (o) => [`M76 44 L92 ${46 - 7 * o} L88 ${49 + 13 * o} L76 51 Z`, `M76 ${48 + 2 * o} L${96 - 3 * o} ${49 + 17 * o} Q${86 - 2 * o} ${54 + 15 * o} 76 ${53 + 2 * o} Z`, `M76 40 Q92 ${40 - 7 * o} 100 ${47.5 - 11 * o} L76 ${48 - o} Z`];

/** Rysuje ptaka w kwadracie. beak, blink, wing: 0..1, look: -1..1. */
export function drawBird(c, x, y, size, { beak = 0, blink = 0, look = 0, wing = 0 } = {}) {
  const fill = (color, path) => { c.fillStyle = color; c.fill(path); };
  const ell = (cx, cy, rx, ry) => { const p = new Path2D(); p.ellipse(cx, cy, rx, Math.max(0, ry), 0, 0, 7); return p; };
  c.save();
  c.translate(x, y);
  c.scale(size / 104, size / 104);
  c.lineCap = "round";
  fill(INK, new Path2D(TAIL));
  c.strokeStyle = LEGS;
  c.lineWidth = 3.4;
  c.stroke(new Path2D("M42 84 V95 L47 96 M58 84 V95 L63 96"));
  const body = ell(50, 52, 36, 36);
  fill(BODY, body);
  c.save();
  c.clip(body);
  fill(INK, ell(53, 20, 49, 38));
  c.restore();
  c.save();
  c.translate(34, 66);
  c.rotate(((-24 - 30 * wing) * Math.PI) / 180);
  const feather = new Path2D();
  feather.roundRect(-10, -5, 20, 10, 5);
  fill("#fff", feather);
  c.restore();
  fill(YELLOW, new Path2D(PATCH));
  if (blink < 0.9) {
    fill("#fff", ell(64, 38, 5.6, 5.6 * (1 - blink)));
    fill(INK, ell(65.5 + 1.6 * look, 38.3, 3.4, 3.4 * (1 - blink)));
    fill("#fff", ell(66.7 + 1.6 * look, 36.5, 1.1, 1.1 * (1 - blink)));
  } else {
    c.strokeStyle = INK;
    c.lineWidth = 2.6;
    c.stroke(new Path2D("M59 39 H69"));
  }
  const [mouth, low, up] = beakPaths(Math.min(1, Math.max(0, beak)));
  if (beak > 0.05) fill(MOUTH, new Path2D(mouth));
  fill(BEAK_DEEP, new Path2D(low));
  fill(BEAK, new Path2D(up));
  c.restore();
}

let made = 0;
/** Ten sam ptak jako SVG do okna. `.ink` rozjaśnia się na ciemnym tle, a `.eye` mruga. */
export function birdSvg(size) {
  const id = `bird${made++}`, [, low, up] = beakPaths(0);
  return `<svg class="bird" width="${size}" height="${size}" viewBox="0 0 104 100" aria-hidden="true"><clipPath id="${id}"><circle cx="50" cy="52" r="36"/></clipPath>
    <path class="ink" d="${TAIL}"/><path d="M42 84V95L47 96M58 84V95L63 96" stroke="${LEGS}" stroke-width="3.4" fill="none" stroke-linecap="round"/>
    <circle cx="50" cy="52" r="36" fill="${BODY}"/><g clip-path="url(#${id})"><ellipse class="ink" cx="53" cy="20" rx="49" ry="38"/></g>
    <rect x="24" y="61" width="20" height="10" rx="5" fill="#fff" transform="rotate(-24 34 66)"/><path d="${PATCH}" fill="${YELLOW}"/>
    <g class="eye"><circle cx="64" cy="38" r="5.6" fill="#fff"/><circle cx="65.5" cy="38.3" r="3.4" fill="${INK}"/><circle cx="66.7" cy="36.5" r="1.1" fill="#fff"/></g>
    <path d="${low}" fill="${BEAK_DEEP}"/><path d="${up}" fill="${BEAK}"/></svg>`;
}
