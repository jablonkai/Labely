## Menus
menu-file = Файл
menu-edit = Правка
menu-insert = Вставка
menu-arrange = Расположение
menu-label = Этикетка
menu-data = Данные
menu-view = Вид
menu-print = Печать
menu-language = Язык

## Commands (cmd-<id> with dots and underscores as dashes)
cmd-doc-new = Новая этикетка…
cmd-doc-open = Открыть…
cmd-doc-save = Сохранить
cmd-doc-close = Закрыть
cmd-doc-set-label = Параметры этикетки
cmd-doc-check = Проверить этикетку
cmd-element-add-text = Текст
cmd-element-add-barcode = Штрихкод
cmd-element-add-code2d = QR / 2D-код
cmd-element-add-image = Изображение…
cmd-element-add-pdf-page = Страница PDF…
cmd-element-add-rect = Прямоугольник
cmd-element-add-ellipse = Эллипс
cmd-element-add-line = Линия
cmd-element-delete = Удалить
cmd-element-duplicate = Дублировать
cmd-element-reorder = На передний план
cmd-history-undo = Отменить
cmd-history-redo = Повторить
cmd-render-preview = Предпросмотр печати
cmd-print-submit = Напечатать…
cmd-data-attach-csv = Прикрепить CSV…
cmd-data-attach-xlsx = Прикрепить таблицу…
cmd-data-attach-vcard = Прикрепить контакты (vCard)…
cmd-data-detach = Удалить данные
cmd-data-set-serial = Добавить порядковый номер
cmd-device-scan = Найти принтеры
cmd-selection-set = Выбрать все

## Actions
action-select-all = Выбрать все
action-zoom-in = Увеличить
action-zoom-out = Уменьшить
action-zoom-fit = По размеру окна
action-about = О программе Labely
action-allow-agent-print = Разрешить агентам печатать
action-run-check = Запустить проверку
action-scan = Искать
action-status = Состояние
action-connect = Подключить
action-disconnect = Отключить
action-create = Создать
action-cancel = Отмена
action-print = Напечатать
action-close = Закрыть

## Panels
panel-layers = Слои
panel-properties = Свойства
panel-check = Проверка
panel-printers = Принтеры
panel-preview = Предпросмотр печати
panel-data = Данные
action-insert-date = Дата
action-insert-time = Время
action-insert-serial = Порядковый номер
action-insert-code-from-image = Код с изображения…
status-no-code-found = На изображении не найден ни штрихкод, ни QR-код.
props-table = Таблица
table-row = Строка
table-column = Столбец
table-insert-row = + Строка
table-delete-row = − Строка
table-insert-column = + Столбец
table-delete-column = − Столбец
table-merge-right = Объединить вправо
table-merge-down = Объединить вниз
table-split = Разделить
table-bold = Жирный
cmd-element-add-table = Таблица
cmd-element-add-icon = Значок
cmd-element-add-border = Рамка
kind-table = Таблица
kind-icon = Значок
kind-border = Рамка
layer-toggle-visible = Показать или скрыть
layer-toggle-lock = Заблокировать или разблокировать
layer-front = На передний план
layer-forward = Переместить вперёд
layer-backward = Переместить назад
layer-back = На задний план

## Element kinds
kind-text = Текст
kind-barcode = Штрихкод
kind-code2d = 2D-код
kind-image = Изображение
kind-rect = Прямоугольник
kind-ellipse = Эллипс
kind-line = Линия

## Properties
props-multiple = Выбрано элементов: { $count }
props-frame = Положение и размер
props-content = Содержимое
props-label = Этикетка
prop-name = Название
prop-x-mm = X
prop-y-mm = Y
prop-width-mm = Ширина
prop-height-mm = Высота
prop-rotation-deg = Поворот (°)
prop-locked = Заблокировано
prop-hidden = Скрыто
prop-hide-when-empty = Скрывать, если пусто
prop-hide-when-empty-hint = Не печатается на этикетках, где его данные пусты
prop-ink = Цвет печати
ink-black = Чёрный
ink-red = Красный
prop-flip-h = Отразить по горизонтали
prop-flip-v = Отразить по вертикали
prop-corner-radius-mm = Радиус скругления
prop-media = Тип бумаги
prop-fit-length = Подгонять длину под содержимое
prop-fit-length-hint = Длина каждой этикетки равна длине содержимого
prop-fit-min = Самая короткая этикетка
prop-fit-max = Самая длинная этикетка
prop-fit-margin = Отступ после содержимого
prop-tail = Хвост кабельной этикетки
prop-tail-hint = Незапечатанный конец этикетки, который оборачивается вокруг кабеля и остаётся пустым
prop-tail-length = Длина хвоста
prop-tail-side = Сторона хвоста
prop-density = Плотность
prop-printer-model = Модель принтера
model-none = (нет)

