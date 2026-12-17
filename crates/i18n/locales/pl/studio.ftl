## Menus
menu-file = Plik
menu-edit = Edycja
menu-insert = Wstaw
menu-arrange = Układ
menu-label = Etykieta
menu-data = Dane
menu-view = Widok
menu-print = Drukowanie
menu-language = Język

## Commands (cmd-<id> with dots and underscores as dashes)
cmd-doc-new = Nowa etykieta…
cmd-doc-open = Otwórz…
cmd-doc-save = Zapisz
cmd-doc-close = Zamknij
cmd-doc-set-label = Ustawienia etykiety
cmd-doc-check = Sprawdź etykietę
cmd-element-add-text = Tekst
cmd-element-add-barcode = Kod kreskowy
cmd-element-add-code2d = Kod QR / 2D
cmd-element-add-image = Obraz…
cmd-element-add-pdf-page = Strona PDF…
cmd-element-add-rect = Prostokąt
cmd-element-add-ellipse = Elipsa
cmd-element-add-line = Linia
cmd-element-delete = Usuń
cmd-element-duplicate = Duplikuj
cmd-element-reorder = Przesuń na wierzch
cmd-history-undo = Cofnij
cmd-history-redo = Ponów
cmd-render-preview = Podgląd wydruku
cmd-print-submit = Drukuj…
cmd-data-attach-csv = Dołącz plik CSV…
cmd-data-attach-xlsx = Dołącz arkusz kalkulacyjny…
cmd-data-attach-vcard = Dołącz kontakty (vCard)…
cmd-data-detach = Usuń dane
cmd-data-set-serial = Dodaj numer seryjny
cmd-device-scan = Znajdź drukarki
cmd-selection-set = Zaznacz wszystko

## Actions
action-select-all = Zaznacz wszystko
action-zoom-in = Powiększ
action-zoom-out = Pomniejsz
action-zoom-fit = Dopasuj do okna
action-about = Labely – informacje
action-allow-agent-print = Zezwalaj agentom na drukowanie
action-run-check = Sprawdź
action-scan = Skanuj
action-status = Stan
action-connect = Połącz
action-disconnect = Rozłącz
action-create = Utwórz
action-cancel = Anuluj
action-print = Drukuj
action-close = Zamknij

## Panels
panel-layers = Warstwy
panel-properties = Właściwości
panel-check = Sprawdzanie
panel-printers = Drukarki
panel-preview = Podgląd wydruku
panel-data = Dane
action-insert-date = Data
action-insert-time = Godzina
action-insert-serial = Numer seryjny
action-insert-code-from-image = Kod z obrazu…
status-no-code-found = Na obrazie nie znaleziono kodu kreskowego ani kodu QR.
props-table = Tabela
table-row = Wiersz
table-column = Kolumna
table-insert-row = + Wiersz
table-delete-row = − Wiersz
table-insert-column = + Kolumna
table-delete-column = − Kolumna
table-merge-right = Scal w prawo
table-merge-down = Scal w dół
table-split = Podziel
table-bold = Pogrubienie
cmd-element-add-table = Tabela
cmd-element-add-icon = Ikona
cmd-element-add-border = Obramowanie
kind-table = Tabela
kind-icon = Ikona
kind-border = Obramowanie
layer-toggle-visible = Pokaż lub ukryj
layer-toggle-lock = Zablokuj lub odblokuj
layer-front = Przesuń na wierzch
layer-forward = Przesuń do przodu
layer-backward = Przesuń do tyłu
layer-back = Przesuń na spód

## Element kinds
kind-text = Tekst
kind-barcode = Kod kreskowy
kind-code2d = Kod 2D
kind-image = Obraz
kind-rect = Prostokąt
kind-ellipse = Elipsa
kind-line = Linia

## Properties
props-multiple = { $count ->
    [one] Zaznaczono { $count } element
    [few] Zaznaczono { $count } elementy
    [many] Zaznaczono { $count } elementów
   *[other] Zaznaczono { $count } elementu
}
props-frame = Położenie i rozmiar
props-content = Zawartość
props-label = Etykieta
prop-name = Nazwa
prop-x-mm = X
prop-y-mm = Y
prop-width-mm = Szerokość
prop-height-mm = Wysokość
prop-rotation-deg = Obrót (°)
prop-locked = Zablokowany
prop-hidden = Ukryty
prop-hide-when-empty = Ukryj, gdy pusty
prop-hide-when-empty-hint = Pomijany na etykietach, na których jego dane są puste
prop-ink = Kolor druku
ink-black = Czarny
ink-red = Czerwony
prop-flip-h = Odbij w poziomie
prop-flip-v = Odbij w pionie
prop-corner-radius-mm = Promień narożnika
prop-media = Rodzaj papieru
prop-fit-length = Dopasuj długość do zawartości
prop-fit-length-hint = Każda etykieta jest tak długa jak jej zawartość
prop-fit-min = Najkrótsza etykieta
prop-fit-max = Najdłuższa etykieta
prop-fit-margin = Margines za zawartością
prop-tail = Ogonek na kabel
prop-tail-hint = Niezadrukowany koniec etykiety, który owija się wokół kabla i pozostaje pusty
prop-tail-length = Długość ogonka
prop-tail-side = Strona ogonka
prop-density = Gęstość druku
prop-printer-model = Model drukarki
model-none = (brak)

