# Gwarek

Szybkie dyktowanie głosem po polsku, bez chmury. Działa na Windowsie 10 i 11 oraz na Linuksie z GNOME i Waylandem. Wersji na macOS jeszcze nie ma. Strona: https://pjadanowski.github.io/gwarek/. Plan: [docs/PLAN.md](docs/PLAN.md).

## Instalacja

Windows: pobierz i uruchom [Gwarek-setup.exe](https://github.com/pjadanowski/gwarek/releases/latest/download/Gwarek-setup.exe). Program nie ma płatnego certyfikatu, więc Windows może ostrzec przed nieznanym wydawcą („Więcej informacji”, „Uruchom mimo to”).

Linux, potem Gwarek jest w menu aplikacji:

    curl -fsSL https://pjadanowski.github.io/gwarek/install.sh | sh

Zainstalowany Gwarek sam sprawdza i pobiera nowe wersje, a podmienia się po jednym kliknięciu. Kopia zbudowana ze źródeł tego nie robi.

## Windows: różnice

- Domyślny skrót to `Win+Alt+Spacja`, a system nie pyta o żadne zgody. Boczne przyciski myszy działają bez hasła administratora.
- W oknach uruchomionych jako administrator skrót i wklejanie nie działają: Windows nie przekazuje tam klawiszy zwykłym programom.
- Tekst wkleja się przez Ctrl+V, a w Git Bash i PuTTY przez Shift+Insert.
- Historia, modele i liczniki: `%LOCALAPPDATA%\dev.gwarek.Gwarek`. Ustawienia: `%APPDATA%\dev.gwarek.Gwarek`.

## Budowanie

Windows (Rust, Visual Studio Build Tools i Node):

    cd app
    npx @tauri-apps/cli@2 build

Linux:

    sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev

    cargo build --release --workspace
    ./target/release/gwarek

Gotowa biblioteka sherpa-onnx pobiera się przy pierwszym budowaniu. Jej suma SHA-256 jest zapisana w `crates/core/build.rs`; gdy się nie zgadza, budowanie się przerywa.

Pierwsze uruchomienie prowadzi przez pobranie modelu (488 MB), zgody GNOME i próbę mikrofonu. Potem Gwarek jest też w menu aplikacji. Kończy się go z ikony w zasobniku.

- Przytrzymaj `Super+Alt+Spacja`, mów, puść. Tekst wklei się przy kursorze i zostanie w schowku. Skrót, mikrofon i czas ciszy zmienisz w Ustawieniach.
- Przycisk myszy (Ustawienia, „Przycisk myszy”): GNOME nie przekazuje go programom, więc Gwarek po podaniu hasła administratora dodaje regułę `/etc/udev/rules.d/70-gwarek-mouse.rules`. Od tej pory programy na Twoim koncie mogą odczytywać ruchy i kliknięcia myszy, ale nie klawiaturę. Przycisk „Usuń” pozwala to cofnąć.
- Bez trzymania: stuknij skrót albo kliknij mały pasek na dole ekranu. Nagranie kończy się samo po 2 s ciszy albo po kliknięciu. Prawy przycisk anuluje. Pasek można przeciągnąć myszą w inne miejsce ekranu.
- Okno (Start, Słownik, Styl, Ustawienia) otwiera się przy starcie (`--hidden` je pomija), z zasobnika, prawym klikiem na pasku albo ponownym uruchomieniem programu.
- Historia leży niezaszyfrowana w `~/.local/share/gwarek/history.jsonl`, czytelna tylko dla właściciela pliku. Można ją wyłączyć albo usuwać po czasie. `totals.jsonl` obok zawiera same liczby do statystyk.
- Ustawienia: `~/.config/gwarek/settings.json`. Opcje wiersza poleceń (`--trigger`, `--mic`, `--auto-stop`) mają przed nimi pierwszeństwo.
- Mikrofon USB ma pierwszeństwo przed wbudowanym. Inny: `--mic=fragment-nazwy`, systemowy: `--mic=default`.
- Znane terminale (Ptyxis, GNOME Terminal, Ghostty i in.) dostają Ctrl+Shift+V, reszta Ctrl+V. Kitty i Alacritty nie dają się rozpoznać: `--paste=ctrl-shift-v`.
- `--demo` pokazuje wszystkie stany pigułki bez mikrofonu.

## Diagnostyka

    ./target/release/gwarek-probe mic-test   # który mikrofon najlepiej Cię słyszy
    ./target/release/gwarek-probe mouse      # które przyciski myszy widać
    ./target/release/gwarek-probe stats      # czasy; ten plik zawiera tylko czasy, bez treści

Modele leżą w `~/.local/share/gwarek/models`. Program sam je pobiera z wydania `asr-models` projektu sherpa-onnx i sprawdza sumę SHA-256.

## Nowe wydanie

1. Zmień `version` w `Cargo.toml` i `app/tauri.conf.json`, zbuduj, wyślij zmiany.
2. `git tag -a v0.2.1 -m "Jedno zdanie o nowościach"` i `git push origin v0.2.1`. Opis taga trafia do powiadomienia.

GitHub testuje i buduje obie wersje, dyktuje próbne zdania w Windowsie (`scripts/e2e-windows.py`), a potem podpisuje i publikuje. Potrzebuje sekretu `GWAREK_SIGN_KEY` z kluczem prywatnym minisign. Bez tego klucza nie da się zaktualizować zainstalowanych programów, więc trzymaj jego kopię.

Kod i zasoby innych autorów: [NOTICE.md](NOTICE.md).