## Check and printers
check-not-run = Проверка ещё не выполнялась.
check-clean = Проблем не найдено.
printers-none = Принтеров пока нет. Выполните поиск или введите адрес в окне печати.
print-printer = Принтер
print-copies = Копии
print-density-default = 0 = по умолчанию для модели

## Status
status-elements = { $count ->
    [one] { $count } элемент
    [few] { $count } элемента
    [many] { $count } элементов
   *[other] { $count } элемента
}
status-saved = Сохранено.
status-printed = Отправлено на принтер.
status-no-dialogs = Файловые диалоги здесь недоступны.
mcp-on-hint = Агенты могут подключиться через `labely mcp`.
mcp-off = MCP выключен
mcp-failed = Не удалось запустить сервер MCP: { $error }

## Misc
welcome-text = Создавайте и печатайте этикетки. Без аккаунта и без облака.
default-text = Текст
about-version = Версия
about-text = Свободная программа с открытым исходным кодом (MIT OR Apache-2.0). Работает без интернета.

## Data
data-none = Данные не прикреплены. Каждая строка файла CSV или таблицы печатается как отдельная этикетка.
data-records = Записей: { $count }
data-record = Запись
action-bind = Связать
action-bind-hint = Связать выбранный текст, штрихкод или 2D-код с этим столбцом
data-serials = Порядковые номера
serial-start = Начало
serial-step = Шаг
serial-digits = Число цифр
serial-prefix = Префикс
serial-suffix = Суффикс
print-records = Записи
print-records-hint = Например, 1,3,5-7. Если пусто, печатаются все записи.
print-count = Этикетки
print-offset = Смещение
print-offset-x = X
print-offset-y = Y
print-mirror = Зеркально (для прозрачных или термотрансферных материалов)
print-rotate-180 = Повернуть на 180° (другое направление выхода)
print-grayscale = Оттенки серого
print-grayscale-hint = Печатать фотографии и полутона 16 уровнями серого вместо точек
print-cut = Обрезка
print-cut-default = По умолчанию для принтера
print-cut-none = Без обрезки
print-cut-partial = Частичная обрезка
print-cut-full = Полная обрезка
print-cut-half = Надрез
print-cut-hint = Что делает резак после каждой этикетки
menu-align = Выровнять
align-left = По левому краю
align-center = По центру по горизонтали
align-right = По правому краю
align-top = По верхнему краю
align-middle = По центру по вертикали
align-bottom = По нижнему краю
distribute-horizontal = Распределить по горизонтали
distribute-vertical = Распределить по вертикали
action-snap = Привязка к направляющим
action-show-grid = Показать сетку
prop-grid-mm = Сетка (mm)
menu-label-color = Цвет этикетки
color-white = Белый
color-yellow = Жёлтый
color-pink = Розовый
color-blue = Синий
color-green = Зелёный
color-transparent = Прозрачный
cmd-element-group = Сгруппировать
cmd-element-ungroup = Разгруппировать
cmd-element-lock = Заблокировать / разблокировать

