# Gwarek: plan (2026-12-26)

Dyktowanie głosem w dowolnej aplikacji: wygląd i funkcje Myny + wybrane funkcje Wispr Flow, na Linuksa, Windowsa i macOS.
Nazwa robocza: gwarek to po polsku ptak myna.

## Pomiary (laptop: Intel Tiger Lake-H, bez NVIDII, model int8 przez sherpa-onnx)

| Model | 5 s mowy | 20 s mowy | Błędne słowa, polski |
|---|---|---|---|
| Parakeet TDT 0.6b v3, 4 wątki | 235 ms | 856 ms | 9,5% (40 zdań) |
| Whisper turbo, 8 wątków | 1601 ms | 5735 ms | 12,9% (15 zdań; zaniżona jakość, patrz niżej) |
| Nemotron 3.5 streaming 560 ms, 4 wątki | ok. 97 ms na porcję 560 ms | 3416 ms łącznie | 20,1% (40 zdań) |

- Na tych samych 15 zdaniach Parakeet miał 9,8%.
- Szybkość mierzona na nagraniu angielskim, jakość na małej próbce polskiego FLEURS (czytane zdania, nie dyktowanie).
- Whisper w sherpa-onnx uciął co najmniej jedno zdanie na limicie tokenów, więc jego 12,9% nie jest uczciwym wynikiem modelu.
- Parakeet: ok. 1,2 GB RAM, 1,3 s ładowania; musi być stale załadowany. 8 wątków nie dało wyraźnego zysku.
- Karta NVIDII podaje dla Parakeeta 7,31% na polskim FLEURS.

Stary projekt `python/whisper-openai` ładuje Whisper turbo przez PyTorch, bez GPU, i przetwarza cały plik naraz.

## Etap 0: stan (2026-12-26)

Program `crates/probe` jest gotowy. Zmierzone na nagraniach odtwarzanych w czasie rzeczywistym, od końca mowy do gotowego tekstu:

| Długość wypowiedzi | Czas |
|---|---|
| 4,7 s | 204 ms |
| 11,0 s | 151 ms |
| 13,3 s | 121 ms |
| 30,0 s | 439 ms |

- Dzielenie na fragmenty nie psuje polskiego: 9,0% błędnych słów na 40 zdaniach (10,2% po sklejeniu po 4 zdania).
- Portale przyjmują program i tworzą sesje. Skrót, wklejanie i cała ścieżka z prawdziwym mikrofonem czekają na próbę użytkownika.

### Jakość polskiego (po pierwszej próbie użytkownika)

Skrót i wklejanie działają. Polski był słaby z mikrofonu wbudowanego: jego tło to ok. -36 dBFS, a AKG Ara -75 dBFS.

| Model | Czysto (40 zdań) | Szum 5 dB (20) | Szum 0 dB (20) | 6 s mowy |
|---|---|---|---|---|
| Parakeet v3 | 8,9% | 19,0% | 36,6% | 253 ms |
| Parakeet Ultra | 8,5% | 16,7% | 35,7% | 259 ms |

Dlatego: mikrofon USB przed wbudowanym, filtr usuwający buczenie, model Ultra. Do potwierdzenia głosem użytkownika (`mic-test`). Jeśli to nie wystarczy: redukcja szumu albo większy model.
Cohere Transcribe 2.0 nano nie działa z sherpa-onnx 2.0.4 (błąd wymiarów).

### Wklejanie i historia (2026-12-27)
- Tekst bywał gotowy, zanim użytkownik puścił Super i Alt, więc okno dostawało Ctrl+Alt+Super+V. Klawisze idą teraz przez libei (ConnectToEIS), które zgłasza też fizycznie trzymane modyfikatory: czekamy na ich puszczenie (do 3 s, potem tekst zostaje w schowku).
- GNOME nie zgłasza puszczenia skrótu, gdy Super lub Alt puszczono przed Spacją; nagranie wisiało. Patrzymy więc na modyfikatory z libei (`Held`). Przytrzymany skrót powtarza się jak litera, powtórzenia odrzucamy (`is_repeat`). Testować każdą kolejność puszczania.
- Kliknięcie pigułki zatrzymuje nagranie zawsze, także podczas trzymania.
- Terminal rozpoznajemy przez AT-SPI (aktywne okno znanego terminala), bo Ctrl+V tam nie wkleja.
- Podyktowany tekst zostaje w schowku w obu trybach (życzenie użytkownika); poprzedniej zawartości nie przywracamy. Zostaje też po zamknięciu Gwarka.
- GNOME sam czyta nowy schowek, więc bez aktywnego pola tekstowego też widać „wklejony”.
- „Odebrano ze schowka” nie dowodzi wklejenia: Claude Code w terminalu czyta schowek po Ctrl+V.
- Sprawdzone w odizolowanym `gnome-shell --headless` z nagraniem zamiast mikrofonu: trzymanie, klik z zatrzymaniem po ciszy, edytor GTK, Ptyxis, okno historii. Bez prawdziwej klawiatury i głosu użytkownika.

