> **Language note: the English changelog comes first.** It ends at the `---`
> separator, after which the same changelog is repeated in Russian.
> From 0.9.3 on, every WinRust release is published in both languages:
> English first, then Russian.

Windows 10/11 system components rewritten in Rust. Release 0.10.0 gives the
launcher a dedicated "Privacy & maintenance" page, and makes every tweak on it
one backup session away from being undone.

## 1. A page of its own

* **Its own tab, not a section of one.** A dedicated header tab in the central
  area - between **Components** and **Settings** - with its own heading and its
  own cards. The banner stays on top; the tab bar is its own row underneath.
* **One card per tweak.** Title, one-line description, live state (`Off` /
  `Not disabled`) and a single button: apply, or restore when in effect. A
  System Restore point is offered before an admin tweak applies - the same
  safety net a component install gets.
* **The Components page points at it** with a hint card instead of carrying a
  telemetry section of its own.
* **The state is re-read every five seconds**, so a card never shows a stale
  "off" after a restore undoes it.

## 2. The five tweaks

| Tweak | What it does | Admin? |
| --- | --- | --- |
| **Windows 11 telemetry** | `AllowTelemetry = 0` (HKLM policy) + `DiagTrack` stopped and disabled | yes |
| **Ads & tips push** | `dmwappushservice` stopped and disabled | yes |
| **Start menu feed** | `ShowNewsAndInterests = 0` under HKCU (per-user, no admin needed) | no |
| **Print spooler** | `Spooler` stopped and disabled - **skipped when the machine has printers** | yes |
| **Delivery Optimization** | `DODownloadMode = 1` (LAN mode) in the HKLM policy + `DoSvc` stopped and disabled | yes |

Two of them deserve the fine print:

* **The spooler never stops behind a guess.** Before anything is written,
  `EnumPrintersW` (level 4 - the registry-cached, RPC-free path) is consulted.
  Any printer found, or an inconclusive answer, leaves the spooler running and
  logs the reason. The pre-check happens *before* the restore point is made,
  so no safety net is created for an operation that will never happen.
* **Delivery Optimization is a LAN-mode switch, not a blanket kill.** The
  `DODownloadMode = 1` policy only means anything together with the service:
  both the policy and the `DoSvc` service are changed, and both are recorded in
  the same backup session.

## 3. Every change is reversible

* **Backups capture registry values and service start types**, not just files.
  A session modal shows what changed; restore re-creates or deletes each value
  byte-for-byte and puts each service back on its original start type.
  Sessions written before this release still load.
* **Restoring a session restores the machine.** A restore that put files back
  now clears the HKLM state recorded for every component the session touches,
  so "installed" and the live machine cannot disagree.
* **A tweak can be undone from its card too** - the "Restore ..." button finds
  the newest session for that tweak and replays it.

## 4. What the old telemetry section became

* The `privacy.rs` module is gone; `tune.rs` owns the whole tweak set - the
  capture, the service stop/disable and the undo path are one code path.
* i18n was rewritten along the way: no duplicate keys, no stale rows, and every
  tweak string has a Russian translation.
* **Startup items are deliberately untouched.** No bulk "disable all
  autostart" - user startup items are managed individually in the task manager,
  never from this page.

## 5. The rest of the tree

* README documents the five tweaks and their admin requirements.
* `cargo fmt --all`, `cargo build`, `cargo clippy`, `cargo test` and the
  release build are green on the tagged commit (37 tests).

---

> **Примечание о языке: ниже та же самая версия списка изменений на русском.**
> Начиная с 0.9.3 заметки к каждому релизу WinRust публикуются на двух языках:
> сначала английский, затем русский. Английская часть заканчивается разделителем
> `---` выше.

Компоненты Windows 10/11, переписанные на Rust. Релиз 0.10.0 даёт лаунчеру
отдельную страницу «Приватность и обслуживание», и любое изменение на ней делается
обратимым через один набор резервных копий.

