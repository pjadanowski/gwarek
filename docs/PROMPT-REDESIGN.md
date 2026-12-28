# Zadanie: redesign Gwarka, nowe funkcje i autoaktualizacja

Pracujesz w `~/projects/gwarek`. Gwarek to program do dyktowania głosem: przytrzymujesz skrót, mówisz, puszczasz, a tekst wkleja się przy kursorze. Rozpoznawanie działa lokalnie, bez chmury. Rust + Tauri 2, na razie tylko Linux (GNOME, Wayland). Odpowiadaj po polsku; interfejs też jest po polsku.

Użytkownik chce trzech rzeczy:
1. Redesignu całej aplikacji. Ma wyglądać jak dopracowany, profesjonalny produkt.
2. Propozycji nowych funkcji. Oczekuje, że sam coś mądrego podpowiesz.
3. Autoaktualizacji: przychodzi powiadomienie „jest nowa wersja”, jedno kliknięcie i po chwili działa nowa wersja.

## Zanim zaczniesz

- Przeczytaj `docs/PLAN.md` (pomiary, ryzyka i pułapki, za które już zapłaciliśmy), `README.md` i `NOTICE.md`.
- Przeczytaj `app/ui/*`, `app/src/main.rs` i `crates/core/src/{dictate,desktop,keyboard,history,engine}.rs`.
- Uruchom `target/release/gwarek --demo`: pokazuje stany pigułki bez mikrofonu. Zrób zrzuty obecnego wyglądu.
- Jeśli masz skille do projektowania interfejsu (np. `impeccable`), użyj ich.

## Stan obecny

- **Pigułka** (`index.html`, `pill.js`, `bird.js`): mały pasek na dole ekranu, rysowany na canvasie, z ptakiem. Stany: ładowanie, spoczynek, trzymanie, tryb ciągły, praca, gotowe, informacja, błąd, anulowane.
- **Okno historii** (`history.*`): wyszukiwanie, grupy dni, kopiowanie całości lub zaznaczenia, usuwanie z cofaniem.
- **Ikona na górnym pasku**: Historia, Zakończ.
- **Brakuje**: okna ustawień (wszystko ustawia się flagami w terminalu), pierwszego uruchomienia, pobierania modelu, autostartu, paczki do instalacji, repozytorium git i aktualizacji.

## Zasady nadrzędne

1. **Szybkość jest najważniejsza.** Od puszczenia skrótu do tekstu mija teraz ok. 80–250 ms. Żadna zmiana nie może tego pogorszyć. Mierz przed i po (`gwarek-probe bench --realtime`, `gwarek-probe stats`).
2. **Prywatność.** Dźwięk i tekst nie opuszczają komputera. Każda funkcja używająca chmury musi być domyślnie wyłączona i wymaga osobnej zgody użytkownika. Bez telemetrii.
3. **Nie zepsuj tego, co działa.** Każdy z tych punktów był już kiedyś błędem:
   - Skrót kończy nagranie niezależnie od kolejności puszczania klawiszy. GNOME nie zgłasza puszczenia, gdy Super lub Alt puszczono przed Spacją.
   - Przytrzymany skrót się powtarza i nie może zacząć nowego nagrania.
   - Kliknięcie pigułki zawsze zatrzymuje nagranie.
   - Wklejanie czeka, aż użytkownik puści Super i Alt. W terminalu używa Ctrl+Shift+V.
   - Podyktowany tekst zostaje w schowku i trafia do historii, zanim program spróbuje go wkleić.
   - Pigułka nigdy nie zabiera fokusu, a poza jej kształtem kliknięcia trafiają do okna pod spodem.
4. **Bez npm i frameworka, o ile się da.** Interfejs to statyczny HTML/CSS/JS. Jeśli uznasz, że framework jest potrzebny, uzasadnij to i zapytaj.
5. **Licencje.** Gwarek ma licencję MIT. Pigułka i ptak pochodzą z Myny (MIT): zachowaj notę w `NOTICE.md`. Hyperbox jest na GPL-3.0: podpatruj zachowanie, ale **nie kopiuj z niego kodu, tekstów ani grafik**.

## Etap 1: propozycja (bez pisania kodu aplikacji)

Przygotuj i pokaż użytkownikowi:

**Decyzja użytkownika: główne okno to panel** (Start ze statystykami i ostatnimi tekstami, Słownik, Styl, Ustawienia). Okno historii staje się częścią Startu. Inspiracją jest panel Myny, ale kolory, ikony i układ mają być własne.

**A. Dwa wyraźnie różne kierunki wizualne** jako klikalne makiety HTML poza kodem aplikacji (`docs/design/`). Każdy pokazuje pigułkę we wszystkich stanach, historię, ustawienia, pierwsze uruchomienie i powiadomienie o aktualizacji, w motywie jasnym i ciemnym. Wskaż, który polecasz i dlaczego.