### Panel i pierwsze uruchomienie (2026-12-27)
- Gotowe: okno Start/Słownik/Styl/Ustawienia, pigułka zmieniająca kolor, pobieranie modelu ze wznawianiem, słownik, reguły dla polskiego, usuwanie historii po czasie.
- Interfejs to zwykły HTML/CSS/JS bez npm, nie React.
- Inny skrót dostaje inny identyfikator w portalu, inaczej GNOME nie pyta ponownie i zostawia stary. Po odmowie wraca poprzedni.
- WebKitGTK nie ustawia `metaKey` dla Super; śledzimy ten klawisz sami.
- Po podmianie pliku działającego programu `/proc/self/exe` ma dopisek „ (deleted)”; `desktop::exe()` go usuwa. Ważne przy autoaktualizacji.
- Przy testach w `gnome-shell --headless` ustawić HOME PRZED `dbus-run-session`, inaczej usługi D-Bus piszą do prawdziwych ustawień użytkownika.

### Przycisk myszy i aktualizacje (2026-12-28)
- Portal skrótów nie zna przycisków myszy. Czytamy `/dev/input` samych myszy (reguła udev z `uaccess`), a przejętemu przyciskowi zmieniamy w jądrze kod na nieużywany `0x2f8` (EVIOCSKEYCODE_V2). libinput go pomija, więc przeglądarka nie cofa strony. Przy zamykaniu kod wraca.
- Po zabiciu Gwarka (`kill -9`) przycisk jest martwy do następnego uruchomienia. Jeśli w tym czasie pulpit otworzy mysz na nowo, trzeba ją potem podłączyć ponownie.
- Sprawdzone w QEMU z prawdziwym jądrem i libinput na wirtualnej myszy USB, a dyktowanie na potoku udającym mysz (`GWAREK_TEST_MOUSE` przy kompilacji). Myszy Bluetooth i PS/2 nie były sprawdzane.
- Aktualizacje: zamiast AppImage jeden plik w `~/.local/bin` (20 MB do pobrania). AppImage pakowałby cały WebKit. `latest.json` jest podpisany minisign i zawiera sumę pliku.
- Nowa wersja musi najpierw odpowiedzieć na `--version`; wykrywa to brak bibliotek. Poprzednia zostaje jako `gwarek.old`. Automatycznego powrotu po późniejszej awarii nie ma.
- Do testów: `GWAREK_UPDATE_URL`, `GWAREK_UPDATE_KEY` i `GWAREK_VERSION` przy kompilacji.

## Silnik

- Domyślnie Parakeet v3 lokalnie. Opcjonalnie Groq (whisper-large-v3-turbo) na słabe komputery i języki spoza 25 obsługiwanych.
- Model ładowany przy starcie, mikrofon z krótkim buforem wstecz, żeby nie ucinać pierwszego słowa.
- VAD tnie mowę na pauzach i rozpoznaje gotowe fragmenty JUŻ W TRAKCIE mówienia. Po puszczeniu klawisza zostaje tylko końcówka.
- Myna czeka do 1000 ms po puszczeniu klawisza (`stop_tail_ms`). U nas kończy VAD, cel ok. 150 ms.
- Cel: od puszczenia klawisza do tekstu < 500 ms (mediana) bez LLM, niezależnie od długości wypowiedzi.

## Wygładzanie tekstu

1. Reguły lokalne, praktycznie bez opóźnienia: „yyy/eee”, powtórzenia, „nowa linia”, słownik (dopasowanie rozmyte), snippety.
2. LLM opcjonalnie: autokorekty („we wtorek, nie, w środę”), ton, listy. Limit czasu; po przekroczeniu wklejamy wersję z reguł.
3. Krótkie wypowiedzi omijają LLM. Tryb „Błyskawiczny” nie używa go wcale.
Prompty Myny (MIT) jako baza, ale przepisane pod polski. LLM w chmurze dostaje tekst, nigdy audio.