## Check and printers
check-not-run = Jeszcze nie sprawdzono.
check-clean = Nie znaleziono problemów.
printers-none = Brak drukarek. Wyszukaj je albo wpisz adres w oknie drukowania.
print-printer = Drukarka
print-copies = Kopie
print-density-default = 0 = domyślna dla modelu

## Status
status-elements = { $count ->
    [one] { $count } element
    [few] { $count } elementy
    [many] { $count } elementów
   *[other] { $count } elementu
}
status-saved = Zapisano.
status-printed = Wysłano do drukarki.
status-no-dialogs = Okna wyboru plików nie są tu dostępne.
mcp-on-hint = Agenci mogą się połączyć poleceniem `labely mcp`.
mcp-off = MCP wyłączony
mcp-failed = Nie udało się uruchomić serwera MCP: { $error }

## Misc
welcome-text = Projektuj i drukuj etykiety. Bez konta, bez chmury.
default-text = Tekst
about-version = Wersja
about-text = Wolne i otwarte oprogramowanie (MIT OR Apache-2.0). Działa offline.

## Data
data-none = Brak dołączonych danych. Każdy wiersz pliku CSV lub arkusza drukuje się jako jedna etykieta.
data-records = { $count ->
    [one] { $count } rekord
    [few] { $count } rekordy
    [many] { $count } rekordów
   *[other] { $count } rekordu
}
data-record = Rekord
action-bind = Powiąż
action-bind-hint = Powiąż zaznaczony tekst, kod kreskowy lub kod 2D z tą kolumną
data-serials = Numery seryjne
serial-start = Początek
serial-step = Krok
serial-digits = Cyfry
serial-prefix = Przedrostek
serial-suffix = Przyrostek
serial-kind = Format
serial-kind-decimal = Liczby
serial-kind-hex-upper = Szesnastkowo (A–F)
serial-kind-hex-lower = Szesnastkowo (a–f)
serial-kind-alpha-upper = Litery (A–Z)
serial-kind-alpha-lower = Litery (a–z)
serial-restart = Zaczynaj od nowa dla każdego rekordu
serial-restart-hint = Kopie rekordu są numerowane od wartości początkowej. Następny rekord zaczyna od nowa.
print-records = Rekordy
print-records-hint = Na przykład 1,3,5-7. Puste pole drukuje wszystkie rekordy.
print-count = Etykiety
print-offset = Przesunięcie
print-offset-x = X
print-offset-y = Y
print-mirror = Odbicie lustrzane (nośnik przezroczysty lub termotransferowy)
print-rotate-180 = Obróć o 180° (odwrotny kierunek wydruku)
print-grayscale = Skala szarości
print-grayscale-hint = Drukuj zdjęcia i cienie w 16 odcieniach szarości zamiast punktów
print-cut = Cięcie
print-cut-default = Domyślne dla drukarki
print-cut-none = Bez cięcia
print-cut-partial = Cięcie częściowe
print-cut-full = Cięcie pełne
print-cut-half = Półcięcie
print-cut-hint = Co robi obcinarka po każdej etykiecie
menu-align = Wyrównaj
align-left = Lewe krawędzie
align-center = Środki w poziomie
align-right = Prawe krawędzie
align-top = Górne krawędzie
align-middle = Środki w pionie
align-bottom = Dolne krawędzie
distribute-horizontal = Rozłóż w poziomie
distribute-vertical = Rozłóż w pionie
action-snap = Przyciągaj do linii pomocniczych
action-show-grid = Pokaż siatkę
prop-grid-mm = Siatka (mm)
menu-label-color = Kolor etykiety
color-white = Biały
color-yellow = Żółty
color-pink = Różowy
color-blue = Niebieski
color-green = Zielony
color-transparent = Przezroczysty
cmd-element-group = Grupuj
cmd-element-ungroup = Rozgrupuj
cmd-element-lock = Zablokuj / odblokuj

