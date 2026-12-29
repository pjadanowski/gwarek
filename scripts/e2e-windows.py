"""Prawdziwe dyktowanie w Windowsie: instalator, pierwsze uruchomienie, skrót, mysz, pigułka, aktualizacja.

Potrzebuje wirtualnego kabla audio (VB-CABLE) jako jedynego mikrofonu, dlatego działa na serwerze testowym,
nie na czyimś komputerze:  python e2e-windows.py KATALOG_Z_PROGRAMEM KATALOG_NA_WYNIKI
"""
import ctypes as C, http.server, json, os, pathlib, subprocess, sys, threading, time, traceback, urllib.request, winreg, winsound
from ctypes import wintypes as W

u = C.WinDLL("user32", use_last_error=True)


class KI(C.Structure):
    _fields_ = [("vk", W.WORD), ("scan", W.WORD), ("flags", W.DWORD), ("time", W.DWORD), ("extra", C.c_size_t)]
class MI(C.Structure):
    _fields_ = [("dx", W.LONG), ("dy", W.LONG), ("data", W.DWORD), ("flags", W.DWORD), ("time", W.DWORD), ("extra", C.c_size_t)]
class U(C.Union):
    _fields_ = [("ki", KI), ("mi", MI)]
class INPUT(C.Structure):
    _fields_ = [("type", W.DWORD), ("u", U)]

WIN, ALT, CTRL, RALT, SPACE = 0x5B, 0xA4, 0xA2, 0xA5, 0x20


def push(i):
    assert u.SendInput(1, C.byref(i), C.sizeof(i)) == 1
    time.sleep(0.02)

def key(vk, up=False):
    push(INPUT(1, U(ki=KI(vk, u.MapVirtualKeyW(vk, 0), (2 if up else 0) | (1 if vk in (WIN, RALT) else 0), 0, 0))))

def mouse(flags, data=0):
    push(INPUT(0, U(mi=MI(0, 0, data, flags, 0, 0))))

def click(x, y, right=False):
    u.SetCursorPos(int(x), int(y)); time.sleep(0.4)
    mouse(8 if right else 2); mouse(16 if right else 4); time.sleep(0.2)


def editor(log):
    """Okno, do którego dyktujemy. Zapisuje swoją treść, klawisze i kliknięcia."""
    import tkinter as tk
    root = tk.Tk(); root.title("Notatnik testowy")
    a = W.RECT(); u.SystemParametersInfoW(0x30, 0, C.byref(a), 0)
    root.geometry(f"{a.right - 20}x{a.bottom - 40}+0+0")
    t = tk.Text(root, font=("Segoe UI", 16)); t.pack(fill="both", expand=True); t.focus_force()
    seen = {"keys": [], "clicks": 0, "side": 0}
    t.bind("<Key>", lambda e: seen["keys"].append(e.keysym))
    root.bind_all("<Button-1>", lambda e: seen.__setitem__("clicks", seen["clicks"] + 1))
    for n in (4, 5):
        try: root.bind_all(f"<Button-{n}>", lambda e: seen.__setitem__("side", seen["side"] + 1))
        except tk.TclError: pass
    def save():
        tmp = log + ".tmp"
        open(tmp, "w", encoding="utf-8").write(json.dumps({"text": t.get("1.0", "end-1c"), **seen}))
        try: os.replace(tmp, log)
        except OSError: pass
        if os.path.exists(log + ".clear"):
            os.remove(log + ".clear"); t.delete("1.0", "end"); seen.update(keys=[], clicks=0, side=0)
        root.after(50, save)
    save(); root.mainloop()


if sys.argv[1] == "editor":
    editor(sys.argv[2]); sys.exit()

import websocket
from PIL import ImageGrab

build, out = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
failed, report = [], open(out / "wynik.txt", "w", encoding="utf-8", buffering=1)

def say(text):
    print(text, flush=True); report.write(text + "\n")

def check(name, ok, detail=""):
    say(f"{'OK  ' if ok else 'BŁĄD'} {name}{f' ({detail})' if detail != '' else ''}")
    if not ok: failed.append(name)
    return ok

def shot(name):
    try: ImageGrab.grab().save(out / f"{name}.png")
    except OSError as e: say(f"     zrzut {name}: {e}")