## Templates and export
cmd-template-new = Создать из шаблона…
cmd-template-save = Сохранить как шаблон…
cmd-export-png = Экспорт в PNG…
cmd-export-pdf = Экспорт в PDF…
cmd-data-attach-images = Прикрепить изображения…
action-save = Сохранить
templates-title = Шаблоны
templates-search = Поиск
templates-starters = Готовые шаблоны
templates-mine = Мои шаблоны
templates-new-folder = Новая папка
templates-rename-folder = Переименовать
templates-delete-folder = Удалить папку
templates-empty = Здесь пока нет шаблонов. Сохраните этикетку через «Файл > Сохранить как шаблон».
templates-pick = Выберите шаблон; двойной щелчок открывает его.
templates-open = Открыть
templates-duplicate = Дублировать
templates-rename = Переименовать
templates-move-to = Переместить в…
templates-delete = Удалить
templates-folder = Папка
templates-exists = Шаблон с таким названием уже существует.
templates-replace = Заменить
status-template-saved = Сохранено как шаблон.
status-exported = Экспортировано.
template-name-badge = Бейдж
template-price-tag = Ценник
template-asset-tag = Инвентарная бирка
template-address = Адрес
template-qr-link = QR-ссылка
template-storage-box = Коробка для хранения
template-jar = Банка
template-cable-flag = Кабельный флажок
template-wifi = Wi-Fi
template-shipping = Доставка
template-spice = Специи
template-freezer-bag = Пакет для заморозки
template-leftovers = Остатки еды
template-meal-prep = Заготовки еды
template-pantry-bin = Контейнер для кладовой
template-bake-sale = Ярмарка выпечки
template-allergens = Аллергены
template-opened-on = Дата вскрытия
template-recipe-qr = QR-рецепт
template-file-folder = Папка для документов
template-binder-spine = Корешок папки
template-shelf-label = Полочная этикетка
template-desk-name = Табличка на стол
template-inventory-bin = Складской ящик
template-key-tag = Бирка для ключей
template-return-to-owner = Вернуть владельцу
template-cable-wrap = Кабельная бирка
template-patch-panel = Патч-панель
template-power-adapter = Блок питания
template-network-port = Сетевой порт
template-breaker-panel = Электрощиток
template-server-rack = Серверная стойка
template-charger = Зарядное устройство
template-outlet = Розетка
template-return-address = Обратный адрес
template-contact-address = Адрес из контактов
template-fragile = Хрупкое
template-this-way-up = Верх
template-keep-cold = Хранить в холоде
template-parcel-contents = Содержимое посылки
template-box-of = Содержимое коробки
template-moving-box = Коробка для переезда
template-order-tracking = Отслеживание заказа
template-conference-badge = Бейдж участника
template-table-number = Номер стола
template-place-card = Карточка рассадки
template-gift-tag = Подарочная бирка
template-party-favor = Подарок гостям
template-raffle-ticket = Лотерейный билет
template-wedding-favor = Свадебный сувенир
template-coat-check = Номерок гардероба
template-category-kitchen = Кухня
template-category-office = Офис
template-category-cables = Кабели
template-category-shipping = Доставка
template-category-events = Мероприятия
templates-category-all = Все
templates-fits = Подходит к рулону

## Print queue and history
cmd-job-history = История печати…
panel-jobs = Задания печати
jobs-none = Заданий печати пока нет.
jobs-paused = Очередь приостановлена: задания ожидают.
job-queued = в очереди
job-printing = печатается
job-done = готово
job-failed = ошибка
job-cancelled = отменено
action-pause = Приостановить
action-resume = Возобновить
action-clear-finished = Убрать завершённые
action-clear-history = Очистить историю
history-title = История печати
history-empty = Ещё ничего не напечатано.
history-pages = { $count ->
    [one] { $count } страница
    [few] { $count } страницы
    [many] { $count } страниц
   *[other] { $count } страницы
}
status-queued = Поставлено в очередь печати.
status-job-done = Напечатано: { $name }

