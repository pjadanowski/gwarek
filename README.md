# Gwarek

Szybkie dyktowanie głosem po polsku, bez chmury. Na razie działa na Linuksie z GNOME i Waylandem. Strona: https://pjadanowski.github.io/gwarek/. Plan: [docs/PLAN.md](docs/PLAN.md).

## Instalacja

    curl -fsSL https://pjadanowski.github.io/gwarek/install.sh | sh
    ~/.local/bin/gwarek

Zainstalowany Gwarek sam sprawdza i pobiera nowe wersje, a podmienia się po jednym kliknięciu. Kopia zbudowana ze źródeł tego nie robi.

## Budowanie

    sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev

    cargo build --release --workspace
    ./target/release/gwarek

Pierwsze uruchomienie prowadzi przez pobranie modelu (488 MB), zgody GNOME i próbę mikrofonu. Potem Gwarek jest też w menu aplikacji. Kończy się go z ikony w zasobniku.

- Przytrzymaj `Super+Alt+Spacja`, mów, puść. Tekst wklei się przy kursorze i zostanie w schowku. Skrót, mikrofon i czas ciszy zmienisz w Ustawieniach.
- Przycisk myszy (Ustawienia, „Przycisk myszy”): GNOME nie przekazuje go programom, więc Gwarek po podaniu hasła administratora dodaje regułę `/etc/udev/rules.d/70-gwarek-mouse.rules`. Od tej pory programy na Twoim koncie mogą odczytywać ruchy i kliknięcia myszy, ale nie klawiaturę. Przycisk „Usuń” pozwala to cofnąć.
- Bez trzymania: stuknij skrót albo kliknij mały pasek na dole ekranu. Nagranie kończy się samo po 2 s ciszy albo po kliknięciu. Prawy przycisk anuluje.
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

GitHub testuje, buduje, podpisuje i publikuje. Potrzebuje sekretu `GWAREK_SIGN_KEY` z kluczem prywatnym minisign. Bez tego klucza nie da się zaktualizować zainstalowanych programów, więc trzymaj jego kopię.

Kod i zasoby innych autorów: [NOTICE.md](NOTICE.md).
