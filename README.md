# ZX Spectrum 48K Emulator in Rust

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/rust-edition%202024-orange.svg)](https://www.rust-lang.org/)

**English** | [Русский](#russian)

## Overview

A ZX Spectrum 48K emulator written from scratch in Rust:

- **Z80** (`crates/zx-core`): all documented and undocumented instructions and prefixes (CB, ED, DD/FD, DDCB/FDCB, SLL, IXH/IXL/IYH/IYL), exact flags (including X/Y and MEMPTR), R register, interrupt modes 0/1/2, HALT, EI delay, M-cycle and internal-cycle timing.
- **48K machine**: 16 KiB ROM + 48 KiB RAM, 69 888-T-state PAL frame (224 × 312, ~50.08 Hz), 48K ULA with memory/port contention, floating bus, exact 448 × 312 frame rendering (256 × 192 active area, border, attributes, flash, mid-line/mid-frame effects) and cycle-accurate beeper (port `0xFE`, bit 4).
- **Tape**: `.tap` and `.tzx` (subset of TZX blocks) with exact pulse timing, without traps or ROM hooks.
- **Snapshots**: loading `.sna` (48K) and `.z80` (v1/v2/v3 for 48K).
- **`zx-spectrum` frontend** (`crates/zx-app`): native window (winit + softbuffer), keyboard input, audio (cpal), file-open dialog (rfd), drag-and-drop, turbo mode, fullscreen mode.
- **Headless `zx-cli`** (`crates/zx-cli`): run a specified number of frames, keyboard scripts, tape/snapshot loading and PPM screenshots for automated tests and acceptance runs.

## Requirements and Build

- **Rust stable**, edition 2024. The `rfd 0.18` dependency requires **rustc ≥ 1.92** (tested with `rustc 1.100.1`, macOS 15.6.1 arm64).
- The crates are cross-platform (macOS/Linux/Windows); development and acceptance were performed on macOS.
- Dependencies: `zx-core` has no external dependencies (standard library only); `zx-cli` uses only the standard library and the local `zx-core` (no external crates); `zx-app` uses `winit 0.30.13`, `softbuffer 0.4.8`, `cpal 0.18.2`, `rfd 0.18.0`. All our crates use `#![forbid(unsafe_code)]`.
- **No ROM is included in the repository.** You need your own `48.rom` file (original ZX Spectrum 48K ROM, exactly **16 384 bytes**). By default `zx-spectrum` looks for `roms/48.rom`; use `--rom <path>` to override (for `zx-cli`, `--rom` is required). The `roms/` directory is in `.gitignore`.

Build the release binaries:

```bash
cargo build --release
```

The build produces:

- `target/release/zx-spectrum` — GUI frontend;
- `target/release/zx-cli` — headless utility.

ROMs, games, demos and screenshots are not committed: `roms/`, `games/`, `target/` are excluded via `.gitignore`.

## GUI Quick Start

```bash
cargo run --release -p zx-app -- --rom roms/48.rom [file]
```

Or use the built binary:

```bash
target/release/zx-spectrum [--rom <path>] [file]
```

- `--rom <path>` — path to the 16 KiB ROM; defaults to `roms/48.rom`; the flag may appear anywhere in the argument list.
- `[file]` — one optional positional file: `.tap`, `.tzx`, `.sna` or `.z80`. A read/parse error does not close the window: the message goes to stderr and to the window title.
- `--help` / `-h` — print usage and exit with code 0. Unknown flags, duplicate `--rom`, multiple files, or a missing value are errors prefixed with `zx-spectrum:` and exit with code 1.
- A ROM read/size error exits with code 1 and no window is created.

The window opens with title `ZX Spectrum 48K` and size 896 × 624 (minimum inner size 448 × 312). The 448 × 312 frame is scaled with **integer nearest-neighbor** and centred, with black bars. Windowed resizing is proportional: the content size is snapped to the nearest exact `448×k × 312×k` (in physical pixels), so the border always fills the window without non-proportional stretching. Fullscreen mode fits the frame with integer scaling and black bars. The title shows the loaded file name, tape state `[■]`/`[▶]`, and the last load error `— ошибка: …`.

A file can be loaded in three ways: via the command line, by drag-and-drop onto the window, or through the `Cmd+O` dialog (filter `.tap/.tzx/.sna/.z80`).

Audio is sent to the default output device (mono beeper samples are duplicated to all device channels). If the audio device is unavailable or its format is unsupported, the application prints a warning to stderr and continues with a 50.08 Hz timer.

## Controls

| Key / shortcut | Action |
| --- | --- |
| `A`–`Z`, `0`–`9` | the matching Spectrum keys (`A`…`Z`, `0`…`9`) |
| `Enter` | `Enter` |
| `Space` | `Space` and Kempston Fire |
| Left Shift | Caps Shift |
| Right Shift | Symbol Shift |
| Arrow keys ← ↓ ↑ → | Spectrum keys `5`/`6`/`7`/`8` and Kempston left/down/up/right |
| `Backspace` | Caps Shift + `0` (Delete) |
| `Escape` | Caps Shift + `Space` (Break), without Kempston Fire |
| `"` | Symbol Shift + `P` (double quote) |
| `,` | Symbol Shift + `N` |
| `.` | Symbol Shift + `M` |
| `/` | Symbol Shift + `V` |
| `;` | Symbol Shift + `O` |
| `-` | Symbol Shift + `D` |
| `\` | Symbol Shift + `F` |
| `[` | Symbol Shift + `Y` |
| `]` | Symbol Shift + `T` |
| `Tab` (hold) | turbo mode (see below) |
| `F11` or `Cmd+Ctrl+F` | toggle fullscreen |
| `Cmd+O` | open file dialog for `.tap/.tzx/.sna/.z80` |
| `Cmd+R` | reset the machine |
| `Cmd+P` | play/stop tape |
| `Cmd+←` | rewind tape to the beginning (paused) |

`Cmd` is the **Super** key (`⌘` on macOS). Other `Cmd`/Super combinations are not passed to the Spectrum and stay with the system. Other Spectrum symbols are typed with Right Shift (Symbol Shift) + the corresponding letter, e.g. Right Shift + `P` is `"`.

Key auto-repeat is ignored. When the window loses focus, all held keys and the Kempston joystick are released and turbo mode is disabled.

## Tape

1. Insert a `.tap`/`.tzx` tape: via the command line, drag-and-drop onto the window, or `Cmd+O`. Insertion **rewinds the tape to the start and pauses it** — the title shows `— <file name> [■]`.
2. In BASIC type `LOAD ""` and press `Enter`. On 48K BASIC, the `J` key inserts the `LOAD` keyword; quotes can be entered with the `"` key (physical quote key) or by pressing Symbol Shift + `P` twice (Right Shift + `P`).
3. Press `Cmd+P` — the tape starts playing and the title changes to `[▶]`. Loading is performed by the real 48K ROM at full accuracy, with no traps or autostart; hold `Tab` to speed it up.
4. `Cmd+P` stops and resumes the tape (`[■]`/`[▶]`); `Cmd+←` rewinds to the start and pauses. At the end of the tape playback stops automatically and the title returns to `[■]`.
5. `Cmd+R` resets the machine: RAM is preserved, an inserted tape stays inserted at the start and paused, and the load error is cleared.

Loading a `.sna`/`.z80` **ejects the tape** (no tape symbol in the title) and starts the snapshot state. `LOAD ""` does not modify the ROM and never interferes with it.

If a file cannot be read or parsed, the machine state and the previous loaded file name stay unchanged; the error is shown in the window title (`— ошибка: …`) and duplicated to stderr.

## Supported Formats and Limitations

Supported:

- **`.tap`** — standard TAP blocks.
- **`.tzx`** (v1.20) — blocks `0x10`–`0x14` (standard speed, turbo speed, pure tone, pulse sequence, pure data), `0x20`–`0x25` (pause/stop, group start/end, jump, loop start/end), `0x2A` (stop in 48K mode) and metadata `0x30`, `0x31`, `0x32`, `0x33`, `0x35`, `0x5A`. Unsupported blocks (for example `0x15` direct recording, `0x18`, `0x19` generalized data, `0x2B` and others) produce an explicit load error instead of being silently ignored.
- **`.sna`** — 48K snapshots (49 179 bytes).
- **`.z80`** — v1, v2 and v3 for 48K (including RLE-compressed pages; nonstandard extended header lengths are rejected).

Out of scope:

- 16K, 128K, +2/+2A/+3 and clones (Pentagon, Scorpion, Timex, etc.);
- AY-3-8910 and 128K music (only the 48K beeper is emulated);
- Kempston mouse, Multiface, Currah Microspeech and other peripherals;
- recording (RZX, audio/video, saving to tape);
- saving snapshots and save states;
- settings, menus, config files, gamepads, networking and a GUI debugger.

128K snapshots, unsupported TZX blocks, corrupt and missing files are rejected with a clear error (in the window title and stderr) without panicking.

## Turbo

Hold `Tab`: emulation runs without pacing (frame after frame as fast as the machine can produce them) and audio is muted — the audio stream is paused and the buffer is cleared. Releasing `Tab` restores normal pacing and audio. Losing window focus also disables turbo. Turbo does not change cycle-exact machine behaviour and uses no loading traps — it simply runs the same frames faster.

## `zx-cli`

```text
zx-cli run --rom <file> [--tape <file> [--tape-play-frame N] | --snapshot <file>]
           [--frames N] [--screenshot <file.ppm>] [--keys <file>]
zx-cli --help
```

- `--rom <file>` — 16 KiB ROM (required).
- `--tape <file>` — insert a `.tap`/`.tzx` (rewind + pause). `--tape-play-frame N` presses Play at frame `N` (0-based; equivalent to `Cmd+P`); without it the tape remains paused.
- `--snapshot <file>` — load `.sna`/`.z80` (incompatible with `--tape`).
- `--frames N` — number of frames to run (default 50).
- `--screenshot <file.ppm>` — save the last frame as binary PPM P6 **448 × 312** (419 343 bytes).
- `--keys <file>` — keyboard script.
- `-h`/`--help` — usage. Argument and load errors are printed to stderr with the `zx-cli:` prefix and return exit code 1.

Keyboard script format: one event per line

```text
<frame> <KeyName> <down|up>
```

Frame numbers are 0-based; an event is applied before running the corresponding frame. Empty lines and lines starting with `#` are ignored. `KeyName` is a Spectrum key name from `zx_core::input::SpectrumKey`: `CapsShift`, `SymbolShift`, `Enter`, `Space`, `A`…`Z`, `Num0`…`Num9`. Example:

```text
# cold boot 300 frames, then LOAD "" + Enter
300 J down
304 J up
308 SymbolShift down
308 P down
312 P up
316 P down
320 P up
324 SymbolShift up
324 Enter down
328 Enter up
```

Ready-made scripts:

- [`testdata/scripts/load_tape.scr`](testdata/scripts/load_tape.scr) — shared `LOAD ""` + Enter prefix for TAP/TZX programs (with `--tape-play-frame 380`);
- [`testdata/scripts/load.scr`](testdata/scripts/load.scr) — the same input plus extra `Enter` taps for scrolling `z80memptr` output.

Example of loading a real game:

```bash
cargo run --release -p zx-cli -- run --rom roms/48.rom \
  --tape games/acceptance/berzerk.tap \
  --keys testdata/scripts/load_tape.scr \
  --tape-play-frame 380 \
  --frames 20000 \
  --screenshot target/berzerk.ppm
```

Snapshot example:

```bash
target/release/zx-cli run --rom roms/48.rom \
  --snapshot games/acceptance/solomon_part3.sna \
  --frames 100 --screenshot target/solomon.ppm
```

Files in `games/acceptance/` are local acceptance materials and are not part of the repository; use your own `.tap`/`.tzx`/`.sna`/`.z80` for your runs. PPM files can be viewed or converted, for example on macOS: `sips -s format png target/berzerk.ppm --out target/berzerk.png`.

## Tests and Acceptance

```bash
cargo test --workspace
cargo test --release -p zx-core --test z80test -- --ignored
```

- `cargo test --workspace` — unit and integration tests for the core (CPU, ULA, contention, floating bus, video, audio, tape, snapshots), frontend (`render`, `input`, `session`, `audio`, `pacing`, arguments) and `zx-cli`. The `boot_rom` integration test with a real ROM is skipped when `roms/48.rom` is absent; the long `z80test` tests are marked `#[ignore]` and are not run by `cargo test --workspace` (they appear as `ignored`) — use the separate command below for them.
- `cargo test --release -p zx-core --test z80test -- --ignored` — 6 long tests from **raxoft z80test 1.2a** (Patrik Rak, MIT license): `z80doc`, `z80full`, `z80flags`, `z80docflags`, `z80ccf`, `z80memptr`. `roms/48.rom` is required; without it the tests also finish without error (skip). The tests run real TAP files on the real 48K ROM. Source, version and license: [`testdata/z80test/SOURCE.md`](testdata/z80test/SOURCE.md), [`testdata/z80test/license.txt`](testdata/z80test/license.txt).
- Additional checks: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo run -p zx-app -- --help`.

Results of the acceptance runs (timing tests Minfo, ZX Spectrum Timing Tests 48K, ULA Test 3; demos Aura Tunnel and Another World; games Berzerk, Minesweeper 48, Snaked, Cheril of the Bosque, Sir Ababol, Solomon's Key Part Three), their sources, file SHA-256 hashes, commands and limitations are collected in [`docs/compatibility.md`](docs/compatibility.md). ROMs, games and demos are not committed; `testdata/` contains only free test materials with attribution and licenses.

## Project Structure

- `crates/zx-core` — emulator library with no external dependencies: Z80 CPU, 48K ULA, memory, bus and ports, video, beeper/audio, tape (`tap`, `tzx`), snapshots (`sna`, `z80`), input and the `Machine` API.
- `crates/zx-app` — `zx-spectrum` binary: winit/softbuffer window, frame scaling, input and hotkeys, loading/title session, cpal audio output, pacing/turbo and the rfd dialog.
- `crates/zx-cli` — `zx-cli` binary: headless frame runner, keyboard scripts, PPM screenshots.
- `testdata` — free test programs (`testdata/z80test/` with `SOURCE.md` and `license.txt`) and keyboard scripts (`testdata/scripts/`).
- `docs` — design and plans (`docs/superpowers/`), compatibility report (`docs/compatibility.md`).
- `roms/`, `games/` — local ROMs and acceptance materials (in `.gitignore`, not part of the repository).

---

<a id="russian"></a>

# ZX Spectrum 48K — эмулятор на Rust

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/rust-edition%202024-orange.svg)](https://www.rust-lang.org/)

[English](#zx-spectrum-48k-emulator-in-rust) | **Русский**

## Что это

Эмулятор ZX Spectrum 48K, написанный с нуля на Rust:

- **Z80** (`crates/zx-core`): все документированные и недокументированные инструкции и префиксы (CB, ED, DD/FD, DDCB/FDCB, SLL, IXH/IXL/IYH/IYL), точные флаги (включая X/Y и MEMPTR), регистр R, режимы прерываний 0/1/2, HALT, задержка EI, тактовые задержки M-циклов и внутренних тактов.
- **Машина 48K**: ПЗУ 16 КиБ + ОЗУ 48 КиБ, PAL-кадр 69 888 тактов (224 × 312, ~50,08 Гц), ULA 48K с контеншном памяти и портов, floating bus, точным покадровым видео 448 × 312 (активное поле 256 × 192, бордюр, атрибуты, вспышка, эффекты середины строки/кадра) и бипером (порт `0xFE`, бит 4) с привязкой к тактам.
- **Лента**: `.tap` и `.tzx` (подмножество блоков TZX) с точной временной диаграммой импульсов, без «трепов» и перехватов ПЗУ.
- **Снапшоты**: загрузка `.sna` (48K) и `.z80` (v1/v2/v3 для 48K).
- **Фронтенд `zx-spectrum`** (`crates/zx-app`): нативное окно (winit + softbuffer), ввод с клавиатуры, звук (cpal), диалог открытия файла (rfd), drag-and-drop, турбо-режим, полноэкранный режим.
- **Headless-утилита `zx-cli`** (`crates/zx-cli`): прогон заданного числа кадров, скрипт нажатий клавиш, загрузка ленты/снапшота и сохранение кадра в PPM для автотестов и приёмки.

## Требования и сборка

- **Rust stable**, edition 2024. Для зависимости `rfd 0.18` требуется **rustc ≥ 1.92** (проверено на `rustc 1.100.1`, macOS 15.6.1 arm64).
- Крейты кроссплатформенные (macOS/Linux/Windows); разработка и приёмка выполнялись на macOS.
- Зависимости: `zx-core` — без внешних зависимостей (только стандартная библиотека), `zx-cli` — только стандартная библиотека и локальный `zx-core` (внешних крейтов нет); `zx-app` — `winit 0.30.13`, `softbuffer 0.4.8`, `cpal 0.18.2`, `rfd 0.18.0`. В коде крейтов используется `#![forbid(unsafe_code)]`.
- **ПЗУ в репозиторий не входит.** Для запуска нужен собственный файл `48.rom` (оригинальное ПЗУ ZX Spectrum 48K, ровно **16 384 байта**). По умолчанию `zx-spectrum` ищет его в `roms/48.rom`; путь можно задать флагом `--rom <путь>` (у `zx-cli` флаг `--rom` обязателен). Каталог `roms/` в `.gitignore`.

Сборка release-версии:

```bash
cargo build --release
```

После сборки появятся бинарники:

- `target/release/zx-spectrum` — GUI-фронтенд;
- `target/release/zx-cli` — headless-утилита.

ROM, игры, демо и скриншоты в репозиторий не коммитятся: `roms/`, `games/`, `target/` исключены через `.gitignore`.

## Быстрый старт GUI

```bash
cargo run --release -p zx-app -- --rom roms/48.rom [файл]
```

или собранным бинарником:

```bash
target/release/zx-spectrum [--rom <путь>] [файл]
```

- `--rom <путь>` — путь к 16-КиБ ПЗУ; по умолчанию `roms/48.rom`; флаг можно указывать в любом месте строки аргументов.
- `[файл]` — необязательный один позиционный файл: `.tap`, `.tzx`, `.sna` или `.z80`. Ошибка чтения/разбора этого файла не закрывает окно: сообщение выводится в stderr и в заголовок окна.
- `--help` / `-h` — справка и выход с кодом 0. Неизвестные флаги, дубли `--rom`, несколько файлов, отсутствие значения — ошибка с префиксом `zx-spectrum:` и кодом 1.
- Ошибка чтения/размера ROM — код 1, окно не создаётся.

Окно открывается с заголовком `ZX Spectrum 48K` и размером 896 × 624 (минимальный внутренний размер 448 × 312). Кадр 448 × 312 масштабируется **целочисленно nearest-neighbor** и центрируется, поля чёрные. В оконном режиме размеры окна пропорциональны кадру: содержимое подтягивается к ближайшему точному `448×k × 312×k` (в физических пикселях), поэтому бордюр всегда заполняет окно без непропорционального растяжения. В полноэкранном режиме кадр вписывается целочисленным масштабом с чёрными полями. В заголовке отображаются имя загруженного файла, состояние ленты `[■]`/`[▶]` и последняя ошибка загрузки `— ошибка: …`.

Файл можно загрузить тремя способами: аргументом командной строки, перетаскиванием (drag-and-drop) на окно или через диалог `Cmd+O` (фильтр `.tap/.tzx/.sna/.z80`).

Звук выводится через устройство вывода по умолчанию (моно-сэмплы бипера дублируются на все каналы устройства). Если аудиоустройство недоступно или его формат не поддерживается, приложение печатает предупреждение в stderr и продолжает работу по таймеру 50,08 Гц.

## Управление

| Клавиша / сочетание | Действие |
| --- | --- |
| `A`–`Z`, `0`–`9` | одноимённые клавиши Spectrum (`A`…`Z`, `0`…`9`) |
| `Enter` | `Enter` |
| `Space` | `Space` и Kempston Fire |
| Left Shift | Caps Shift |
| Right Shift | Symbol Shift |
| стрелки ← ↓ ↑ → | клавиши Spectrum `5`/`6`/`7`/`8` и Kempston влево/вниз/вверх/вправо |
| `Backspace` | Caps Shift + `0` (Delete) |
| `Escape` | Caps Shift + `Space` (Break), без Kempston Fire |
| `"` | Symbol Shift + `P` (кавычка) |
| `,` | Symbol Shift + `N` |
| `.` | Symbol Shift + `M` |
| `/` | Symbol Shift + `V` |
| `;` | Symbol Shift + `O` |
| `-` | Symbol Shift + `D` |
| `\` | Symbol Shift + `F` |
| `[` | Symbol Shift + `Y` |
| `]` | Symbol Shift + `T` |
| `Tab` (удержание) | турбо-режим (см. ниже) |
| `F11` или `Cmd+Ctrl+F` | полноэкранный режим вкл/выкл |
| `Cmd+O` | открыть диалог выбора файла `.tap/.tzx/.sna/.z80` |
| `Cmd+R` | сброс машины (Reset) |
| `Cmd+P` | пуск/стоп воспроизведения ленты |
| `Cmd+←` | перемотка ленты в начало (пауза) |

`Cmd` — это клавиша **Super** (`⌘` на macOS). Прочие сочетания с `Cmd`/Super в Spectrum не передаются и остаются системе. Остальные символы Spectrum набираются через Right Shift (Symbol Shift) + соответствующую букву, например Right Shift + `P` — это `"`.

Автоповтор клавиш игнорируется. При потере фокуса окна все удерживаемые клавиши и Kempston-джойстик отпускаются, турбо-режим выключается.

## Лента

1. Вставьте ленту `.tap`/`.tzx`: аргументом командной строки, drag-and-drop на окно или через `Cmd+O`. Вставка **перематывает ленту в начало и ставит на паузу** — в заголовке появляется `— <имя файла> [■]`.
2. В BASIC наберите `LOAD ""` и нажмите `Enter`. В 48K BASIC клавиша `J` в режиме ключевых слов вводит `LOAD`; кавычки можно набрать клавишей `"` (физическая клавиша кавычки) или два раза нажать Symbol Shift + `P` (Right Shift + `P`).
3. Нажмите `Cmd+P` — лента начнёт воспроизводиться, в заголовке появится `[▶]`. Загрузку выполняет настоящий ROM 48K на полной точности, без трепов и автостарта; для ускорения удерживайте `Tab`.
4. `Cmd+P` останавливает и снова запускает ленту (`[■]`/`[▶]`), `Cmd+←` перематывает её в начало на паузу. В конце ленты транспорт останавливается сам, и заголовок возвращается к `[■]`.
5. `Cmd+R` сбрасывает машину: RAM сохраняется, лента (если была вставлена) остаётся в начале на паузе, ошибка загрузки сбрасывается.

Загрузка `.sna`/`.z80` **вынимает ленту** из магнитофона (символа ленты в заголовке нет) и запускает состояние из снапшота. `LOAD ""` не изменяет ROM и никак не вмешивается в его работу.

Если файл не удалось прочитать или разобрать, машина и имя предыдущего загруженного файла не меняются, а ошибка показывается в заголовке окна (`— ошибка: …`) и дублируется в stderr.

## Форматы и ограничения

Поддерживаются:

- **`.tap`** — стандартные блоки TAP.
- **`.tzx`** (v1.20) — блоки `0x10`–`0x14` (standard speed, turbo speed, pure tone, pulse sequence, pure data), `0x20`–`0x25` (pause/stop, group start/end, jump, loop start/end), `0x2A` (stop in 48K mode) и метаданные `0x30`, `0x31`, `0x32`, `0x33`, `0x35`, `0x5A`. Неподдерживаемые блоки (например, `0x15` direct recording, `0x18`, `0x19` generalized data, `0x2B` и другие) дают явную ошибку загрузки, а не игнорируются молча.
- **`.sna`** — 48K-снапшоты (49 179 байт).
- **`.z80`** — v1, v2 и v3 для 48K (включая RLE-сжатые страницы; нестандартная длина расширенного заголовка отклоняется).

Вне объёма проекта:

- 16K, 128K, +2/+2A/+3 и клоны (Pentagon, Scorpion, Timex и др.);
- AY-3-8910 и музыка 128K (эмулируется только бипер 48K);
- Kempston mouse, Multiface, Currah Microspeech и прочая периферия;
- запись (RZX, аудио/видео, сохранение на ленту);
- сохранение снапшотов и save states;
- настройки, меню, конфиг-файлы, геймпады, сеть и GUI-отладчик.

128K-снапшоты, неподдерживаемые блоки TZX, битые и отсутствующие файлы отклоняются с понятной ошибкой (в заголовке окна и stderr) без паники.

## Турбо

Удерживайте `Tab`: эмуляция идёт без ожидания темпа (кадр за кадром на максимальной скорости, ограниченной только производительностью машины), звук на это время отключается — аудиопоток ставится на паузу, буфер очищается. После отпускания `Tab` возвращается обычный темп и звук. Потеря фокуса окна также выключает турбо. Турбо не меняет такт-в-такт поведение машины и не использует трепы загрузки — это просто ускоренный прогон тех же кадров.

## `zx-cli`

```text
zx-cli run --rom <файл> [--tape <файл> [--tape-play-frame N] | --snapshot <файл>]
           [--frames N] [--screenshot <файл.ppm>] [--keys <файл>]
zx-cli --help
```

- `--rom <файл>` — ПЗУ 16 КиБ (обязательно).
- `--tape <файл>` — вставить `.tap`/`.tzx` (перемотка + пауза). `--tape-play-frame N` нажимает Play на кадре `N` (0-based; аналог `Cmd+P`); без него лента останется на паузе.
- `--snapshot <файл>` — загрузить `.sna`/`.z80` (несовместим с `--tape`).
- `--frames N` — число кадров для прогона (по умолчанию 50).
- `--screenshot <файл.ppm>` — сохранить последний кадр в PPM P6 **448 × 312** (419 343 байта).
- `--keys <файл>` — скрипт клавиш.
- `-h`/`--help` — справка. Ошибки аргументов и загрузки печатаются в stderr с префиксом `zx-cli:` и дают код возврата 1.

Формат скрипта клавиш: одна строка — одно событие

```text
<кадр> <KeyName> <down|up>
```

Номер кадра 0-based; событие применяется перед выполнением соответствующего кадра. Пустые строки и строки, начинающиеся с `#`, игнорируются. `KeyName` — имя клавиши Spectrum из `zx_core::input::SpectrumKey`: `CapsShift`, `SymbolShift`, `Enter`, `Space`, `A`…`Z`, `Num0`…`Num9`. Пример:

```text
# холодная загрузка 300 кадров, затем LOAD "" + Enter
300 J down
304 J up
308 SymbolShift down
308 P down
312 P up
316 P down
320 P up
324 SymbolShift up
324 Enter down
328 Enter up
```

Готовые скрипты:

- [`testdata/scripts/load_tape.scr`](testdata/scripts/load_tape.scr) — общий префикс `LOAD ""` + Enter для TAP/TZX-программ (с `--tape-play-frame 380`);
- [`testdata/scripts/load.scr`](testdata/scripts/load.scr) — тот же ввод и дополнительные нажатия `Enter` для прокрутки вывода `z80memptr`.

Пример загрузки реальной игры:

```bash
cargo run --release -p zx-cli -- run --rom roms/48.rom \
  --tape games/acceptance/berzerk.tap \
  --keys testdata/scripts/load_tape.scr \
  --tape-play-frame 380 \
  --frames 20000 \
  --screenshot target/berzerk.ppm
```

Пример снапшота:

```bash
target/release/zx-cli run --rom roms/48.rom \
  --snapshot games/acceptance/solomon_part3.sna \
  --frames 100 --screenshot target/solomon.ppm
```

Файлы в `games/acceptance/` — локальные приёмочные материалы, в репозиторий они не входят; для своих прогонов подставьте свои `.tap`/`.tzx`/`.sna`/`.z80`. PPM можно посмотреть или конвертировать, например на macOS: `sips -s format png target/berzerk.ppm --out target/berzerk.png`.

## Тесты и приёмка

```bash
cargo test --workspace
cargo test --release -p zx-core --test z80test -- --ignored
```

- `cargo test --workspace` — юнит- и интеграционные тесты ядра (CPU, ULA, контеншн, floating bus, видео, звук, лента, снапшоты), фронтенда (`render`, `input`, `session`, `audio`, `pacing`, аргументы) и `zx-cli`. Интеграционный тест `boot_rom` с реальным ПЗУ пропускается, если `roms/48.rom` отсутствует; длинные тесты `z80test` помечены `#[ignore]` и в `cargo test --workspace` не выполняются (видны как `ignored`) — для них нужна отдельная команда ниже.
- `cargo test --release -p zx-core --test z80test -- --ignored` — 6 длинных тестов набора **raxoft z80test 1.2a** (Patrik Rak, лицензия MIT): `z80doc`, `z80full`, `z80flags`, `z80docflags`, `z80ccf`, `z80memptr`. Нужен `roms/48.rom`; без него тесты также завершаются без ошибки (skip). Тесты гоняют реальные TAP-файлы на настоящем ROM 48K. Источник, версия и лицензия: [`testdata/z80test/SOURCE.md`](testdata/z80test/SOURCE.md), [`testdata/z80test/license.txt`](testdata/z80test/license.txt).
- Дополнительно: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo run -p zx-app -- --help`.

Результаты приёмочных прогонов (тайминговые тесты Minfo, ZX Spectrum Timing Tests 48K, ULA Test 3; демо Aura Tunnel и Another World; игры Berzerk, Minesweeper 48, Snaked, Cheril of the Bosque, Sir Ababol, Solomon's Key Part Three), источники, SHA-256 файлов, команды и ограничения собраны в [`docs/compatibility.md`](docs/compatibility.md). ROM, игры и демо в репозиторий не коммитятся; в `testdata/` лежат только свободные тестовые материалы с указанием источника и лицензии.

## Структура

- `crates/zx-core` — библиотека эмулятора без внешних зависимостей: CPU Z80, ULA 48K, память, шина и порты, видео, бипер/аудио, лента (`tap`, `tzx`), снапшоты (`sna`, `z80`), ввод и `Machine` API.
- `crates/zx-app` — бинарник `zx-spectrum`: окно winit/softbuffer, масштабирование кадра, ввод и горячие клавиши, сессия загрузки/заголовка, аудиовыход cpal, темп/турбо и диалог rfd.
- `crates/zx-cli` — бинарник `zx-cli`: headless-прогон кадров, скрипт клавиш, PPM-скриншоты.
- `testdata` — свободные тестовые программы (`testdata/z80test/` с `SOURCE.md` и `license.txt`) и скрипты клавиш (`testdata/scripts/`).
- `docs` — дизайн и планы (`docs/superpowers/`), отчёт о совместимости (`docs/compatibility.md`).
- `roms/`, `games/` — локальные ПЗУ и приёмочные материалы (в `.gitignore`, в репозиторий не входят).