## Label paper and printer settings
cmd-paper-list = Бумага для этикеток…
cmd-paper-detect = Определить загруженную бумагу
cmd-device-calibrate = Настройки и калибровка принтера…
media-gap = Этикетки с зазором
media-black-mark = Чёрная метка
media-continuous = Непрерывная лента
media-transparent = Прозрачная
papers-title = Бумага для этикеток
papers-search = Поиск
papers-fitting = Только бумага, подходящая к принтеру
papers-none = Подходящей бумаги нет.
papers-use = Использовать
papers-link = Связать
papers-link-button = Связать с бумагой…
papers-link-hint = Выберите бумагу с RFID { $barcode } или добавьте её ниже.
papers-add = Добавить свою бумагу
papers-add-button = Добавить бумагу
paper-loaded = Загружено: { $name } (осталось: { $count })
paper-mismatch = У этикетки другой размер или тип.
action-auto-apply-paper = Автоматически использовать определённую бумагу
action-auto-apply-paper-hint = Когда рулон распознан, задавать этикетке его бумагу без подтверждения.
status-paper-applied = Для этикетки задана загруженная бумага: { $name }
paper-unknown = Загружена неизвестная бумага (RFID { $barcode }, осталось: { $count }).
device-title = Настройки принтера
device-auto-off = Выключать через
auto-off-1 = 15 минут
auto-off-2 = 30 минут
auto-off-3 = 45 минут
auto-off-4 = 60 минут
device-sound-power = Сигнал включения
device-sound-bluetooth = Сигнал Bluetooth
device-unsupported = не поддерживается
device-calibrate = Калибровка бумаги
device-calibrate-hint = Принтер протягивает этикетки, пока не найдёт край этикетки. Выполняйте калибровку после загрузки бумаги нового типа.
device-calibrate-button = Откалибровать
action-printer-settings = Настройки…
status-paper-linked = Бумага связана с RFID-меткой.
status-settings-saved = Настройки принтера сохранены.
status-calibrated = Калибровка завершена.
status-pick-printer = Сначала подключите принтер или выберите его на панели принтеров.
status-no-rfid = Принтер не сообщает о бумаге с RFID-меткой.
status-scanning = Поиск принтеров…
status-connecting = Подключение к { $address }…
status-reading-printer = Опрос принтера…

## Shell (slice 3.6b)
cmd-doc-rotate-label = Повернуть бумагу этикетки
menu-recent = Открыть недавние
action-clear-recent = Очистить список
status-recent-missing = { $path } больше не существует; удалено из списка недавних.
close-title = Несохранённые изменения
close-unsaved = Сохранить изменения в «{ $name }» перед закрытием?
action-discard = Не сохранять
quit-jobs-title = Задания печати ещё выполняются
quit-jobs-text = Если выйти сейчас, незавершённые задания печати будут остановлены.
action-quit = Всё равно выйти
recover-title = Восстановить несохранённые документы?
recover-text = В прошлый раз работа Labely завершилась некорректно. В этих документах были несохранённые изменения:
recover-restore = Восстановить
recover-discard = Удалить
status-recovery-skipped = Не удалось прочитать копию для восстановления, она пропущена: { $path }
app-menu-services = Службы
app-menu-hide = Скрыть Labely
app-menu-hide-others = Скрыть остальные
app-menu-show-all = Показать все
app-menu-quit = Завершить Labely
action-copy = Копировать
action-cut = Вырезать
action-paste = Вставить
action-show-rulers = Линейки
menu-units = Единицы
units-mm = Миллиметры
units-inch = Дюймы
settings-theme = Оформление
theme-system = Системное
theme-light = Светлое
theme-dark = Тёмное