def until(what, seconds=15, step=0.1):
    end, error = time.time() + seconds, None
    while time.time() < end:
        try:
            if v := what(): return v
        except (OSError, KeyError, ValueError, StopIteration, websocket.WebSocketException) as e: error = e
        time.sleep(step)
    if error is not None: say(f"     ostatni błąd: {error!r}")
    return None

def js(window, code):
    """Wykonuje kod w oknie `pill` (index.html) albo `main` (main.html)."""
    # Tauri skraca adres index.html do samego „/”.
    page = lambda url: ("main.html" in url) == (window == "main")
    all_ = json.load(urllib.request.urlopen("http://127.0.0.1:9222/json", timeout=3))
    ws = websocket.create_connection(next(t for t in all_ if t["type"] == "page" and page(t["url"]))["webSocketDebuggerUrl"], timeout=20)
    ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": code, "awaitPromise": True, "returnByValue": True}}))
    while (r := json.loads(ws.recv())).get("id") != 1: pass
    ws.close()
    if "exceptionDetails" in r["result"]: raise ValueError(r["result"]["exceptionDetails"])
    return r["result"]["result"].get("value")

def call(name, **args):
    return js("pill", f"window.__TAURI__.core.invoke({json.dumps(name)}, {json.dumps(args)})")

def crashed(kind, e, trace):
    say("Test przerwany:\n" + "".join(traceback.format_exception(kind, e, trace)))
    shot("99-przerwany")
sys.excepthook = crashed

phase = lambda: call("status")["phase"]
alive = lambda pid: str(pid) in subprocess.run(["tasklist", "/fi", f"pid eq {pid}"], capture_output=True, text=True).stdout

# Katalogi z polskimi literami: silnik mowy musi otworzyć model także tam.
home = pathlib.Path(os.environ["RUNNER_TEMP"]) / "Paweł Żółć"
real_local = pathlib.Path(os.environ["LOCALAPPDATA"])
env = {**os.environ, "LOCALAPPDATA": str(home / "Local"), "APPDATA": str(home / "Roaming"),
       "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": "--remote-debugging-port=9222 --remote-allow-origins=*"}