## Templates and export
cmd-template-new = Nowa z szablonu…
cmd-template-save = Zapisz jako szablon…
cmd-export-png = Eksportuj PNG…
cmd-export-pdf = Eksportuj PDF…
cmd-data-attach-images = Dołącz obrazy…
action-save = Zapisz
templates-title = Szablony
templates-search = Szukaj
templates-starters = Gotowe szablony
templates-mine = Moje szablony
templates-new-folder = Nowy folder
templates-rename-folder = Zmień nazwę
templates-delete-folder = Usuń folder
templates-empty = Nie ma tu jeszcze szablonów. Zapisz etykietę poleceniem Plik > Zapisz jako szablon.
templates-pick = Wybierz szablon; dwukrotne kliknięcie go otwiera.
templates-open = Otwórz
templates-duplicate = Duplikuj
templates-rename = Zmień nazwę
templates-move-to = Przenieś do…
templates-delete = Usuń
templates-folder = Folder
templates-exists = Szablon o tej nazwie już istnieje.
templates-replace = Zastąp
status-template-saved = Zapisano jako szablon.
status-exported = Wyeksportowano.
template-name-badge = Identyfikator
template-price-tag = Cenówka
template-asset-tag = Etykieta inwentarzowa
template-address = Adres
template-qr-link = Link QR
template-storage-box = Pudełko do przechowywania
template-jar = Słoik
template-cable-flag = Flaga na kabel
template-wifi = Wi-Fi
template-shipping = Wysyłka
template-spice = Przyprawa
template-freezer-bag = Woreczek do zamrażania
template-leftovers = Resztki z obiadu
template-meal-prep = Posiłki na zapas
template-pantry-bin = Pojemnik w spiżarni
template-bake-sale = Kiermasz ciast
template-allergens = Alergeny
template-opened-on = Data otwarcia
template-recipe-qr = Przepis QR
template-file-folder = Teczka na dokumenty
template-binder-spine = Grzbiet segregatora
template-shelf-label = Etykieta na półkę
template-desk-name = Wizytówka na biurko
template-inventory-bin = Pojemnik magazynowy
template-key-tag = Zawieszka na klucze
template-return-to-owner = Zwrot do właściciela
template-cable-wrap = Opaska na kabel
template-patch-panel = Panel krosowy
template-power-adapter = Zasilacz
template-network-port = Port sieciowy
template-breaker-panel = Rozdzielnica
template-server-rack = Szafa serwerowa
template-charger = Ładowarka
template-outlet = Gniazdko
template-return-address = Adres zwrotny
template-contact-address = Adres z kontaktów
template-fragile = Ostrożnie, kruche
template-this-way-up = Tą stroną do góry
template-keep-cold = Przechowywać w chłodzie
template-parcel-contents = Zawartość paczki
template-box-of = Pudełko z…
template-moving-box = Karton przeprowadzkowy
template-order-tracking = Śledzenie zamówienia
template-conference-badge = Identyfikator konferencyjny
template-table-number = Numer stolika
template-place-card = Winietka
template-gift-tag = Zawieszka na prezent
template-party-favor = Upominek dla gości
template-raffle-ticket = Los na loterię
template-wedding-favor = Upominek weselny
template-coat-check = Numerek do szatni
template-category-kitchen = Kuchnia
template-category-office = Biuro
template-category-cables = Kable
template-category-shipping = Wysyłka
template-category-events = Wydarzenia
templates-category-all = Wszystkie
templates-fits = Pasuje do rolki

## Print queue and history
cmd-job-history = Historia drukowania…
panel-jobs = Zadania drukowania
jobs-none = Brak zadań drukowania.
jobs-paused = Kolejka jest wstrzymana: zadania czekają.
job-queued = w kolejce
job-printing = drukowanie
job-done = gotowe
job-failed = błąd
job-cancelled = anulowane
action-pause = Wstrzymaj
action-resume = Wznów
action-clear-finished = Usuń zakończone
action-clear-history = Wyczyść historię
history-title = Historia drukowania
history-empty = Nic jeszcze nie wydrukowano.
history-pages = { $count ->
    [one] { $count } strona
    [few] { $count } strony
    [many] { $count } stron
   *[other] { $count } strony
}
status-queued = Dodano do kolejki drukowania.
status-print-stale = Nie wydrukowano: zanim drukarka się połączyła, etykieta została zmieniona, zamknięta lub nie była już na wierzchu. Sprawdź ją i wydrukuj ponownie.
status-job-done = Wydrukowano: { $name }

## Label paper and printer settings
cmd-paper-list = Papier na etykiety…
cmd-paper-detect = Wykryj włożony papier
cmd-device-calibrate = Ustawienia i kalibracja drukarki…
media-gap = Etykiety z przerwami
media-black-mark = Czarny znacznik
media-continuous = Rolka ciągła
media-transparent = Przezroczysty
papers-title = Papier na etykiety
papers-search = Szukaj
papers-fitting = Tylko papier pasujący do drukarki
papers-none = Brak pasującego papieru.
papers-use = Użyj
papers-link = Powiąż
papers-link-button = Powiąż z papierem…
papers-link-hint = Wybierz papier dla RFID { $barcode } albo dodaj go poniżej.
papers-add = Dodaj własny papier
papers-add-button = Dodaj papier
paper-loaded = Włożony: { $name } (pozostało: { $count })
paper-mismatch = Etykieta ma inny rozmiar lub rodzaj.
action-auto-apply-paper = Automatycznie używaj wykrytego papieru
action-auto-apply-paper-hint = Gdy rolka zostanie rozpoznana, ustaw jej papier dla etykiety bez pytania.
status-paper-applied = Ustawiono etykietę na włożony papier: { $name }
paper-unknown = Włożono nieznany papier (RFID { $barcode }, pozostało: { $count }).
device-title = Ustawienia drukarki
device-auto-off = Wyłącz po
auto-off-1 = 15 minutach
auto-off-2 = 30 minutach
auto-off-3 = 45 minutach
auto-off-4 = 60 minutach
device-sound-power = Sygnał włączenia
device-sound-bluetooth = Sygnał Bluetooth
device-unsupported = nieobsługiwane
device-calibrate = Kalibruj papier
device-calibrate-hint = Drukarka przesuwa etykiety, aż znajdzie krawędź etykiety. Zrób to po włożeniu nowego rodzaju papieru.
device-calibrate-button = Kalibruj
action-printer-settings = Ustawienia…
status-paper-linked = Powiązano papier z tagiem RFID.
status-settings-saved = Zapisano ustawienia drukarki.
status-calibrated = Kalibracja zakończona.
status-pick-printer = Najpierw podłącz drukarkę albo wybierz ją w panelu drukarek.
status-no-rfid = Drukarka nie zgłasza papieru z RFID.
status-scanning = Szukanie drukarek…
status-connecting = Łączenie z { $address }…
status-reading-printer = Odczytywanie drukarki…
status-exporting = Eksportowanie…
status-disconnecting = Rozłączanie z { $address }…
status-calibrating = Kalibrowanie papieru…
status-saving-settings = Zapisywanie ustawień drukarki…
status-reading-pdf = Odczytywanie pliku PDF…
status-adding-image = Dodawanie obrazu…