Wskazówki:
- Projektuj wokół pracy: użytkownik patrzy na program przez ułamek sekundy, w trakcie robienia czegoś innego. Pigułka ma jednoznacznie mówić, czy słucha, czy pisze i czy się udało.
- Ptak i nazwa zostają. To charakter tego programu, ale ma być smaczny, nie dziecinny.
- Unikaj typowego „wyglądu AI”: fioletowych gradientów, szkła wszędzie, siatek jednakowych kart, emoji zamiast ikon, liczb bez znaczenia.
- Zielony znaczek „gotowe” nie dowodzi dziś, że tekst trafił do okna (pojawia się też bez aktywnego pola). Zaproponuj uczciwy komunikat, np. „Tekst jest też w schowku”.
- Zaplanuj stany puste, błędy, długie teksty, obsługę klawiaturą, kontrast WCAG AA i ograniczenie animacji.

**B. Listę 5–7 funkcji**, od najbardziej wartościowej. Przy każdej: jaki problem rozwiązuje, wpływ na szybkość i prywatność, koszt (mały/średni/duży), ryzyko. Zaznacz, które polecasz teraz, a które odradzasz. Kandydaci do oceny, nie lista do wykonania:
- okno ustawień: skrót, mikrofon z podglądem poziomu, czas ciszy, autostart, motyw;
- pierwsze uruchomienie: zgody GNOME, test mikrofonu, pierwsze dyktowanie;
- własny słownik nazw i terminów oraz poprawki z historii;
- polskie reguły tekstu: usuwanie „yyy”, powtórzeń, komendy „nowa linia” i „kropka”;
- „wklej ostatnie” osobnym skrótem;
- snippety głosowe (krótkie hasło wstawia dłuższy tekst);
- ustawienia zależne od programu (np. bez kropki na końcu w komunikatorze);
- automatyczne kasowanie historii po wybranym czasie i tryb prywatny bez zapisu.

**C. Plan aktualizacji** według etapu 3.

**Zatrzymaj się tutaj i poczekaj na wybór użytkownika.** Nie zakładaj zgody.

## Etap 2: redesign i wybrane funkcje

- Zacznij od wspólnych zmiennych CSS (kolory, odstępy, pismo, ruch). Pigułka i okna mają wyglądać jak jeden program.
- Wprowadzaj zmiany małymi krokami. Po każdym aplikacja się buduje i działa.
- Ustawienia zapisuj w pliku w katalogu konfiguracji użytkownika. Flagi z terminala dalej działają i mają pierwszeństwo.
- Istniejąca historia i zapamiętane zgody GNOME muszą przetrwać zmianę.

## Etap 3: autoaktualizacja

### Jak ma to wyglądać
Wzór zachowania: https://github.com/daedlock/hyperbox (`crates/app/src/updates.rs`, `crates/app/qml/UpdateStatus.qml`, `docs/adr/0017-distribution-and-updates.md`). Hyperbox używa Velopacka i GitHub Releases, sprawdza po ok. 10 s od startu i co 6 godzin, pobiera w tle i podmienia wersję przy zamknięciu albo po „Restart to update”.

**Decyzja użytkownika (nie pytaj o nią ponownie):** program sam sprawdza, czy jest nowsza wersja, a instaluje dopiero po jednym kliknięciu. Bez kliknięcia niczego nie podmienia. Pobieranie w tle (punkt 2) też jest uzgodnione.

Dla Gwarka:
1. **Sprawdzanie:** ok. 10 s po starcie, potem co 6 godzin i po wybudzeniu komputera. Brak internetu nie pokazuje błędu.
2. **Pobieranie w tle:** nowa wersja pobiera się i przechodzi sprawdzenie podpisu, zanim użytkownik cokolwiek zobaczy. Dzięki temu po kliknięciu zostaje tylko podmiana i restart. Cel: kilka sekund. Na połączeniu taryfowym nie pobieraj w tle; wtedy kliknięcie pobiera z paskiem postępu.
3. **Powiadomienie systemowe** (Gwarek zwykle nie ma otwartego okna): „Gwarek 0.2.0 jest gotowy”, jedno zdanie o nowościach, przyciski „Zaktualizuj” i „Później”. Pokazuj je raz na wersję, nie przy każdym sprawdzeniu.
4. **Stałe miejsce, gdy powiadomienie zniknie:** pozycja „Zaktualizuj do 0.2.0” na górze menu ikony i dyskretny pasek w oknie historii i ustawień. Pigułka nie pokazuje aktualizacji: służy tylko do dyktowania.
5. **„Zaktualizuj”** od razu podmienia wersję i uruchamia program ponownie, bez dodatkowych pytań. Potem krótkie „Zaktualizowano do 0.2.0” z odnośnikiem „Co nowego”.
6. **„Później”** ucisza powiadomienie o tej wersji. Pozycja w menu zostaje.
7. **Nigdy nie przerywaj dyktowania.** Powiadomienie i restart czekają, aż nic się nie nagrywa, nie rozpoznaje i nie wkleja. Pobieranie w tle nie może spowalniać rozpoznawania: wstrzymaj je na czas dyktowania.
8. **Ustawienia:** numer wersji, „Sprawdź teraz”, ostatnie sprawdzenie, wyłącznik automatycznego sprawdzania.
9. **Bezpieczny powrót:** zachowaj poprzednią wersję, dopóki nowa nie uruchomi się poprawnie. Nieudana aktualizacja nie może zostawić użytkownika bez działającego programu.