## Architektura

Tauri 2 + React/TypeScript, workspace jak w Gońcu:
- `crates/audio`: mikrofon, bufor, VAD
- `crates/stt`: trait silnika; Parakeet (sherpa-onnx), Groq
- `crates/text`: reguły, słownik, snippety, style, klient LLM
- `crates/platform`: skróty, wklejanie, aktywne okno; osobno gnome, wayland, x11, windows, macos
- `crates/store`: SQLite, statystyki, klucze w systemowym magazynie
- `app`: pigułka i okno główne

Własna aplikacja zamiast forka Handy (Tauri, MIT): Handy ma na Waylandzie „limited” wsparcie, pigułkę domyślnie wyłączoną na Linuksie i inny interfejs. Używamy go jako wzoru dla Windowsa i macOS, z zachowaniem informacji o licencji.

## GNOME Wayland: główne ryzyko

| Problem | Pierwsza próba | Awaryjnie |
|---|---|---|
| Przytrzymanie skrótu | portal GlobalShortcuts (Activated/Deactivated) | skrót systemowy start/stop |
| Samo Ctrl+Win | portal może nie przyjąć samych modyfikatorów | zwykły skrót, np. Super+Alt+Spacja (Ctrl+Alt+Spacja zajmuje aplikacja Claude) |
| Wklejanie | portal RemoteDesktop + Clipboard, zapamiętana zgoda | ydotool, w ostateczności „Skopiowano, Ctrl+V” |
| Pigułka bez zabierania fokusu | okno przez XWayland (GNOME nie ma layer-shell) | rozszerzenie GNOME Shell |
| Aktywna aplikacja (style) | małe rozszerzenie GNOME Shell przez D-Bus | jeden styl wszędzie |

Portale GlobalShortcuts v1, RemoteDesktop v2 i Clipboard v1 są na tej maszynie; samo działanie nie jest jeszcze sprawdzone.
Nie czytamy /dev/input: wymaga grupy `input`, czyli dostępu do wszystkich klawiszy dla każdego programu użytkownika.

## Funkcje

Z Myny: przytrzymaj/stuknij, Esc, pigułka ze wszystkimi stanami i ptakiem, tryb poleceń na zaznaczeniu, słownik, style per aplikacja, historia z wyszukiwaniem, statystyki i seria dni, wklej ostatnie, pauza muzyki, tryb prywatny, jasny/ciemny motyw.
Z Wispr Flow: snippety głosowe, uczenie słownika z poprawek, szept, nazwy plików i camelCase dla programistów, notatnik do dyktowania.
Później: notatki ze spotkań (osobny duży moduł), telefon, synchronizacja, funkcje zespołowe.

## Etapy

0. **Próba na GNOME.** Program bez interfejsu: skrót -> mikrofon -> Parakeet -> wklejenie. Warunek przejścia: działa w przeglądarce, VS Code i terminalu, mediana < 500 ms na 30 dyktowaniach.
1. **Do codziennego użytku.** Pigułka, zasobnik, tryb bez trzymania, historia, pobieranie modelu, reguły dla polskiego.
2. **Wygląd Myny.** Home, Słownik, Styl, Ustawienia, statystyki, pierwsze uruchomienie.
3. **Inteligencja.** LLM, style per aplikacja, tryb poleceń, snippety, uczenie słownika.
4. **Windows i macOS.** Windows zrobiony 2026-12-28 (`crates/core/src/windows`, test na serwerze: `scripts/e2e-windows.py`). Zostają: macOS, certyfikat dla instalatora, sprawdzenie na prawdziwym laptopie z Windowsem.
5. **Dodatki.** Notatnik, tryb programisty, ewentualnie spotkania.

Od etapu 0 stały test: zestaw własnych polskich nagrań, mierzone opóźnienie i odsetek błędnych słów przy każdej zmianie silnika.

## Licencje

Myna i Handy: MIT (zachować noty). Nazwa i logo Handy są zastrzeżone. Parakeet v3: CC-BY-4.0 (wymagane podanie autora). Fredoka: OFL. Własna nazwa i własny ptak.