## Shell (slice 3.6b)
cmd-doc-rotate-label = Obróć papier etykiety
menu-recent = Otwórz ostatnie
action-clear-recent = Wyczyść listę
status-recent-missing = { $path } już nie istnieje; usunięto z listy ostatnich.
drop-hint-image = Upuść, aby dodać obraz
drop-hint-open = Upuść, aby otworzyć
drop-hint-data = Upuść, aby dołączyć dane
drop-hint-unsupported = Labely nie może użyć tego pliku
status-drop-unsupported = Labely nie może użyć pliku { $name }.
status-drop-needs-editor = Otwórz etykietę do edycji, aby dodać { $name }.
close-title = Niezapisane zmiany
close-unsaved = Zapisać zmiany w „{ $name }” przed zamknięciem?
action-discard = Nie zapisuj
quit-jobs-title = Zadania drukowania są jeszcze w toku
quit-jobs-text = Jeśli zakończysz teraz, niedokończone zadania drukowania zostaną przerwane.
quit-export-text = Labely zamknie się po zakończeniu eksportu.
action-quit = Zakończ mimo to
recover-title = Przywrócić niezapisane dokumenty?
recover-text = Ostatnim razem aplikacja Labely nie została poprawnie zamknięta. Te dokumenty miały niezapisane zmiany:
recover-restore = Przywróć
recover-discard = Odrzuć
status-recovery-skipped = Pominięto kopię odzyskiwania, której nie udało się odczytać: { $path }
app-menu-services = Usługi
app-menu-hide = Ukryj Labely
app-menu-hide-others = Ukryj pozostałe
app-menu-show-all = Pokaż wszystkie
app-menu-quit = Zakończ Labely
action-copy = Kopiuj
action-cut = Wytnij
action-paste = Wklej
action-show-rulers = Linijki
menu-units = Jednostki
units-mm = Milimetry
units-inch = Cale
settings-theme = Wygląd
theme-system = Systemowy
theme-light = Jasny
theme-dark = Ciemny