data = home / "Local" / "dev.gwarek.Gwarek"
# Podgląd okien przez protokół przeglądarki. Sama zmienna środowiskowa nie wystarcza, gdy program działa jako administrator.
for root in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
    with winreg.CreateKeyEx(root, r"Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments", 0, winreg.KEY_WRITE | winreg.KEY_WOW64_64KEY) as k:
        winreg.SetValueEx(k, "gwarek.exe", 0, winreg.REG_SZ, env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"])
# Na serwerze testowym prywatność Windowsa blokuje mikrofon.
CONSENT = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"
for root in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
    for path in (CONSENT, CONSENT + r"\NonPackaged"):
        with winreg.CreateKeyEx(root, path, 0, winreg.KEY_WRITE | winreg.KEY_WOW64_64KEY) as k: winreg.SetValueEx(k, "Value", 0, winreg.REG_SZ, "Allow")
for d in ("Local", "Roaming"): (home / d).mkdir(parents=True, exist_ok=True)

# ---------- instalator ----------
subprocess.run([str(next(build.glob("*setup.exe"))), "/S"], check=True, timeout=120)
exe = real_local / "Gwarek" / "gwarek.exe"
check("instalator kładzie program", bool(until(exe.exists, 20)))
links = list((pathlib.Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs").rglob("Gwarek*.lnk"))
check("skrót w menu Start", bool(links), str(links[0].name) if links else "")
version = subprocess.run([exe, "--version"], capture_output=True, text=True).stdout.strip()
check("program podaje wersję", version != "", version)

def launch(*args):
    p = subprocess.Popen([exe, *args], env=env, stdout=open(out / "gwarek.log", "ab"), stderr=subprocess.STDOUT)
    if not check("okno pigułki odpowiada", bool(until(lambda: js("pill", "1") == 1, 40))):
        shot("0-brak-odpowiedzi")
        say(subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"name='msedgewebview2.exe'\" | "
            "Where-Object { $_.CommandLine -notmatch '--type=' } | ForEach-Object { $_.CommandLine }; "
            "Get-NetTCPConnection -State Listen | Where-Object LocalPort -eq 9222 | Out-String"], capture_output=True, text=True, errors="replace").stdout)
        sys.exit("Bez podglądu okien dalszy test nie ma sensu.")
    return p

# ---------- pierwsze uruchomienie ----------
app = launch()
until(lambda: js("main", "!!document.querySelector('.btn.main')"), 20)
time.sleep(1); shot("1-pierwsze-uruchomienie")
js("main", "document.querySelector('.btn.main').click()")
time.sleep(4); shot("2-pobieranie")
ready = until(lambda: phase() == "ready", 240, 1)
check("model pobrany i wczytany (katalog „Paweł Żółć”)", bool(ready), json.dumps(call("status"), ensure_ascii=False))
time.sleep(1); shot("3-mikrofon")
check("mikrofon jest na liście", len(call("mics")) > 0, ", ".join(m["label"] for m in call("mics")))

wav = str(out / "mowa.wav")
subprocess.run(["powershell", "-NoProfile", "-Command", "Add-Type -A System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; "
                f"$s.SetOutputToWaveFile('{wav}'); $s.Speak('Hello everyone. The meeting starts tomorrow at ten in the morning.'); $s.Dispose()"], check=True)
talk = lambda: winsound.PlaySound(wav, winsound.SND_FILENAME)

s = call("settings_get")
s.update(welcomed=True, words=[{"from": "hello", "to": "Zażółć gęślą"}])
call("settings_set", settings=s)
js("main", "location.reload()"); time.sleep(2); shot("4-start")
js("main", "[...document.querySelectorAll('.tab')].find(b => b.title === 'Ustawienia').click()"); time.sleep(1); shot("5-ustawienia")

log = str(out / "edytor.json")
pad = subprocess.Popen([sys.executable, __file__, "editor", log])
seen = lambda: json.load(open(log, encoding="utf-8"))
until(lambda: seen() is not None); time.sleep(1); click(200, 200)
hwnd = u.GetForegroundWindow()

def clear():
    open(log + ".clear", "w").close(); until(lambda: not os.path.exists(log + ".clear")); time.sleep(0.2)

def expect(name, before, seconds=12):
    ok = until(lambda: "Zażółć gęślą" in seen()["text"] and "meeting" in seen()["text"].lower(), seconds)
    time.sleep(0.3)
    check(name, bool(ok), seen()["text"])
    check(f"{name}: wpis w historii", len(call("history_list")) == before + 1)
    check(f"{name}: okno dalej aktywne", u.GetForegroundWindow() == hwnd)

count = lambda: len(call("history_list"))

def amber():
    """Ile punktów ekranu ma kolor nagrywającej pigułki."""
    return sum(n for n, (r, g, b) in ImageGrab.grab().convert("RGB").getcolors(1 << 24) if r > 243 and abs(g - 190) < 16 and abs(b - 77) < 24)

def visible(name):
    """Krótkie nagranie bez mowy: pigułka musi urosnąć na ekranie, a nie tylko w stanie programu."""
    u.SetCursorPos(200, 200); before = amber()
    key(WIN); key(ALT); key(SPACE); time.sleep(0.8); seen_now = amber() - before; shot(f"8-widac-{name}".replace(" ", "-"))
    key(SPACE, True); key(ALT, True); key(WIN, True)
    check(f"pigułkę widać: {name}", seen_now > 1500, seen_now); time.sleep(4.5)

# ---------- przytrzymanie skrótu ----------
clear(); n = count()
key(WIN); key(ALT); key(SPACE)
for _ in range(5): time.sleep(0.05); key(SPACE)  # trzymany klawisz się powtarza
time.sleep(0.3); shot("6-slucham"); talk()
key(SPACE, True); key(ALT, True); key(WIN, True)
expect("przytrzymaj i mów", n)
shot("7-wklejone")
check("spacja nie trafiła do okna", "space" not in seen()["keys"], str(seen()["keys"]))
time.sleep(2)

# ---------- pigułka naprawdę jest na ekranie ----------
visible("zwykłe nagranie")
# Pierwsza klatka bywa wcześniejsza niż obudzenie; kiedyś pigułka wtedy znikała na dobre.
js("pill", "(() => { const r = requestAnimationFrame; window.requestAnimationFrame = f => { window.requestAnimationFrame = r; return r(t => f(t - 30)); }; })()")
visible("spóźniona klatka"); visible("następne nagranie")

# ---------- puszczenie samego Win kończy nagranie ----------
clear(); n = count()
key(WIN); key(ALT); key(SPACE); time.sleep(0.4); talk(); key(WIN, True); time.sleep(0.6); key(ALT, True); key(SPACE, True)
expect("Win puszczony pierwszy", n)
time.sleep(2)

# ---------- stuknięcie i cisza ----------
clear(); n = count()
key(WIN); key(ALT); key(SPACE); key(SPACE, True); key(ALT, True); key(WIN, True); time.sleep(0.4); talk()
expect("stuknij i mów, koniec po ciszy", n)
time.sleep(2)

# ---------- AltGr nie uruchamia skrótu ----------
def trigger(value):
    s = call("settings_get"); s["trigger"] = value; call("settings_set", settings=s)
trigger("CTRL+ALT+l")
check("zmiana skrótu", bool(until(lambda: call("status")["keys"] == "Ctrl+Alt+L", 5)), call("status")["keys"])
clear(); n = count()
key(CTRL); key(RALT); key(0x4C); key(0x4C, True); key(RALT, True); key(CTRL, True); time.sleep(0.5)
check("AltGr+L trafia do okna, a nie do Gwarka", any(k.lower() in ("l", "lstroke") for k in seen()["keys"]), str(seen()["keys"]))
clear()
key(CTRL); key(ALT); key(0x4C); time.sleep(0.4); talk(); key(0x4C, True); key(ALT, True); key(CTRL, True)
expect("nowy skrót Ctrl+Alt+L", n)
trigger("LOGO+l")
time.sleep(1)
check("skrót zajęty przez Windows wraca do poprzedniego", call("settings_get")["trigger"] == "CTRL+ALT+l", call("settings_get")["trigger"])
trigger("LOGO+ALT+space"); time.sleep(2)

# ---------- to samo, gdy aktywne jest okno Gwarka ----------
XDOWN, XUP = 0x80, 0x100

def main_window():
    """Pigułka ma ten sam tytuł, ale jest mała."""
    found = []
    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def each(h, _):
        title, r = C.create_unicode_buffer(64), W.RECT()
        u.GetWindowTextW(h, title, 64); u.GetWindowRect(h, C.byref(r))
        if title.value == "Gwarek" and u.IsWindowVisible(h) and r.bottom - r.top > 400: found.append(h)
        return True
    u.EnumWindows(each, 0)
    return found[0] if found else None

def focus_gwarek():
    call("show_main"); time.sleep(0.8)
    js("main", """(() => { let t = document.querySelector('#proba'); if (!t) { t = document.createElement('textarea'); t.id = 'proba';
        t.style.cssText = 'position:fixed;left:0;top:0;width:300px;height:120px;z-index:9999'; document.body.append(t); } t.value = ''; })()""")
    own, p = main_window(), W.POINT(60, 60)
    u.ClientToScreen(own, C.byref(p)); click(p.x, p.y)
    return check("okno Gwarka jest aktywne", u.GetForegroundWindow() == own)

def in_gwarek(name, press, release):
    focus_gwarek(); n = count()
    press(); time.sleep(0.4); shot(f"7b-{name}".replace(" ", "-").replace("+", "-")); talk(); release()
    until(lambda: count() > n, 8)
    check(f"w oknie Gwarka: {name}", count() == n + 1)
    text = until(lambda: js("main", "document.querySelector('#proba').value"), 3)
    check(f"w oknie Gwarka: {name}, tekst wklejony", "Zażółć gęślą" in (text or ""), text)
    time.sleep(2)

def chord(*keys):
    return lambda: [key(k) for k in keys], lambda: [key(k, True) for k in reversed(keys)]

in_gwarek("Win+Alt+Spacja", *chord(WIN, ALT, SPACE))

# Zmiana skrótu prawdziwymi klawiszami w ustawieniach, a potem dyktowanie w obu oknach.
def pick(label, *keys):
    js("main", "document.querySelector('#proba')?.remove(); [...document.querySelectorAll('.tab')].find(b => b.title === 'Ustawienia').click()"); time.sleep(0.6)
    js("main", "document.querySelector('#keys').parentElement.querySelector('.btn').click()"); time.sleep(0.4)
    press, release = chord(*keys); press(); release(); time.sleep(0.3)
    heard = js("main", "document.querySelector('#heard').textContent")
    check(f"ustawienia widzą {label}", heard == label, heard); shot("7c-zmiana-skrotu")
    js("main", "document.querySelector('#capture .main').click()")
    check(f"skrót zmieniony na {label}", bool(until(lambda: call("status")["keys"] == label, 5)), call("status")["keys"])

for label, keys in (("Ctrl+Alt+G", (CTRL, ALT, 0x47)), ("F9", (0x78,))):
    focus_gwarek(); pick(label, *keys)
    in_gwarek(label, *chord(*keys))
    call("show_main"); u.ShowWindow(main_window(), 6); time.sleep(0.8)
    click(200, 200); clear(); n = count()
    press, release = chord(*keys); press(); time.sleep(0.4); talk(); release()
    expect(f"{label} z ustawień w innym oknie", n); time.sleep(2)

s = call("settings_get"); s["mouse"] = 0x113; call("settings_set", settings=s); time.sleep(0.5)
u.ShowWindow(main_window(), 9)
in_gwarek("boczny przycisk", lambda: mouse(XDOWN, 1), lambda: mouse(XUP, 1))
s = call("settings_get"); s["mouse"] = None; call("settings_set", settings=s)
trigger("LOGO+ALT+space")
u.ShowWindow(main_window(), 6); time.sleep(1); click(200, 200); time.sleep(1)

# ---------- przycisk myszy ----------
s = call("settings_get"); s["mouse"] = 0x113; call("settings_set", settings=s); time.sleep(0.5)
clear(); n = count(); u.SetCursorPos(200, 200)
mouse(XDOWN, 1); time.sleep(0.4); talk(); mouse(XUP, 1)
expect("przytrzymany boczny przycisk", n)
check("okno nie dostało bocznego przycisku", seen()["side"] == 0)
s["mouse"] = None; call("settings_set", settings=s); time.sleep(1.5)

# ---------- pigułka: klik i przezroczystość ----------
a = W.RECT(); u.SystemParametersInfoW(0x30, 0, C.byref(a), 0)
mid = (a.left + a.right) / 2
clear(); n = count()
click(mid - 250, a.bottom - 150)
check("klik obok pigułki trafia do okna pod spodem", seen()["clicks"] == 1, seen()["clicks"])
u.SetCursorPos(int(mid), a.bottom - 14); time.sleep(0.8); shot("8-pigulka-pod-kursorem")
click(mid, a.bottom - 14)
check("klik w pigułkę nie trafia do okna", seen()["clicks"] == 1, seen()["clicks"])
time.sleep(0.4); shot("9-bez-trzymania"); talk()
expect("klik w pigułkę i mowa", n)
u.SetCursorPos(200, 200); time.sleep(3)

# ---------- przesuwanie pigułki ----------
n = count()
u.SetCursorPos(int(mid), a.bottom - 23); time.sleep(0.8); mouse(2); time.sleep(0.1)
for i in range(1, 31):
    u.SetCursorPos(int(mid + (a.left + 160 - mid) * i / 30), int(a.bottom - 23 - 300 * i / 30)); time.sleep(0.02)
time.sleep(0.3); shot("9b-przesuwanie"); mouse(4); time.sleep(0.5)
pos = call("settings_get")["pill"]
check("przeciągnięta pigułka zostaje", pos and abs(pos[0] - 160) < 12 and abs(pos[1] - (a.bottom - 323)) < 12, pos)
u.SetCursorPos(600, 100); time.sleep(1.5); shot("9c-przesunieta")
clear(); click(mid, a.bottom - 23)
check("stare miejsce jest wolne, a przesuwanie nie nagrywa", seen()["clicks"] == 1 and count() == n, seen()["clicks"])
clear(); click(*pos); time.sleep(0.4); shot("9d-nagranie-z-boku"); talk()
expect("klik w przesuniętą pigułkę i mowa", n)
s = call("settings_get"); s["pill"] = None; call("settings_set", settings=s); time.sleep(0.5)
u.SetCursorPos(200, 200); time.sleep(1); shot("9e-na-srodku")

# ---------- schowek, autostart, jedno uruchomienie ----------
call("copy_text", text="ąę\nłó")
clip = subprocess.run(["powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"], capture_output=True).stdout.decode("utf-8").strip()
check("kopiowanie z historii", clip == "ąę\r\nłó", repr(clip))
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
def run_value():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN) as k:
        try: return winreg.QueryValueEx(k, "Gwarek")[0]
        except FileNotFoundError: return None