## Text and data (3.6c)
cmd-element-mirror = Зеркальная копия (по горизонтали)
action-mirror-vertical = Зеркальная копия (по вертикали)
props-mirror-of = Зеркальная копия элемента { $id }
action-unlink = Отвязать
props-style-selection = Выделение
props-style-selection-hint = Выделите часть текста выше и задайте ей стиль
action-clear-styles = Сбросить стили
props-crop = Обрезка
crop-left = Слева
crop-right = Справа
crop-top = Сверху
crop-bottom = Снизу
action-reset-crop = Сбросить обрезку
data-drag-hint = Перетащите столбец на элемент, чтобы связать их, или на пустое место, чтобы создать текст.
action-add-from-column = Добавить элемент, связанный с этим столбцом
action-save-as = Сохранить как…
action-add-font = Добавить файл шрифта…
cmd-font-add = Добавить файл шрифта
status-font-added = Шрифт добавлен: { $fonts }
prop-line-style = тип линии
line-solid = Сплошная
line-dashed = Штриховая
line-dotted = Точечная
table-clear = Очистить текст
table-clear-hint = Очистить все ячейки; стили сохранятся
table-cell-align = Выравнивание в ячейке
table-align-default = Как в таблице
halign-left = По левому краю
halign-center = По центру
halign-right = По правому краю
halign-justify = По ширине
table-cell-size = Размер шрифта ячейки
table-cell-invert = Белым по чёрному
table-row-height = Высота строки
table-column-width = Ширина столбца
table-weight-hint = Относительно других строк или столбцов
print-copies-column = Число копий из столбца
print-copies-column-none = Одинаково для всех записей
print-copies-column-hint = Столбец с числом копий каждой записи
print-preview = Предпросмотр (как при печати)
print-ask = Заполните перед печатью
print-ask-hint = Только для этой печати. Этикетка не изменяется.
data-sheet = Лист
data-header-row = Первая строка — заголовок
data-header-row-hint = Если выключено, первая строка содержит данные, а столбцы называются A, B, C…
device-battery = Батарея { $percent }%
device-lid-open = Крышка открыта
device-no-paper = Нет этикеток
device-labels-left = Осталось этикеток: { $left } из { $total }
device-firmware = Прошивка { $version }
device-hardware = Аппаратная версия { $version }
device-serial = S/N { $serial }
connect-failed = Не удалось подключиться к { $address }
connect-tip-power = Убедитесь, что принтер включён; нажмите на нём кнопку, чтобы вывести его из режима сна.
connect-tip-other-app = Закройте другие приложения, которые могут быть к нему подключены (одновременно может быть подключено только одно).
connect-tip-bt-permission = Разрешите Labely использовать Bluetooth (macOS: Системные настройки → Конфиденциальность и безопасность → Bluetooth).
connect-tip-distance = Поднесите принтер ближе к компьютеру.
connect-tip-rescan = Выполните поиск снова: после перезапуска принтера адрес может измениться.
connect-tip-cable = Используйте USB-кабель с передачей данных, а не только для зарядки.
connect-tip-port = Попробуйте другой порт USB и снова выполните поиск.
action-retry = Повторить
status-jobs = { $count ->
    [one] { $count } задание печати
    [few] { $count } задания печати
    [many] { $count } заданий печати
   *[other] { $count } задания печати
}
panel-elements = Элементы
palette-hint = Щёлкните, чтобы добавить, или перетащите на этикетку