## 1. Своя страница

* **Своя вкладка, а не секция другой страницы.** Отдельная вкладка заголовка в центральной
  области — между **Компонентами** и **Настройками** — со своим заголовком и своими
  карточками. Баннер остаётся сверху; полоса вкладок занимает отдельную строку под ним.
* **Одна карточка на пункт.** Заголовок, одна строка описания, живое состояние
  (`Выкл.` / `Не отключено`) и одна кнопка: применить — или восстановить, когда
  изменение в силе. Перед применением административного изменения предлагается
  точка восстановления системы — та же страховка, что у установки компонента.
* **Страница «Компоненты» указывает на неё** уведомляющей карточкой, а не несёт
  свою секцию телеметрии.
* **Состояние перечитывается каждые пять секунд**, поэтому карточка никогда не
  показывает устаревшее «выключено» после отката.

## 2. Пять пунктов

| Пункт | Что делает | Администратор? |
| --- | --- | --- |
| **Телеметрия Windows 11** | `AllowTelemetry = 0` (политика HKLM) + служба `DiagTrack` остановлена и отключена | да |
| **Реклама и подсказки** | Служба `dmwappushservice` остановлена и отключена | да |
| **Лента «Пуск»** | `ShowNewsAndInterests = 0` в HKCU (по пользователю, права администратора не нужны) | нет |
| **Печатарский спулер** | Служба `Spooler` остановлена и отключена — **пропускается, если на системе есть принтеры** | да |
| **Оптимизация доставки** | `DODownloadMode = 1` (режим LAN) в политике HKLM + служба `DoSvc` остановлена и отключена | да |

Из них два заслуживают мельчайших деталей:

* **Спулер никогда не останавливается наобум.** Перед любым изменением вызывается
  `EnumPrintersW` (уровень 4 — путь без RPC из кэша реестра). Найденный принтер либо
  неоднозначный ответ оставляют спулер работающим, а причина пишется в журнал.
  Проверка выполняется *до* создания точки восстановления — страховка никогда не
  создаётся для операции, которая не произойдёт.
* **Оптимизация доставки — это переключатель режима LAN, а не «выключить всё».**
  Политика `DODownloadMode = 1` имеет смысл только вместе со службой:
  и политика, и служба `DoSvc` изменяются, и обе записи попадают в одну сессию бэкапа.

## 3. Каждое изменение обратимо

* **Резервные копии фиксируют значения реестра и типы запуска служб**, а не только
  файлы. Модалка сессии показывает, что изменилось; восстановление заново создаёт
  или удаляет каждое значение побайтно и возвращает каждую службу в исходный
  тип запуска. Сессии, записанные до этого релиза, продолжают загружаться.
* **Восстановление сессии — это восстановление системы.** Вернув файлы, откат
  также очищает состояние HKLM, записанное для каждого компонента, затронутого
  сессией — «установлено» и реальная система не могут расходиться.
* **Пункт можно откатить и со своей карточки** — кнопка «Восстановить …» находит
  самую свежую сессию для этого пункта и проигрывает её.

## 4. Чем старые секции телеметрии стали

* Модуль `privacy.rs` удалён; `tune.rs` владеет всем набором — захват состояния,
  остановка и отключение служб, путь отката — это один путь кода.
* Интернационализация переписана попутно: нет дубликатов ключей, нет устаревших
  строк, и у каждого строки пункта есть русский перевод.
* **Автозагрузка намеренно не затрагивается.** Никакого массового «выключить весь
  автозапуск» — программы автозагрузки пользователя управляются индивидуально в
  диспетчере задач, никогда с этой страницы.

## 5. Остальное дерево

* README описывает пять пунктов и их требования к правам.
* `cargo fmt --all`, `cargo build`, `cargo clippy`, `cargo test` и сборка
  релиза зелёные на отмеченном коммите (37 тестов).