## Text and data (3.6c)
cmd-element-mirror = Kopia lustrzana (lewo–prawo)
action-mirror-vertical = Kopia lustrzana (góra–dół)
props-mirror-of = Kopia lustrzana elementu { $id }
action-unlink = Odłącz
props-style-selection = Zaznaczenie
props-style-selection-hint = Zaznacz fragment tekstu powyżej, a potem nadaj mu styl
action-clear-styles = Wyczyść style
props-crop = Kadrowanie
crop-left = Z lewej
crop-right = Z prawej
crop-top = Z góry
crop-bottom = Z dołu
action-reset-crop = Resetuj kadrowanie
data-drag-hint = Przeciągnij kolumnę na element, aby go powiązać, albo na puste miejsce, aby utworzyć nowy tekst.
action-add-from-column = Dodaj element powiązany z tą kolumną
action-save-as = Zapisz jako…
action-add-font = Dodaj plik czcionki…
cmd-font-add = Dodaj plik czcionki
status-font-added = Dodano czcionkę: { $fonts }
prop-line-style = styl linii
line-solid = Ciągła
line-dashed = Kreskowana
line-dotted = Kropkowana
table-clear = Wyczyść tekst
table-clear-hint = Opróżnia każdą komórkę; style zostają
table-cell-align = Wyrównanie komórki
table-align-default = Domyślne tabeli
halign-left = Do lewej
halign-center = Do środka
halign-right = Do prawej
halign-justify = Wyjustuj
table-cell-size = Rozmiar czcionki komórki
table-cell-invert = Biały na czarnym
table-row-height = Wysokość wiersza
table-column-width = Szerokość kolumny
table-weight-hint = Względem pozostałych wierszy lub kolumn
print-copies-column = Liczba kopii z kolumny
print-copies-column-none = Tyle samo dla każdego rekordu
print-copies-column-hint = Kolumna z liczbą kopii każdego rekordu
print-preview = Podgląd (jak na wydruku)
print-ask = Uzupełnij przed drukowaniem
print-ask-hint = Tylko dla tego wydruku. Etykieta nie zostanie zmieniona.
# Operator screen: a document opened for printing (ADR-0058)
operator-open = Otwórz do drukowania…
operator-open-file = Otwórz do drukowania
operator-title = Otwarto do drukowania
operator-subtitle = Uzupełnij pola, ustaw liczbę i drukuj. Tutaj nie można edytować etykiety.
operator-nothing = Ta etykieta nie ma nic do uzupełnienia. Ustaw liczbę i drukuj.
operator-edit = Edytuj szablon…
operator-edit-title = Edytować szablon?
operator-edit-text = Otworzy się edytor i będzie można zmienić etykietę. Zmiany trafią do pliku dopiero po zapisaniu. To ochrona przed przypadkowymi zmianami, a nie blokada.
operator-edit-confirm = Edytuj szablon
data-sheet = Arkusz
data-header-row = Pierwszy wiersz to nagłówek
data-header-row-hint = Wyłączone: pierwszy wiersz to dane, a kolumny nazywają się A, B, C…
device-battery = Bateria { $percent }%
device-lid-open = Pokrywa otwarta
device-no-paper = Brak etykiet
device-labels-left = Pozostało etykiet: { $left } z { $total }
device-firmware = Oprogramowanie { $version }
device-hardware = Sprzęt { $version }
device-serial = Nr seryjny { $serial }
connect-failed = Nie udało się połączyć z { $address }
connect-tip-power = Sprawdź, czy drukarka jest włączona; naciśnij jej przycisk, aby ją wybudzić.
connect-tip-other-app = Zamknij inne aplikacje, które mogą być z nią połączone (naraz może tylko jedna).
connect-tip-bt-permission = Zezwól aplikacji Labely na używanie Bluetooth (macOS: Ustawienia systemowe → Prywatność i ochrona → Bluetooth).
connect-tip-distance = Przysuń drukarkę bliżej komputera.
connect-tip-rescan = Wyszukaj ponownie: adres może się zmienić po ponownym uruchomieniu drukarki.
connect-tip-cable = Użyj kabla USB, który przesyła dane, a nie tylko zasilanie.
connect-tip-port = Spróbuj innego portu USB, a potem wyszukaj ponownie.
action-retry = Spróbuj ponownie
status-jobs = { $count ->
    [one] 1 zadanie drukowania
    [few] { $count } zadania drukowania
    [many] { $count } zadań drukowania
   *[other] { $count } zadania drukowania
}
panel-elements = Elementy
palette-hint = Kliknij, aby dodać, albo przeciągnij na etykietę