# Redesigned shell (design/labely-desktop.figcraft)
tab-home = Главная
rail-insert = Добавить
rail-layers = Слои
rail-data = Данные
rail-templates = Шаблоны
rail-settings = Настройки
inspector-element = Элемент
inspector-label = Этикетка
toolbar-print = Печать
layers-search = Поиск по слоям…
layers-hint = Правый щелчок — порядок · Shift-щелчок — добавить к выделению
status-selected = Выбрано: { $count }
status-agents = Агенты могут подключиться: { $url }
canvas-paper = Сменить бумагу этикетки
home-greeting = Здравствуйте!
home-title = Какую этикетку сделаем сегодня?
home-search = Поиск шаблонов и этикеток…
home-new-title = Новая этикетка
home-new-hint = Пустая этикетка выбранного размера
home-template-title = Из шаблона
home-template-hint = Готовые шаблоны и ваши папки
home-data-title = Этикетки из данных
home-data-hint = CSV или Excel: одна этикетка на строку
home-open-title = Открыть…
home-open-hint = Файл .labely с этого компьютера
home-quick-size = Быстрый выбор размера:
home-custom-size = Другой…
home-starters = Готовые шаблоны
home-own = Ваши шаблоны
home-all = Все
home-recent-empty = Здесь появятся этикетки, которые вы открываете или сохраняете.
home-agents-title = Работает и с агентами
home-agents-text = Claude или другой MCP-клиент может использовать те же команды через `labely mcp`; вы видите каждое изменение в реальном времени.
home-printer-none = Принтер не подключён
home-printer-connected = Подключён
home-battery = Батарея
home-paper = Бумага
home-settings = Настройки
home-language = Язык
home-history = История
field-x = X
field-y = Y
field-width = Ш
field-height = В
field-size = Размер
field-radius = R
action-rotate-quarter = Повернуть на 90°
props-text = Текст
prop-font = Шрифт
prop-fit = Подгонка к рамке
fit-none = Фиксированный размер
fit-shrink = Уменьшать по размеру
fit-fill = Заполнять рамку
prop-bold = Жирный
prop-italic = Курсив
prop-underline = Подчёркнутый
layer-front-short = На передний план
layer-forward-short = Вперёд
layer-backward-short = Назад
layer-back-short = На задний план
orientation-landscape = Альбомная
orientation-portrait = Книжная
props-grid-snap = Сетка и привязка
check-count = { $count ->
    [one] { $count } замечание
    [few] { $count } замечания
    [many] { $count } замечаний
   *[other] { $count } замечания
}
field-rotation = Угол
field-grid = Шаг
props-arrange = Порядок
print-1bit = 1 бит
print-raster-caption = Как на бумаге: { $dpi } dpi, чёрно-белое
data-record-prev = Предыдущая запись
data-record-next = Следующая запись
print-record-of = Запись { $record } из { $count }
print-address = Адрес принтера
print-not-connected = Не подключён; Labely подключится при печати
print-fewer = Меньше
print-more = Больше
print-density-auto = По умолчанию для модели
print-advanced = Смещение, отражение и поворот
print-check-ok = Проверка: проблем нет
print-labels = { $count ->
    [one] { $count } этикетка
    [few] { $count } этикетки
    [many] { $count } этикеток
   *[other] { $count } этикетки
}
print-agents-note = Агенты могут печатать, только если вы это разрешите.
print-agents-allowed = Сейчас агентам разрешено печатать.
action-print-n = { $count ->
    [one] Напечатать { $count } этикетку
    [few] Напечатать { $count } этикетки
    [many] Напечатать { $count } этикеток
   *[other] Напечатать { $count } этикетки
}
data-bound = Связано
data-columns = { $count ->
    [one] { $count } столбец
    [few] { $count } столбца
    [many] { $count } столбцов
   *[other] { $count } столбца
}
data-columns-title = Столбцы
data-records-title = Записи
data-print-range = Печать:
data-find = Найти запись…
data-find-hint = Введите или отсканируйте значение и нажмите Enter, чтобы перейти к его записи.
data-find-print = Напечатать запись { $record }
templates-starters-short = Готовые
templates-mine-short = Мои
props-barcode = Штрихкод
prop-symbology = Тип
prop-value = Значение
barcode-valid = Верный · контрольная цифра: { $digit }
barcode-invalid = Неверная длина или контрольная цифра
prop-readable = Читаемый текст
prop-text-place = Положение текста
place-below = Снизу
place-above = Сверху
prop-text-size-pt = Размер текста (pt)
prop-direction = Направление
prop-line-spacing = Межстрочный интервал
prop-letter-spacing-mm = Межбуквенный интервал
prop-wrap = Переносить строки
prop-invert = Инвертировать
prop-valign = Вертикальное выравнивание
prop-max-length-mm = Максимальная длина
prop-stroke-mm = Толщина линии
prop-fill = Заливка
prop-data = Содержимое
prop-keep-aspect = Сохранять пропорции
prop-brightness = Яркость
prop-contrast = Контраст
prop-dither = Дизеринг
prop-threshold = Порог
prop-style = Стиль
newdoc-size = Размер
newdoc-orientation = Ориентация
newdoc-color = Цвет этикетки
newdoc-name-hint = Без названия
newdoc-connected = Подключено: { $name }
newdoc-loaded = В принтере бумага { $width } × { $height } mm.
newdoc-use-size = Использовать этот размер
newdoc-read-paper = Считать загруженную бумагу
newdoc-from-template = Лучше из шаблона…
export-title = Экспорт
export-format = Формат
export-resolution = Разрешение
export-records = Записи
export-current = Текущая запись
export-all = Все ({ $count })
export-path = Сохранить в
export-path-hint = Выберите файл…
export-browse = Выбрать файл
export-files = { $count ->
    [one] { $count } файл: { $first } … { $last }
    [few] { $count } файла: { $first } … { $last }
    [many] { $count } файлов: { $first } … { $last }
   *[other] { $count } файла: { $first } … { $last }
}
export-action = Экспортировать
export-sheet = Лист этикеток
export-sheet-sub = Несколько этикеток на странице, для офисного принтера
export-sheet-page = Размер страницы
export-sheet-letter = US Letter
export-sheet-custom = Другой
export-sheet-page-width = Ширина страницы
export-sheet-page-height = Высота страницы
export-sheet-rows = Строки
export-sheet-columns = Столбцы
export-sheet-auto = Авто
export-sheet-centre = По центру страницы
export-sheet-margin-top = Отступ сверху
export-sheet-margin-left = Отступ слева
export-sheet-gap-x = Зазор между столбцами
export-sheet-gap-y = Зазор между строками
export-sheet-start = Начать с этикетки
export-sheet-start-sub = Пропускает занятые места первого листа
export-sheet-summary = На листе: { $columns } × { $rows }
history-subtitle = Вся история печати хранится на этом компьютере; любую печать можно повторить.
history-progress = Этикеток: { $done } / { $total }
history-summary = Печатей: { $count } · этикеток: { $labels }
history-col-label = Этикетка
history-col-time = Время
history-col-printer = Принтер
history-col-count = Количество
history-col-state = Состояние
history-reprint = Напечатать снова
history-continue = Продолжить
templates-subtitle = Готовые шаблоны и ваши папки – двойной щелчок открывает шаблон.
templates-default-folder = По умолчанию
templates-count = { $count ->
    [one] { $count } шаблон
    [few] { $count } шаблона
    [many] { $count } шаблонов
   *[other] { $count } шаблона
}
printers-subtitle = Принтеры этикеток, подключённые по USB или Bluetooth.
printers-search = Найти принтеры
printers-mine = Мои устройства
printers-none-connected = Принтер не подключён.
printers-connected = Подключён
printers-nearby = Поблизости
printers-rescan = Искать…
printers-manual = Ввести адрес…
printers-manual-hint = Например, usb:/dev/cu.usbmodem1 или ble:AA:BB:CC:DD:EE:FF
printers-model-auto = Автоматически (NIIMBOT)
printers-model-hint = Модель принтера, если это не NIIMBOT. Принтер, подключённый по USB или по сети, не сообщает свою модель.
printers-tip = Не удаётся найти? Включите принтер и подключите его по USB или разрешите Bluetooth.
printers-battery = Батарея
printers-battery-note = Обновить через «Состояние»
printers-paper = Бумага
printers-paper-unknown = Ещё не считана
printers-resolution = Разрешение
printers-width = Ширина печати: { $mm } mm
printers-labels = Осталось этикеток
printers-labels-of = из { $total }
printers-labels-unknown = Нет бумаги с RFID
printers-agents = Агенты могут печатать
printers-agents-hint = MCP-клиенты могут отправлять задания печати, только пока это включено.
printers-settings-hint = Автовыключение, звуковые сигналы и калибровка бумаги.
settings-subtitle = Все настройки хранятся на этом компьютере.
settings-general = Основные
settings-appearance = Оформление
settings-editor = Редактор
settings-agents = Агенты (MCP)
settings-about = О программе
settings-language-hint = Язык меню и панелей.
language-system = Язык системы
settings-grid-hint = Шаг сетки на холсте.
settings-mcp = Сервер MCP
settings-mcp-on = Работает
settings-address = Адрес
settings-address-hint = Доступен только с этого компьютера.
settings-copy = Копировать
settings-roots = Разрешённые папки
settings-roots-hint = Агенты могут читать и записывать файлы только здесь.
settings-about-more = О программе Labely
settings-grid = Сетка