call("autostart", on=True); value = run_value()
check("start z systemem włącza się", value == f'"{exe}" --hidden', value)
call("autostart", on=False)
check("start z systemem wyłącza się", run_value() is None)
second = subprocess.run([exe], env=env, timeout=20)
check("drugie uruchomienie nie zostawia drugiego programu", second.returncode == 0 and alive(app.pid))
rows = (data / "proba.tsv").read_text().split("\n") if (data / "proba.tsv").exists() else []
say("     czasy (mikrofon gotowy / tekst / wklejone, ms): " + "; ".join("/".join(r.split("\t")[3:]) for r in rows if r))

# ---------- powiększony ekran ----------
SCALE = 0x9F  # SPI_SETLOGICALDPIOVERRIDE: o ile stopni ponad zalecaną skalę
app.kill(); app.wait(); u.SystemParametersInfoW(SCALE, 1, None, 1); time.sleep(3)
for i in range(3):
    app = launch("--hidden"); until(lambda: phase() == "ready", 60, 0.5); time.sleep(4)
    if i == 0: check("skala 125%", js("pill", "devicePixelRatio") == 1.25, js("pill", "devicePixelRatio"))
    visible(f"skala, start {i + 1}")
    if i < 2: app.kill(); app.wait(); time.sleep(1)