### Technika
- Domyślna propozycja: oficjalna wtyczka `tauri-plugin-updater` i statyczny `latest.json` w GitHub Releases. Podpis jest obowiązkowy. Porównaj ją krótko z Velopackiem: ma paczki różnicowe, których dokumentacja wtyczki Tauri nie wymienia. Sprawdź aktualną dokumentację, nie polegaj na pamięci.
- Na Linuksie zacznij od **AppImage**, bo nie powinien wymagać hasła administratora. Teraz w `tauri.conf.json` jest tylko `deb`.
- **Pułapka:** `register_as` w `desktop.rs` wpisuje do pliku `.desktop` ścieżkę z `current_exe()`. W AppImage to tymczasowy katalog, który znika. Użyj `$APPIMAGE`. Nazwa pliku i identyfikator `dev.gwarek.Gwarek` muszą zostać, bo inaczej portale GNOME odmówią dostępu.
- Program uruchamia `pw-record`, `pw-dump`, `stdbuf` i `wl-copy`. Sprawdź, czy działają z AppImage; gdy ich brakuje, pokaż zrozumiały komunikat.
- Po aktualizacji sprawdź, czy skrót, zgoda na wklejanie, blokada drugiej kopii i autostart dalej działają.
- **Model (ok. 640 MB) nie może być częścią aktualizacji.** Zostaje w `~/.local/share/gwarek/models`. Dodaj pobieranie przy pierwszym uruchomieniu: postęp, wznawianie, suma kontrolna, sprawdzenie wolnego miejsca. Zachowaj wymagane podanie autorów (CC-BY-4.0).
- Klucz prywatny podpisu nigdy nie trafia do repozytorium ani do logów. Powiedz użytkownikowi, że musi mieć jego kopię: bez niej nie wyda aktualizacji dla zainstalowanych programów.
- Przygotuj GitHub Actions: tag `v*` buduje, testuje, podpisuje i tworzy **szkic** wydania. Publikuje człowiek.

### Gdzie są wydania
- Kod, strona i wydania są w publicznym repozytorium https://github.com/pjadanowski/gwarek.

## Bez zgody użytkownika nie wolno

- zakładać ani publikować repozytorium, robić push, tworzyć tagów i wydań;
- generować właściwego klucza podpisu (do testów użyj osobnego, tymczasowego);
- włączać usług w chmurze ani wysyłać dokąd nagrań i tekstów;
- nagrywać mikrofonu użytkownika, zamykać jego uruchomionego Gwarka ani usuwać jego historii, modeli i ustawień.

## Sprawdzenie

- `cargo test --release --workspace` i kompilacja bez ostrzeżeń.
- Prawdziwa aplikacja w odizolowanym `gnome-shell --headless`, z osobnym `HOME` i `XDG_RUNTIME_DIR`, nagraniem zamiast mikrofonu (podstawiony `pw-record`) i symulowanymi klawiszami. Dodaj ten test do projektu, żeby dało się go powtarzać. Obejmij wszystkie kolejności puszczania klawiszy, stuknięcie, długie trzymanie, zatrzymanie kliknięciem, wklejanie do edytora i terminala oraz schowek.
- Zrzuty każdego ekranu w obu motywach. Obejrzyj je i popraw, co wygląda źle.
- Aktualizacja od początku do końca na lokalnym serwerze: wersja 0.1.0 aktualizuje się do 0.1.1. Osobno: zły podpis, przerwane pobieranie, brak miejsca, brak internetu, aktualizacja w trakcie dyktowania. Historia i ustawienia mają zostać.
- Na końcu napisz, co sprawdziłeś, a czego nie. Prawdziwą klawiaturę, głos i mikrofon może sprawdzić tylko użytkownik: daj mu krótką listę kroków.

Etap 1 jest zrobiony: `docs/design/PROPOZYCJA.md` i makiety w `docs/design/index.html`. Etap 2 też (okno A, pigułka B, pięć funkcji z listy „teraz”). Etap 3 też, z jednym plikiem zamiast AppImage (powody w `PLAN.md`).