# PDF import dialog (ADR-0053)
pdf-title = Импорт страницы PDF
pdf-page-of = Страница { $page } из { $pages }
pdf-prev = Предыдущая страница
pdf-next = Следующая страница
pdf-crop-hint = Проведите по странице, чтобы выделить импортируемую часть.
pdf-selection = Выделение: { $width } × { $height } mm
pdf-import = Импортировать

# GS1 fields (ADR-0056)
props-gs1 = Поля GS1
gs1-add = Добавить поле
gs1-move-up = Выше
gs1-move-down = Ниже
gs1-remove = Удалить поле
gs1-decimals = Знаков после запятой
gs1-valid = Данные GS1 верны
gs1-problem-syntax = Это не данные GS1: пишите каждый AI в скобках, например (01)
gs1-problem-unknown-ai = AI ({ $ai }) нет в таблице; проверяются только символы
gs1-problem-length = AI ({ $ai }): нужно символов: { $expected }
gs1-problem-digits = AI ({ $ai }) принимает только цифры
gs1-problem-charset = AI ({ $ai }) содержит символ вне набора GS1
gs1-problem-check-digit = AI ({ $ai }): контрольная цифра должна быть { $expected }
gs1-problem-date = AI ({ $ai }): неверная дата ({ $expected })
gs1-ai-sscc = SSCC (серийный код транспортной упаковки)
gs1-ai-gtin = GTIN (глобальный номер товара)
gs1-ai-content = GTIN вложенных товаров
gs1-ai-batch = Номер партии
gs1-ai-prod-date = Дата производства
gs1-ai-due-date = Срок оплаты
gs1-ai-pack-date = Дата упаковки
gs1-ai-best-before = Годен до (лучше употребить до)
gs1-ai-sell-by = Продать до
gs1-ai-expiry = Срок годности
gs1-ai-variant = Внутренний вариант продукции
gs1-ai-serial = Серийный номер
gs1-ai-cpv = Потребительский вариант продукции
gs1-ai-var-count = Переменное количество единиц
gs1-ai-count = Количество товаров
gs1-ai-additional-id = Дополнительный идентификатор продукции
gs1-ai-cust-part = Номер детали заказчика
gs1-ai-secondary-serial = Вторичный серийный номер
gs1-ai-ref-source = Ссылка на исходный объект
gs1-ai-net-kg = Масса нетто (кг)
gs1-ai-length-m = Длина (м)
gs1-ai-width-m = Ширина (м)
gs1-ai-depth-m = Глубина (м)
gs1-ai-area-m2 = Площадь (м²)
gs1-ai-net-l = Объём нетто (л)
gs1-ai-net-m3 = Объём нетто (м³)
gs1-ai-net-lb = Масса нетто (фунты)
gs1-ai-gross-kg = Масса брутто (кг)
gs1-ai-log-length-m = Длина, логистика (м)
gs1-ai-log-width-m = Ширина, логистика (м)
gs1-ai-log-depth-m = Глубина, логистика (м)
gs1-ai-log-area-m2 = Площадь, логистика (м²)
gs1-ai-log-l = Объём брутто (л)
gs1-ai-log-m3 = Объём брутто (м³)
gs1-ai-kg-per-m2 = Килограммов на квадратный метр
gs1-ai-gross-lb = Масса брутто (фунты)
gs1-ai-amount = Сумма к оплате, местная валюта
gs1-ai-amount-iso = Сумма к оплате, валюта ISO
gs1-ai-price = Цена весового товара
gs1-ai-price-iso = Цена весового товара, валюта ISO
gs1-ai-order = Номер заказа покупателя
gs1-ai-ginc = Номер грузовой партии (GINC)
gs1-ai-gsin = Идентификатор отгрузки (GSIN)
gs1-ai-route = Код маршрута
gs1-ai-ship-to = GLN грузополучателя
gs1-ai-bill-to = GLN плательщика
gs1-ai-purchase-from = GLN поставщика
gs1-ai-ship-for = GLN конечного получателя
gs1-ai-location = GLN физического места
gs1-ai-pay-to = GLN выставителя счёта
gs1-ai-prod-location = GLN места производства или услуги
gs1-ai-party = GLN участника
gs1-ai-ship-to-post = Почтовый индекс грузополучателя
gs1-ai-ship-to-post-iso = Почтовый индекс грузополучателя с кодом страны ISO
gs1-ai-origin = Страна происхождения (код ISO)
gs1-ai-grai = Идентификатор возвратной тары (GRAI)
gs1-ai-giai = Идентификатор отдельного актива (GIAI)
gs1-ai-prod-time = Дата и время производства
gs1-ai-payment-ref = Номер платёжной квитанции
gs1-ai-mutual = Сведения, согласованные партнёрами
gs1-ai-internal = Внутренняя информация компании