# Redesigned shell (design/labely-desktop.figcraft)
tab-home = Start
rail-insert = Dodaj
rail-layers = Warstwy
rail-data = Dane
rail-templates = Szablony
rail-settings = Ustawienia
inspector-element = Element
inspector-label = Etykieta
toolbar-print = Drukuj
layers-search = Szukaj warstw…
layers-hint = Prawy przycisk: kolejność · Shift+kliknięcie: dodaj do zaznaczenia
status-selected = Zaznaczono: { $count }
status-agents = Agenci mogą się połączyć: { $url }
canvas-paper = Zmień papier etykiety
home-greeting = Cześć!
home-title = Jaką etykietę dziś zrobimy?
home-search = Szukaj szablonów i etykiet…
home-new-title = Nowa etykieta
home-new-hint = Pusta etykieta w wybranym rozmiarze
home-template-title = Z szablonu
home-template-hint = Gotowe szablony i Twoje foldery
home-data-title = Etykiety z danych
home-data-hint = CSV lub Excel: jedna etykieta na wiersz
home-open-title = Otwórz…
home-open-hint = Plik .labely z tego komputera
home-quick-size = Szybki rozmiar:
home-custom-size = Własny…
home-starters = Szablony na start
home-own = Twoje szablony
home-all = Wszystkie
home-recent-empty = Tu pojawią się etykiety, które otworzysz lub zapiszesz.
home-agents-title = Współpracuje też z agentami
home-agents-text = Claude lub inny klient MCP może używać tych samych poleceń przez `labely mcp`; każdą zmianę widzisz na bieżąco.
home-printer-none = Brak podłączonej drukarki
home-printer-connected = Połączono
home-battery = Bateria
home-paper = Papier
home-settings = Ustawienia
home-language = Język
home-history = Historia
field-x = X
field-y = Y
field-width = Szer.
field-height = Wys.
field-size = Rozmiar
field-radius = R
action-rotate-quarter = Obróć o 90°
props-text = Tekst
prop-font = Czcionka
prop-fit = Dopasowanie do ramki
fit-none = Stały rozmiar
fit-shrink = Zmniejsz, aby zmieścić
fit-fill = Wypełnij ramkę
prop-bold = Pogrubienie
prop-italic = Kursywa
prop-underline = Podkreślenie
layer-front-short = Na wierzch
layer-forward-short = Do przodu
layer-backward-short = Do tyłu
layer-back-short = Na spód
orientation-landscape = Pozioma
orientation-portrait = Pionowa
props-grid-snap = Siatka i przyciąganie
check-count = { $count ->
    [one] 1 uwaga
    [few] { $count } uwagi
    [many] { $count } uwag
   *[other] { $count } uwagi
}
field-rotation = Obrót
field-grid = Krok
props-arrange = Kolejność
print-1bit = 1-bitowy
print-raster-caption = Tak, jak trafi na papier: { $dpi } dpi, czarno-biały
data-record-prev = Poprzedni rekord
data-record-next = Następny rekord
print-record-of = Rekord { $record } z { $count }
print-address = Adres drukarki
print-not-connected = Nie połączono; Labely połączy się przy drukowaniu
print-fewer = Mniej
print-more = Więcej
print-density-auto = Domyślna dla modelu
print-advanced = Przesunięcie, odbicie i obrót
print-check-ok = Sprawdzanie: brak problemów
print-labels = { $count ->
    [one] 1 etykieta
    [few] { $count } etykiety
    [many] { $count } etykiet
   *[other] { $count } etykiety
}
print-agents-note = Agenci mogą drukować tylko za Twoją zgodą.
print-agents-allowed = Agenci mogą teraz drukować.
action-print-n = { $count ->
    [one] Drukuj 1 etykietę
    [few] Drukuj { $count } etykiety
    [many] Drukuj { $count } etykiet
   *[other] Drukuj { $count } etykiety
}
data-bound = Powiązano
data-columns = { $count ->
    [one] 1 kolumna
    [few] { $count } kolumny
    [many] { $count } kolumn
   *[other] { $count } kolumny
}
data-columns-title = Kolumny
data-records-title = Rekordy
data-print-range = Drukuj:
data-find = Znajdź rekord…
data-find-hint = Wpisz lub zeskanuj wartość i naciśnij Enter, aby przejść do jej rekordu.
data-find-print = Drukuj rekord { $record }
templates-starters-short = Gotowe
templates-mine-short = Moje
props-barcode = Kod kreskowy
prop-symbology = Typ
prop-value = Wartość
barcode-valid = Poprawny · cyfra kontrolna: { $digit }
barcode-invalid = Nieprawidłowa długość lub cyfra kontrolna
prop-readable = Tekst czytelny
prop-text-place = Położenie tekstu
place-below = Pod kodem
place-above = Nad kodem
prop-text-size-pt = Rozmiar tekstu (pt)
prop-direction = Kierunek
prop-line-spacing = Interlinia
prop-letter-spacing-mm = Odstęp między literami
prop-wrap = Zawijaj wiersze
prop-invert = Odwróć kolory
prop-valign = Wyrównanie w pionie
prop-max-length-mm = Maksymalna długość
prop-stroke-mm = Grubość linii
prop-fill = Wypełnienie
prop-data = Zawartość
prop-keep-aspect = Zachowaj proporcje
prop-brightness = Jasność
prop-contrast = Kontrast
prop-dither = Rozpraszanie (dithering)
prop-threshold = Próg
prop-style = Styl
newdoc-size = Rozmiar
newdoc-orientation = Orientacja
newdoc-color = Kolor etykiety
newdoc-name-hint = Bez tytułu
newdoc-connected = Połączono: { $name }
newdoc-loaded = W drukarce jest papier { $width } × { $height } mm.
newdoc-use-size = Użyj tego rozmiaru
newdoc-read-paper = Odczytaj włożony papier
newdoc-from-template = Albo z szablonu…
export-title = Eksport
export-format = Format
export-resolution = Rozdzielczość
export-records = Rekordy
export-current = Bieżący rekord
export-all = Wszystkie ({ $count })
export-path = Zapisz w
export-path-hint = Wybierz plik…
export-browse = Wybierz plik
export-files = { $count ->
    [one] { $count } plik: { $first } … { $last }
    [few] { $count } pliki: { $first } … { $last }
    [many] { $count } plików: { $first } … { $last }
   *[other] { $count } pliku: { $first } … { $last }
}
export-action = Eksportuj
export-sheet = Arkusz etykiet
export-sheet-sub = Kilka etykiet na jednej stronie, do drukarki biurowej
export-sheet-page = Rozmiar strony
export-sheet-letter = US Letter
export-sheet-custom = Własny
export-sheet-page-width = Szerokość strony
export-sheet-page-height = Wysokość strony
export-sheet-rows = Wiersze
export-sheet-columns = Kolumny
export-sheet-auto = Automatycznie
export-sheet-centre = Wyśrodkuj na stronie
export-sheet-margin-top = Margines górny
export-sheet-margin-left = Margines lewy
export-sheet-gap-x = Odstęp między kolumnami
export-sheet-gap-y = Odstęp między wierszami
export-sheet-start = Zacznij od etykiety
export-sheet-start-sub = Pomija zużyte miejsca pierwszego arkusza
export-sheet-summary = Na arkusz: { $columns } × { $rows }
share-link = Udostępnij jako link
share-qr = Udostępnij jako kod QR
share-title = Udostępnij etykietę
share-sub = Link zawiera całą etykietę. Kto otworzy go w Labely, dostanie kopię.
share-copy = Kopiuj link
share-copied = Skopiowano link.
share-save-qr = Zapisz kod QR…
share-qr-saved = Zapisano kod QR.
share-no-qr = Link jest za długi na kod QR ({ $bytes } z maksymalnie { $limit } bajtów). Udostępnij zamiast tego link.
share-too-large = Etykieta jest za duża na link ({ $bytes } z maksymalnie { $limit } bajtów). Powiększają ją obrazy. Udostępnij zamiast tego plik .labely.
share-open-link = Otwórz link…
share-open-title = Otwórz link Labely
share-open-sub = Etykieta otworzy się jako nowy, niezapisany dokument.
share-open = Otwórz
share-opened = Otwarto z linku. Zapisz, aby go zachować.
history-subtitle = Każdy wydruk zostaje na tym komputerze; każdy można wydrukować ponownie.
history-progress = { $done } / { $total } etykiet
history-summary = Wydruki: { $count } · etykiety: { $labels }
history-col-label = Etykieta
history-col-time = Czas
history-col-printer = Drukarka
history-col-count = Liczba
history-col-state = Stan
history-reprint = Drukuj ponownie
history-continue = Kontynuuj
templates-subtitle = Gotowe szablony i Twoje foldery – dwukrotne kliknięcie otwiera szablon.
templates-default-folder = Domyślny
templates-count = { $count ->
    [one] 1 szablon
    [few] { $count } szablony
    [many] { $count } szablonów
   *[other] { $count } szablonu
}
printers-subtitle = Drukarki etykiet podłączone przez USB lub Bluetooth.
printers-search = Szukaj drukarek
printers-mine = Moje urządzenia
printers-none-connected = Brak podłączonej drukarki.
printers-connected = Połączone
printers-nearby = W pobliżu
printers-rescan = Szukaj…
printers-manual = Wpisz adres…
printers-manual-hint = Na przykład usb:/dev/cu.usbmodem1 lub ble:AA:BB:CC:DD:EE:FF
printers-model-auto = Automatycznie (NIIMBOT)
printers-model-hint = Model drukarki innej niż NIIMBOT. Drukarka USB lub sieciowa nie podaje swojego modelu.
printers-tip = Nie możesz jej znaleźć? Włącz drukarkę i podłącz ją przez USB albo zezwól na Bluetooth.
printers-battery = Bateria
printers-battery-note = Odśwież przyciskiem Stan
printers-paper = Papier
printers-paper-unknown = Jeszcze nie odczytano
printers-resolution = Rozdzielczość
printers-width = Obszar wydruku: { $mm } mm
printers-labels = Pozostało etykiet
printers-labels-of = z { $total }
printers-labels-unknown = Brak papieru z RFID
printers-agents = Agenci mogą drukować
printers-agents-hint = Klienci MCP mogą wysyłać zadania drukowania tylko wtedy, gdy to jest włączone.
printers-settings-hint = Automatyczne wyłączanie, sygnały dźwiękowe i kalibracja papieru.
settings-subtitle = Wszystkie ustawienia są przechowywane na tym komputerze.
settings-general = Ogólne
settings-appearance = Wygląd
settings-editor = Edytor
settings-agents = Agenci (MCP)
settings-about = Informacje
settings-language-hint = Język menu i paneli.
language-system = Język systemu
settings-grid-hint = Odstęp siatki na obszarze roboczym.
settings-mcp = Serwer MCP
settings-mcp-on = Działa
settings-address = Adres
settings-address-hint = Dostępny tylko z tego komputera.
settings-copy = Kopiuj
settings-roots = Dozwolone foldery
settings-roots-hint = Agenci mogą odczytywać i zapisywać pliki tylko tutaj, ale nigdy ukrytych plików ani własnych danych Labely.
settings-roots-add = Dodaj folder…
settings-roots-remove = Usuń { $path }
settings-roots-none = Brak dozwolonych folderów: agenci nie mogą odczytywać ani zapisywać plików.
settings-roots-fixed = Ustawiono przez `--agent-root` na czas tej sesji.
settings-about-more = Labely – informacje
settings-grid = Siatka

