> **Language note: the English changelog comes first.** It ends at the `---`
> separator, after which the same changelog is repeated in Russian.
> From 0.9.3 on, every WinRust release is published in both languages:
> English first, then Russian.

Windows 10/11 system components rewritten in Rust. Release 0.11.0 gives the
Explorer a dark Windows 11 shell: a custom title bar instead of the native
frame, a rebuilt navigation pane, a sharper details view, a proper preview
pane and an honest status bar.

## 1. A custom title bar

* **No native frame at all.** The window wears a custom dark chrome instead of
  the OS title bar - `with_decorations(false)` - with a double-click to maximize
  and a drag handle across the whole strip.
* **The Windows 11 tab strip.** App icon, back/forward/refresh and an edit-address
  pencil, then a tab strip (middle-click to close, close button on the active tab,
  `+` to add a tab) and the window controls flush right.
* **The command bar is one compact row**: New ▾, the framed address strip with
  breadcrumbs and a quick-jump ▾ menu, search, the file commands with their
  keyboard-shortcut hints, a compact sort menu, a segmented view control
  (details / list / large icons / content) and the preview/navigation pane
  toggles.

## 2. Navigation pane

* **Home** is a full-width row that reads like Explorer's first item; the **Favorites**
  grid shows six folders with colourful glyphs; the **Recycle bin** row is framed
  and active when the tab is on the bin.
* **This PC** is itself a button that navigates to the Computer view, with a chevron
  that expands/collapses the profile tree below it. The profile row is a plain
  button; one chevron owns the tree expansion.
* **Pinned** folders keep the drag-to-reorder behaviour, with an empty-state hint,
  and the settings gear menu gains the navigation-pane checkbox.

## 3. Details view

* **Windows 11 column order**: Name, Date created, Date modified, Type - no size
  column, which lives in the status bar and preview pane.
* **Active column is the brighter, bolder one** with a ▾/▴ chevron next to it; the
  inactive ones stay weak. The separator between rows is gone (`striped(false)`) and
  rows are 26 px tall so the nearest targets are grabbable.
* Selection is a **warm amber** on the dark background, without a stroke - the
  stock blue tint is gone.

## 4. Preview pane

* **Big icon + name**, then a row of quick actions: Open, Copy as path, Delete,
  Properties.
* **Overview section** with a chevron, then the meta grid: Type, Size (for files),
  Date created, Date modified, File location - with 🏷/💾/🗓/🕘/📁 glyphs.
* **Text preview** for small text files, unchanged in shape.

## 5. Status bar

* Items count, selected count + size, and the modified/created dates of a single
  selection - right-aligned version, like Explorer.
* The selection highlight is now `Stroke::NONE` with the amber fill, so no ring
  appears around the highlighted row.

## 6. i18n

* New keys with Russian translations: Overview, Created, Collapse, Expand,
  Navigation pane, Profile, Maximize, Minimize, Icon-only drag image, and
  missing Russian for the pinned-hint and drag-image label row.
* Dead keys and imports are gone (e.g. the unused shell import in the pane chrome);
  everything left in the file is used.

## 7. The rest of the tree

* `cargo fmt --all`, `cargo build`, `cargo clippy`, `cargo test` and the release
  build are green on the tagged commit.

---

> **Примечание о языке: ниже та же самая версия списка изменений на русском.**
> Начиная с 0.9.3 заметки к каждому релизу WinRust публикуются на двух языках:
> сначала английский, затем русский. Английская часть заканчивается разделителем
> `---` выше.

Компоненты Windows 10/11, переписанные на Rust. Релиз 0.11.0 даёт Проводнику
тёмную оболочку Windows 11: собственный заголовок окна вместо нативного края,
пересобранная панель навигации, более чёткий вид таблицы, настоящая панель
предпросмотра и честная строка состояния.

## 1. Собственный заголовок окна

* **Никакого нативного края.** Окно носит собственную тёмную рамку вместо
  системного заголовка — `with_decorations(false)` — с двойным щелчком для
  разворачивания и перетаскиванием по всей полосе.
* **Строка вкладок Windows 11.** Иконка приложения, кнопки назад/вперёд/обновить
  и карандаш для редактирования адреса, затем строка вкладок (средняя кнопка —
  закрыть, кнопка закрытия у активной вкладки, `+` — новая вкладка) и кнопки
  управления окном в правом краю.
* **Командная панель — одна компактная строка**: Новая ▾, рамка адреса с
  хлебными крошками и быстрым меню перехода ▾, поиск, действия с файлами с
  подсказками сочетаний клавиш, компактное меню сортировки, сегментированный
  переключатель вида (таблица / список / крупные значки / содержимое) и переключатели
  панелей предпросмотра и навигации.

## 2. Панель навигации

* **Главная** — строка на всю ширину, читающаяся как первый пункт в Explorer;
  **Избранное** — сетка из шести папок с цветными глифами; строка **Корзины**
  рамками и активна, когда вкладка находится в корзине.
* **Этот компьютер** — сама кнопка, ведущая на вид компьютера, с шевроном,
  раскрывающим/сворачивающим дерево профиля под ней. Строка профиля — обычная
  кнопка; один шеврон отвечает за раскрытие дерева.
* **Закреплённые** папки сохранили поведение перетаскивания для переупорядочивания,
  с подсказкой для пустого списка, а меню-шестерёнка настроек получило галочку
  навигационной панели.

## 3. Вид таблицы

* **Порядок колонок Windows 11**: Имя, Дата создания, Дата изменения, Тип —
  без колонки размера, которая живёт в строке состояния и панели предпросмотра.
* **Активная колонка — ярче и жирнее** с шевроном ▾/▴ рядом; неактивные остаются
  приглушёнными. Разделители между строками убраны (`striped(false)`), и строки
  26 px, чтобы ближайшие цели были доступны.
* Выделение — **тёплое янтарное** на тёмном фоне, без обводки — Stock-синий
  оттенок больше не используется.

## 4. Панель предпросмотра

* **Большая иконка + имя**, затем строка быстрых действий: Открыть,
  Копировать как путь, Удалить, Свойства.
* **Секция «Сведения»** с шевроном, затем сетка мета-данных: Тип, Размер (для файлов),
  Дата создания, Дата изменения, Расположение файла — с глифами
  🏷/💾/🗓/🕘/📁.
* **Предпросмотр текста** для небольших текстовых файлов — по-прежнему как и была.

## 5. Строка состояния

* Счётчик элементов, количество и размер выбранного, и даты изменения/создания
  единственной выбранной записи — версия справа, как в Explorer.
* Светящаяся рамка выделения исчезла: теперь цветная заливка без обводки —
  янтарь без кольца вокруг строки.

## 6. Интернационализация

* Новые ключи с русскими переводами: Overview (Сведения), Created (Создан),
  Collapse (Свернуть), Expand (Развернуть), Navigation pane (Панель навигации),
  Profile (Профиль), Maximize (Развернуть), Minimize (Свернуть),
  Icon-only drag image (Только значок в изображении перетаскивания).
* Мёртвый код и импорты удалены (например, неиспользуемый импорт shell);
  всё оставшееся в файле используется.

## 7. Остальное дерево

* `cargo fmt --all`, `cargo build`, `cargo clippy`, `cargo test` и release-сборка
  зелёные на закоммиченной помеченной фиксации.