u.SystemParametersInfoW(SCALE, 0, None, 1); time.sleep(3)

# ---------- aktualizacja ----------
app.kill(); app.wait(); time.sleep(1)
old, new = build / "test-stary.exe", build / "test-nowy.exe"
if old.exists():
    installed = exe.read_bytes()
    exe.write_bytes(old.read_bytes())
    web = http.server.ThreadingHTTPServer(("127.0.0.1", 8123), lambda *a: http.server.SimpleHTTPRequestHandler(*a, directory=str(build / "wydanie")))
    threading.Thread(target=web.serve_forever, daemon=True).start()
    app = launch("--hidden")
    offered = until(lambda: call("update_status")["phase"] == "ready", 60, 0.5)
    check("znajduje i pobiera nową wersję", bool(offered), json.dumps(call("update_status"), ensure_ascii=False))
    time.sleep(1.5); shot("10-powiadomienie")
    before = call("version"); t = time.time()
    try: call("update_install")
    except (OSError, ValueError, websocket.WebSocketException): pass
    after = until(lambda: (v := call("version")) != before and v, 40, 0.2)
    check("po jednym kliknięciu działa nowa wersja", bool(after), f"{before} -> {after}, {time.time() - t:.1f} s")
    check("stary proces się skończył", bool(until(lambda: app.poll() is not None, 10)))
    check("poprzednia wersja zachowana", exe.with_suffix(".old").exists())
    check("nowa wersja słucha", bool(until(lambda: phase() == "ready", 60, 0.5)))
    time.sleep(3); shot("11-po-aktualizacji")
    clear(); n = count(); click(200, 200)
    key(WIN); key(ALT); key(SPACE); time.sleep(0.4); talk(); key(SPACE, True); key(ALT, True); key(WIN, True)
    expect("dyktowanie po aktualizacji", n)
    subprocess.run(["taskkill", "/f", "/im", "gwarek.exe"], capture_output=True); time.sleep(1)

# ---------- odinstalowanie ----------
subprocess.run([exe.with_name("uninstall.exe"), "/S"], timeout=60)
check("odinstalowanie usuwa program", bool(until(lambda: not exe.exists(), 20)))
check("katalog programu znika", bool(until(lambda: not exe.parent.exists(), 5)), str(list(exe.parent.glob("*")) if exe.parent.exists() else ""))
pad.kill()
say(f"\nBłędów: {len(failed)}" + "".join(f"\n- {f}" for f in failed))
sys.exit(bool(failed))
