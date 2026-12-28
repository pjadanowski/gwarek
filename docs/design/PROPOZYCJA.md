# Etap 1: propozycja redesignu

Makiety: otwórz `index.html` w przeglądarce. Pasek na samej górze przełącza kierunek, ekran i motyw; nie jest częścią programu. Dane są przykładowe.

## Kierunki

| | A: Panel boczny | B: Ostatnie słowo |
|---|---|---|
| Układ | menu z lewej, statystyki, lista tekstów | menu u góry, ostatni tekst dużym pismem, niżej reszta |
| Charakter | spokojny, ciemna morska zieleń i pomarańcz | odważny, dużo żółtego i czerń |
| Pigułka | zawsze ciemna, stan mówi ikona i ruch | cała zmienia kolor: żółta słucha, zielona gotowe, czerwona błąd |
| Mocna strona | bliżej wzoru z Myny, łatwo dołożyć zakładki | najszybciej odzyskać to, co się przed chwilą powiedziało |
| Słaba strona | ostatni tekst jest dopiero pod statystykami | duża żółta plama nie każdemu się spodoba |

**Rekomendacja: A z pigułką z B.** Okno ma być spokojne, a pigułkę widać kątem oka, więc kolor całej pigułki mówi więcej niż mała ikona.

Ptak zachowuje kształt z Myny (MIT), ale ma barwy prawdziwego gwarka: czarny z zielonym połyskiem, pomarańczowy dziób, żółte płaty przy oku.

## Skąd liczby w panelu

- Słowa, tempo i zaoszczędzony czas da się policzyć z obecnej historii (tekst, data, długość nagrania). Oszczędność zakłada pisanie 40 słów na minutę; to musi być widoczne w podpowiedzi.
- Usunięcie tekstów zmniejszy statystyki, chyba że sumy dzienne zapisze się osobno, bez treści. Polecam sumy dzienne.
- „Czekanie na tekst” wymaga dopisania zmierzonego czasu do historii.
- Nie ma nazw programów przy tekstach (Slack, Chrome), jak w Mynie: Wayland nie podaje aktywnego okna, a obejście przez dostępność działa tylko dla części programów.
- Nie ma serii dni z rzędu: niczego nie ułatwia.

## Funkcje

| # | Funkcja | Co daje | Szybkość i prywatność | Koszt | Ryzyko | Ocena |
|---|---|---|---|---|---|---|
| 1 | Ustawienia | skrót, mikrofon, cisza, autostart bez terminala | bez wpływu | średni | zmiana skrótu idzie przez okno GNOME | teraz |
| 2 | Pierwsze uruchomienie | model, zgody i mikrofon krok po kroku; potrzebne, by dać program komuś innemu | pobranie modelu, poza tym lokalnie | średni | przerwane pobieranie | teraz |
| 3 | Słownik | poprawne nazwy własne | zamiana tekstu po rozpoznaniu, koszt pomijalny; zmierzyć | mały | odmiana słów: „Profilinkera” wymaga osobnej reguły | teraz |
| 4 | Styl | bez „yyy” i powtórzeń, „nowa linia” | jak wyżej | mały | może usunąć celowe powtórzenie („bardzo bardzo”), dlatego każda reguła ma wyłącznik | teraz |
| 5 | Kasowanie historii po czasie | mniej prywatnych tekstów na dysku | na plus dla prywatności | mały | utrata tekstu, więc domyślnie wyłączone | teraz |
| 6 | „Wklej ostatnie” skrótem | ratunek, gdy kursor był w złym miejscu | bez wpływu | mały | kolejny skrót do zgody w GNOME | później |
| 7 | Snippety głosowe | hasło wstawia dłuższy tekst | jak słownik | średni | przypadkowe wywołanie | później |

Odradzam na razie ustawienia zależne od programu (ten sam powód co przy nazwach programów) oraz poprawianie tekstu przez AI w chmurze (wolniej i mniej prywatnie).

## Aktualizacje

1. Kod prywatny; gotowe wersje i `latest.json` w osobnym publicznym repozytorium.
2. Jeden plik AppImage, podpisany. Wtyczka `tauri-plugin-updater`; przed wdrożeniem krótkie porównanie z Velopackiem.
3. Sprawdzanie po starcie i co 6 godzin, pobieranie w tle, instalacja po jednym kliknięciu.
4. Powiadomienie rysuje GNOME, więc jego wygląd w makiecie jest przybliżony.
5. Klucz podpisu i repozytorium powstaną dopiero po osobnej zgodzie.

Kroje w makietach: Figtree (A) i Schibsted Grotesk (B), oba na licencji OFL z Google Fonts. Wybrany trzeba dopisać do `NOTICE.md` razem z tekstem licencji.