# PDF import dialog (ADR-0053)
pdf-title = Importuj stronę PDF
pdf-page-of = Strona { $page } z { $pages }
pdf-prev = Poprzednia strona
pdf-next = Następna strona
pdf-crop-hint = Przeciągnij po stronie, aby zaznaczyć część do zaimportowania.
pdf-selection = Zaznaczenie: { $width } × { $height } mm
pdf-import = Importuj

# GS1 fields (ADR-0056)
props-gs1 = Pola GS1
gs1-add = Dodaj pole
gs1-move-up = W górę
gs1-move-down = W dół
gs1-remove = Usuń pole
gs1-decimals = Miejsca po przecinku
gs1-valid = Poprawne dane GS1

## 2D code content helper (ADR-0060)
props-qr = Typ zawartości
qr-type = Typ
qr-kind-text = Tekst
qr-kind-url = Link
qr-kind-wifi = Wi-Fi
qr-kind-contact = Kontakt
qr-kind-email = E-mail
qr-kind-phone = Telefon
qr-kind-sms = SMS
qr-text = Tekst
qr-url = Adres strony
qr-ssid = Nazwa sieci
qr-password = Hasło
qr-security = Zabezpieczenia
qr-security-wpa = WPA
qr-security-wep = WEP
qr-security-nopass = Brak
qr-hidden = Sieć ukryta
qr-name = Imię i nazwisko
qr-organisation = Organizacja
qr-phone = Numer telefonu
qr-email = Adres e-mail
qr-address = Adres
qr-subject = Temat
qr-message = Wiadomość
qr-problem-empty = Wymagane
qr-problem-contact-empty = Wypełnij co najmniej jedno pole
qr-problem-email = Nieprawidłowy adres e-mail
qr-problem-phone = Nieprawidłowy numer telefonu
qr-problem-ssid-length = Dłuższa niż 32 bajty dozwolone w Wi-Fi
qr-problem-wpa-length = Hasło WPA ma od 8 do 63 znaków
qr-problem-wep-length = Klucz WEP ma 5 lub 13 znaków albo 10 lub 26 cyfr szesnastkowych
qr-rewrite = Edycja pola zapisuje tę zawartość od nowa w standardowej postaci; części, których tu nie widać, zostaną usunięte.
gs1-problem-syntax = To nie są dane GS1: każdy AI wpisz w nawiasach, np. (01)
gs1-problem-unknown-ai = AI ({ $ai }) nie ma w tabeli; sprawdzane są tylko znaki
gs1-problem-length = AI ({ $ai }) wymaga { $expected } znaków
gs1-problem-digits = AI ({ $ai }) przyjmuje tylko cyfry
gs1-problem-charset = AI ({ $ai }) zawiera znak spoza zestawu GS1
gs1-problem-check-digit = AI ({ $ai }): cyfra kontrolna powinna wynosić { $expected }
gs1-problem-date = AI ({ $ai }): nieprawidłowa data ({ $expected })
gs1-ai-sscc = SSCC (seryjny numer jednostki wysyłkowej)
gs1-ai-gtin = GTIN (globalny numer jednostki handlowej)
gs1-ai-content = GTIN zawartych jednostek handlowych
gs1-ai-batch = Numer partii
gs1-ai-prod-date = Data produkcji
gs1-ai-due-date = Termin płatności
gs1-ai-pack-date = Data pakowania
gs1-ai-best-before = Najlepiej spożyć przed
gs1-ai-sell-by = Sprzedać do
gs1-ai-expiry = Data ważności
gs1-ai-variant = Wewnętrzny wariant produktu
gs1-ai-serial = Numer seryjny
gs1-ai-cpv = Wariant produktu dla konsumenta
gs1-ai-var-count = Zmienna liczba sztuk
gs1-ai-count = Liczba jednostek handlowych
gs1-ai-additional-id = Dodatkowa identyfikacja produktu
gs1-ai-cust-part = Numer części klienta
gs1-ai-secondary-serial = Dodatkowy numer seryjny
gs1-ai-ref-source = Odniesienie do jednostki źródłowej
gs1-ai-net-kg = Masa netto (kg)
gs1-ai-length-m = Długość (m)
gs1-ai-width-m = Szerokość (m)
gs1-ai-depth-m = Głębokość (m)
gs1-ai-area-m2 = Powierzchnia (m²)
gs1-ai-net-l = Objętość netto (l)
gs1-ai-net-m3 = Objętość netto (m³)
gs1-ai-net-lb = Masa netto (lb)
gs1-ai-gross-kg = Masa brutto (kg)
gs1-ai-log-length-m = Długość, logistyka (m)
gs1-ai-log-width-m = Szerokość, logistyka (m)
gs1-ai-log-depth-m = Głębokość, logistyka (m)
gs1-ai-log-area-m2 = Powierzchnia, logistyka (m²)
gs1-ai-log-l = Objętość brutto (l)
gs1-ai-log-m3 = Objętość brutto (m³)
gs1-ai-kg-per-m2 = Kilogramy na metr kwadratowy
gs1-ai-gross-lb = Masa brutto (lb)
gs1-ai-amount = Kwota do zapłaty, waluta lokalna
gs1-ai-amount-iso = Kwota do zapłaty, waluta ISO
gs1-ai-price = Cena produktu o zmiennej ilości
gs1-ai-price-iso = Cena produktu o zmiennej ilości, waluta ISO
gs1-ai-order = Numer zamówienia klienta
gs1-ai-ginc = Numer przesyłki (GINC)
gs1-ai-gsin = Numer identyfikacyjny wysyłki (GSIN)
gs1-ai-route = Kod trasy
gs1-ai-ship-to = GLN odbiorcy
gs1-ai-bill-to = GLN płatnika faktury
gs1-ai-purchase-from = GLN dostawcy
gs1-ai-ship-for = GLN odbiorcy końcowego
gs1-ai-location = GLN lokalizacji fizycznej
gs1-ai-pay-to = GLN wystawcy faktury
gs1-ai-prod-location = GLN miejsca produkcji lub usługi
gs1-ai-party = GLN strony
gs1-ai-ship-to-post = Kod pocztowy odbiorcy
gs1-ai-ship-to-post-iso = Kod pocztowy odbiorcy z kodem kraju ISO
gs1-ai-origin = Kraj pochodzenia (kod ISO)
gs1-ai-grai = Identyfikator zasobu zwrotnego (GRAI)
gs1-ai-giai = Identyfikator zasobu indywidualnego (GIAI)
gs1-ai-prod-time = Data i godzina produkcji
gs1-ai-payment-ref = Numer referencyjny dowodu wpłaty
gs1-ai-mutual = Informacje uzgodnione między partnerami
gs1-ai-internal = Informacje wewnętrzne firmy
