# Совместимость ZX Spectrum 48K

## Как проверялось

Проверки выполнены через реальное ПЗУ 48K `roms/48.rom` (16 384 Б; лежит локально в `roms/`, в репозиторий не коммитится) и headless-раннер `zx-cli` в release-сборке:

```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom ...
```

Общие параметры запуска TAP-программ:

- `--tape games/acceptance/<файл>.tap` — вставка ленты на паузе;
- `--keys testdata/scripts/load_tape.scr` — холодная загрузка 300 кадров, затем набор `LOAD ""` + Enter на реальном 48K BASIC (клавиша `J` даёт ключевое слово `LOAD`, кавычки — два нажатия SymbolShift+P); скрипт не содержит z80memptr-хвоста;
- `--tape-play-frame 380` — старт ленты после набора команды (Space во время загрузки не нажимается);
- `--frames N` — число кадров прогона; `--screenshot target/<файл>.ppm` — последний кадр в PPM P6 448×312 (419 343 Б).

Скриншоты `target/*.ppm` конвертировались в PNG через `sips -s format png <in.ppm> --out <out.png>` и просматривались; в репозиторий они не коммитятся. Скачанные тесты/демо лежат локально в `games/acceptance/` (каталог `games/` в `.gitignore`).

Прохождение Z80-теста `z80test` 1.2a на реальном 48K ROM: **6/6** (`cargo test --release -p zx-core --test z80test -- --ignored`).

## Тайминги, контеншн, ULA, floating bus

| Тест/демо | Версия/автор | Источник | Файл/размер/SHA-256 | Команда/кадры | Результат | Примечания |
| --- | --- | --- | --- | --- | --- | --- |
| Minfo | 2011-08-20, Jan Bobrowski | https://zxe.io/depot/software/ZX%20Spectrum/Minfo%20%282011-08-20%29%28Bobrowski%2C%20Jan%29%5B%21%5D.tap | `games/acceptance/minfo.tap`, 781 Б, SHA-256 `7caff77f607d58e4f3df8b5e69d4cd6803b67d79f19a8298ee2fcc37630c3375` | `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/minfo.tap --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 12000 --screenshot target/minfo.ppm` (exit 0; PPM 419 343 Б) | **pass** | На экране: `Frame time: 69888`, `EI is prefix: yes`, `INT time: 32`, `© 2011 Jan Bobrowski` — совпадает с эталонными значениями 48K. |
| ZX Spectrum Timing Tests 48K v1.0 (Sane Loader) | 2025-05-05, Mark Woodmass | https://zxe.io/depot/software/ZX%20Spectrum/ZX%20Spectrum%20Timing%20Tests%20-%2048K%20v1.0%20%282025-05-05%29%28Woodmass%2C%20Mark%29%28Sane%20Loader%29%5B%21%5D.tap | `games/acceptance/timing48k-sane.tap`, 23 473 Б, SHA-256 `d82a60025f818bc3993c120c1c456e252fa5f638982a208a2a2af93b2ddceb7f` | `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/timing48k-sane.tap --keys games/acceptance/timing48k-sane.scr --tape-play-frame 380 --frames 13000 --screenshot target/timing48k-sane.ppm` (exit 0; PPM 419 343 Б) | **pass** | `TYPE1 (Early) timings detected.` Все тесты (пункты меню 1–35 и варианты 35–37) — `Pass`, итог `All Tests Complete 100% Pass`. Локальный `games/acceptance/timing48k-sane.scr` = `testdata/scripts/load_tape.scr` + `7500 Enter down` / `7504 Enter up` (выбор «blank = all» после загрузки ленты). |
| ULA Test 3 | 2011-08-24, Jan Bobrowski | https://zxe.io/depot/software/ZX%20Spectrum/ULA%20Test%203%20%282011-08-24%29%28Bobrowski%2C%20Jan%29%5B%21%5D.tap | `games/acceptance/ulatest3.tap`, 1 522 Б, SHA-256 `9445d3bd1661c2d5a62e2b3762ebd1ab00af9b319435ae7397bf6eb51462c6c9` | `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/ulatest3.tap --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 12000 --screenshot target/ulatest3.ppm` (exit 0; PPM 419 343 Б) | **pass** | Таблица строк 14329–14473 совпадает с 48K-эталоном (скриншот 2007-0x на zxe.io): 14329 — `FF FF FF FF FF FF FF FF`; 14337 — `FF FF 00 40 01 41 FF FF`; далее `02 42 03 43` … `1E 5E 1F 5F`; 14465/14473 — `FF …`; внизу `14340 iport:FFFF cport:FFFE`, цветная шапка `ULA test 3 by JB`. |

### Найденный и исправленный дефект ядра

При первом прогоне `timing48k-sane.tap` тест `Test 1 {Contended}` (цикл `JR; INC BC; LD BC,(nn); LD (nn),BC`, код исполняется из контеншн-области `0x5B00`) падал:

```text
Test 1 {Contended}
R=77  loop=1036  sp=23305  Fail
Expecting:
R=74  loop=1014  sp=23296
```

Причина: на Ferranti ULA (48K/128K/+2) контеншн распространяется не только на M-циклы с обращением к памяти, но и на внутренние T-такты CPU без `MREQ`, если на шине адреса удерживается адрес из `0x4000..=0x7FFF` (например, 5 внутренних тактов `JR` с адресом байта смещения, 2 такта `INC/DEC rr` с адресом `IR`). Ранее `zx-core` учитывал контеншн только для `read_opcode`/`read_mem`/`write_mem`/I/O; внутренние такты шли без ожиданий, поэтому контеншн-код выполнялся быстрее реального.

Исправление:

- в `Bus` добавлен метод `contend_internal(t, addr, cycles) -> wait` с реализацией по умолчанию `0` (контракт существующих методов не изменён);
- `MachineBus::contend_internal` для адресов `0x4000..=0x7FFF` считает ожидания потактово через `contention_delay`/`CONTENTION_PATTERN` из `crates/zx-core/src/ula.rs` (паттерн `6,5,4,3,2,1,0,0`, Ferranti ULA);
- внутренние такты CPU (`JR`, `DJNZ`, `INC/DEC rr`, `ADD/ADC/SBC HL`, `PUSH/CALL/RET cc/RST`, `EX (SP),HL`, `LD SP,HL`, `LD I/R`, `RLD/RRD`, блочные операции, `DDCB/FDCB`, `(HL)/(IX+d)` и т. п.) передают реальный адрес на шине адреса (`IR`, `HL`, `DE`, `BC`, `WZ`/`IX+d`, адрес байта смещения/операнда, `SP`); исключение — лишний внутренний T-такт M1 NMI в `cpu/mod.rs`, который не проходит через `contend_internal` (на 48K NMI не подключён к ULA, поэтому на практике это не влияет);

После исправления `Test 1 {Contended}` даёт ровно эталонные `R=74 loop=1014 sp=23296 Pass`, а весь набор завершается `All Tests Complete 100% Pass`.

Синтетические регрессионные тесты (без скачанных TAP, в `crates/zx-core/src/machine.rs`):

- `contend_internal_recurrence_and_address_range` — проверяет адресный диапазон `0x4000..=0x7FFF` и потактовую рекуррентность задержек (`contend_internal(14335, 0x5B00, 3) == 12` и др.);
- `jr_in_contended_memory_contends_internal_cycles` — исполняет `JR -2` из `0x5B00` на такте 14335 и проверяет `tstates == 14374` (до исправления было бы `14357`, т. к. 5 внутренних тактов не контеншились); контрольный `JR -2` из `0x9000` даёт `14347` без ожиданий.

## Демо

| Демо | Версия/автор | Источник | Файл/размер/SHA-256 | Команда/кадры | Результат | Примечания |
| --- | --- | --- | --- | --- | --- | --- |
| Aura Tunnel (48K SNA) | danamini (GitHub releases, latest) | https://github.com/danamini/aura-tunnel/releases/latest/download/aura-tunnel.sna | `games/acceptance/aura-tunnel.sna`, 49 179 Б, SHA-256 `43bc4c949c830e08fa920470f7cff5a50cc284c95169b9690ca525a9e6e10ad1` | `cargo run -p zx-cli --release -- run --rom roms/48.rom --snapshot games/acceptance/aura-tunnel.sna --frames 100 --screenshot target/aura-100.ppm` и то же с `--frames 300 --screenshot target/aura-sna.ppm` (оба exit 0; PPM по 419 343 Б) | **pass** | 100 кадров: экран `BRIEFING` с текстом `AURA TUNNEL`, `48K!`, `50 FPS SCENES!`, `TEN SCENES! EVERY!`. 300 кадров: `DOT TUNNEL` — радиальный разноцветный туннель из точек; картинка меняется со временем (PPM SHA-256 `0e7ac3…` и `3127c5…` различаются). |
| Another World intro (TAP) | antirez, `anotherworld-zx-spectrum-48k` (master) | https://raw.githubusercontent.com/antirez/anotherworld-zx-spectrum-48k/master/anotherworld.tap | `games/acceptance/anotherworld.tap`, 35 913 Б, SHA-256 `d114cf1de3c22a9021363b2ea16dc545bec7668ed2d6f86dba0ba5fef35b40c4` | `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/anotherworld.tap --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 12000 --screenshot target/anotherworld.ppm` (exit 0; PPM 419 343 Б) | **pass** | Непустой цветной интро-экран: голубые/синие/белые фигуры на чёрном фоне с чёрным бордюром; лента загрузилась и запустила демо. |

## Игры

Все игры — публичные 48K-релизы, скачанные локально в `games/acceptance/` (каталог `games/` в `.gitignore`; файлы игр, локальные скрипты нажатий и скриншоты в репозиторий не входят). Для TAP/TZX использован общий префикс `testdata/scripts/load_tape.scr` (холодная загрузка `LOAD ""` + Enter, `--tape-play-frame 380`) и локальные скрипты `games/acceptance/<game>.scr` с событиями старта игры; полный набор клавиш старта перечислен ниже. Для снапшотов взяты публичные 48K-файлы из Internet Archive (`solomon_part3`, `.sna` и `.z80` одного и того же меню игры). Все прогоны завершились с кодом 0, PPM-скриншоты имеют размер 419 343 Б (448×312) и просмотрены после конвертации в PNG через `sips`.

В таблице запись «та же команда с ...» означает: берётся полная команда из предыдущей колонки той же строки (титул/меню) и в ней меняются только `--keys`, `--frames` и `--screenshot`; остальные аргументы (`--rom roms/48.rom`, `--tape`/`--snapshot`, `--tape-play-frame`) совпадают. Например, игровой прогон Berzerk целиком: `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/berzerk.tap --keys games/acceptance/berzerk.scr --tape-play-frame 380 --frames 21000 --screenshot target/berzerk-play.ppm`.

| Игра/версия/автор | Источник | Формат/размер/SHA-256 | Команда/скрипт/кадры | Результат (титул/игра) | Примечания |
| --- | --- | --- | --- | --- | --- |
| Berzerk (Bootlegger / Jason Bullough, 2016; обновл. 2017-06-16) | https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/berzerk.tap | TAP, `games/acceptance/berzerk.tap`, 29 042 Б, SHA-256 `cb9f90aeeeb7563444e9adb467c443c953ce603fa55e2c8fe8768619e504a842` | Титул: `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/berzerk.tap --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 20000 --screenshot target/berzerk-title.ppm`; игра: та же команда с `--keys games/acceptance/berzerk.scr --frames 21000 --screenshot target/berzerk-play.ppm` (оба exit 0; PPM по 419 343 Б) | **титул + игра** | Титул: `BERSERK`, `KILL THE ROBOTS AND ESCAPE!`, `Hi-Score: 0`, `PRESS FIRE TO PLAY! (Use keys QAOP & M or Space)`, `© Jason Bullough 2016`. Игра (21000 кадров): лабиринт с синими стенами, зелёный игрок, четыре жёлтых робота, `Lives : 5`, `Score : 0`. `berzerk.scr` = `load_tape.scr` + `20500 Space down` / `20600 Space up` (Space — огонь). Currah Microspeech не эмулируется, но игра запускается и играется. |
| Minesweeper 48 v1.0 (Blerkotron, 2017-12-01; `MineSweeper48-v1.0.tap`) | https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/minesweeper48.tap | TAP, `games/acceptance/minesweeper48.tap`, 11 975 Б, SHA-256 `352c390e071ea03b94ef0227e69e828af005bec232968b8b7e3d49859daf9658` | Титул/заставка: `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/minesweeper48.tap --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 20000 --screenshot target/minesweeper48-title.ppm`; игра: та же команда с `--keys games/acceptance/minesweeper48.scr --frames 12000 --screenshot target/minesweeper48-play.ppm` (оба exit 0; PPM по 419 343 Б) | **заставка/ожидание клавиши + игра** | BASIC-загрузчик вызывает `mssc` (распаковка заставки в `0x4800..0x5AFF`), затем `LOAD "mscode" CODE: PAUSE 0: RANDOMIZE USR 32768`, поэтому после загрузки ПЗУ ждёт любую клавишу (`PAUSE 0`), а на экране — заставка. `minesweeper48.scr` = `load_tape.scr` + `10000 Space down` / `10100 Space up`; на `-play` — игровое поле `Best: 9999`, `Flags: 010`, смайлик, `Time`, клетки и узорчатый фон. |
| Snaked (uglifruit / Andy Jenkinson, 2017; обновл. 2017-06-14) | https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/snaked3.tap | TAP, `games/acceptance/snaked3.tap`, 3 588 Б, SHA-256 `a87bb3f31201076debc0e9c283aa9b6331de0e0e99a5c4fcce3c0048e7fb9095` | Титул: `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/snaked3.tap --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 20000 --screenshot target/snaked3-title.ppm`; игра: та же команда с `--keys games/acceptance/snaked3.scr --frames 20700 --screenshot target/snaked3-play.ppm` (оба exit 0; PPM по 419 343 Б) | **меню + игра** | Меню: `Snaked By Andy Jenkinson`, `Difficulty Settings`, `1. Starting Health : 40`, `2. Food Health Boost : 10`, `Any Other Key, Start the game`, `Keys are Q,A,O,P`. `snaked3.scr` = `load_tape.scr` + `20500 Enter down` / `20600 Enter up` (любая клавиша). Игра (20700 кадров): поле, змейка из синих/белых сегментов, фиолетовая еда, шкала `LIFE`, `HI : 0`, подпись `SNAKED By Andy Jenkinson 2017`. Без ввода змейка быстро умирает от голода: уже на 21000 кадрах экран показывает `Starved your snake! You scored 0`, поэтому скриншот игры снят на 20700 кадрах. |
| Cheril of the Bosque (Mojon Twins, 2010-02-01; Pretujao 2010 vol #2) | https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/cherilofthebosque.tzx | TZX, `games/acceptance/cherilofthebosque.tzx`, 37 565 Б, SHA-256 `0766c6d602444d7d3f89d9fe6ba4e7359e8d42480737afea47847c9185881b38` | Титул: `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/cherilofthebosque.tzx --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 20000 --screenshot target/cherilofthebosque-title.ppm`; игра: та же команда с `--keys games/acceptance/cherilofthebosque.scr --frames 22000 --screenshot target/cherilofthebosque-play.ppm` (оба exit 0; PPM по 419 343 Б) | **меню + игра** | TZX standard + metadata `0x30`. Меню: логотип `Cheril of the bosque`, `1 KEYBOARD / 2 KEMPSTON / 3 SINCLAIR`, `© 2010 MOJON TWINS`. `cherilofthebosque.scr` = `load_tape.scr` + `18000 Num1 down` / `18200 Num1 up` (удержание `1` — Keyboard; короткое нажатие в 4 кадра меню не успевало принять). Игра: экран джунглей с Черил, врагами/объектами и счётчиками в HUD. |
| Sir Ababol (Mojon Twins, 2010-07-07) | https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/sirababol.tzx | TZX, `games/acceptance/sirababol.tzx`, 37 320 Б, SHA-256 `99734c6d10f3d2fc71d51ca3c4883dd45dd16b8051b200127c607affa315bf0e` | Титул: `cargo run -p zx-cli --release -- run --rom roms/48.rom --tape games/acceptance/sirababol.tzx --keys testdata/scripts/load_tape.scr --tape-play-frame 380 --frames 20000 --screenshot target/sirababol-title.ppm`; игра: та же команда с `--keys games/acceptance/sirababol.scr --frames 22000 --screenshot target/sirababol-play.ppm` (оба exit 0; PPM по 419 343 Б) | **меню + игра** | TZX standard + metadata `0x30`. Меню: `Sir Ababol`, `1.KEYS / 2.KEMPSTON / 3.SINCLAIR`, `DEDICATED TO EIGHTY JR. AND JOFFA`, `SIR ABABOL - THE MOJON TWINS`. `sirababol.scr` = `load_tape.scr` + `18000 Num1 down` / `18200 Num1 up` (удержание `1` — Keys). Игра: платформенный уровень с игроком, врагами/объектами и HUD `Life`/`Items`/`Keys`. |
| Solomon's Key: Part Three (48K-конверсия Probe Software; адаптация комнат RIC, 2024; © 1987 Tecmo; архив `solomon_part3`, загружен 2025-02-21) | https://archive.org/download/solomon_part3/solomon_part3.sna | SNA 48K, `games/acceptance/solomon_part3.sna`, 49 179 Б, SHA-256 `1245ba8e135f5994bde1ab21f76410c6bd642255a494eefe7cb9ff94d9b0ae53` | Меню: `cargo run -p zx-cli --release -- run --rom roms/48.rom --snapshot games/acceptance/solomon_part3.sna --frames 100 --screenshot target/solomon-sna.ppm`; игра: `cargo run -p zx-cli --release -- run --rom roms/48.rom --snapshot games/acceptance/solomon_part3.sna --keys games/acceptance/solomon_part3.scr --frames 1000 --screenshot target/solomon_part3-sna-play.ppm` (оба exit 0; PPM по 419 343 Б) | **меню + игра** | Формат: ровно 49 179 Б (48K SNA), SP=`0xFFF8`, PC=`0xBF78` (читается из стека), IM 1, border 0. Меню: `Solomon's Key Part Three`, `CONVERSION BY PROBE SOFTWARE / ROOMS ADAPTATION BY RIC 2024`, пункты `1 START GAME` … `5 KEMPSTON`, `SOLOMON'S KEY (C) 1987 TECMO`. `solomon_part3.scr` = `100 Num1 down` / `300 Num1 up` (удержание `1` — Start Game). Игра: платформенный уровень с блоками, врагами, файерболом и HUD `SCORE/BONUS/FIREBALLS/LIVES`; PPM игрового экрана SHA-256 `9d8503dcbece973e1a92fd97258d5cf33cd126fb7a11b6bb3e9393b6f0d265b5`. |
| Solomon's Key: Part Three (та же игра и источник, файл `.z80`) | https://archive.org/download/solomon_part3/solomon_part3.z80 | Z80 v3 48K, `games/acceptance/solomon_part3.z80`, 40 378 Б, SHA-256 `7fb03abe7f6d66767d3a2dfdcd611941014164656931f4454f3ecaf90a377d29` | Меню: `cargo run -p zx-cli --release -- run --rom roms/48.rom --snapshot games/acceptance/solomon_part3.z80 --frames 100 --screenshot target/solomon-z80.ppm`; игра: `cargo run -p zx-cli --release -- run --rom roms/48.rom --snapshot games/acceptance/solomon_part3.z80 --keys games/acceptance/solomon_part3.scr --frames 1000 --screenshot target/solomon_part3-z80-play.ppm` (оба exit 0; PPM по 419 343 Б) | **меню + игра** | Формат: Z80 v3, длина расширенного заголовка 54 Б (полный заголовок 32+54=86 Б), hardware mode 0 (48K), PC=`0xBF78`, SP=`0xFFFA`, IM 1, border 0; сжатые страницы 4, 5, 8 (48K-раскладка). Скриншот меню на 100 кадрах побитово совпадает с `.sna` (PPM SHA-256 `c96db25ebb63f75fa3d42622bfe007d94dabf9d986796b4e01bb78dfc5172e2e`); после `1` — тот же игровой экран (PPM SHA-256 `9d8503dcbece973e1a92fd97258d5cf33cd126fb7a11b6bb3e9393b6f0d265b5`, совпадает с `.sna`). |

Клавиши старта в локальных скриптах `games/acceptance/*.scr`:

- `berzerk.scr` — `Space` (fire) на 20500–20600 кадрах;
- `minesweeper48.scr` — `Space` (любая клавиша) на 10000–10100 кадрах после `PAUSE 0`;
- `snaked3.scr` — `Enter` (любая клавиша) в меню сложности на 20500–20600 кадрах;
- `cherilofthebosque.scr` — `1` (Keyboard) с удержанием на 18000–18200 кадрах;
- `sirababol.scr` — `1` (Keys) с удержанием на 18000–18200 кадрах;
- `solomon_part3.scr` — `1` (Start Game) с удержанием на 100–300 кадрах (для `.sna` и `.z80`).

Для смены управления/меню Mojon Twins и Solomon's Key требуется удержание цифровой клавиши (200 кадров); короткое нажатие в 4 кадра эти меню не регистрировали. Дефектов ядра/CLI при прогоне игр не обнаружено: все игры загрузились с реального 48K ROM/ленты или снапшота и стартовали в игровой процесс.

## Известные ограничения

- Поддерживается только ZX Spectrum 48K; 16K, 128K/+2/+2A/+3, Pentagon, Scorpion, Timex и другие клоны не эмулируются.
- Нет AY-3-8910 и музыки 128K — только бипер 48K (бит 4 порта `0xFE`). Периферия вроде Currah Microspeech не эмулируется (Berzerk запускается и играется без синтеза речи).
- TZX: поддерживается подмножество блоков (стандартные/турбо-блоки, паузы, циклы/переходы, метаданные, в т. ч. `0x30`); блок `0x15` (direct recording) и прочие нестандартные блоки отклоняются с `UnsupportedBlock`.
- Снапшоты только загружаются (SNA и Z80 v1/v2/v3 для 48K; у Z80 v2 длина расширенного заголовка 23 Б, у v3 — 54/55 Б); сохранение/создание снапшотов не реализовано. Нестандартные `.z80` с другой длиной расширенного заголовка (например, 31 Б у `SenseOfBalance.z80` с archive.org) отклоняются с `UnsupportedZ80Version`.
- Нет записи (RZX, аудио/видео, сохранение на ленту); `zx-spectrum` открывает существующие `.tap/.tzx/.sna/.z80`.
- ПЗУ не входит в репозиторий: для запуска нужен локальный `roms/48.rom` (16 384 Б).

## Финальная проверка GUI (`zx-spectrum`)

Release-сборка проверена на macOS 15.6.1 (arm64, встроенный Retina-дисплей, устройство вывода «Динамики MacBook Air», 48 кГц, 2 канала). Автоматизированная часть — через Accessibility API (`System Events`/AX) и синтетические нажатия клавиш (`CGEvent`): проверялись заголовок и геометрия окна, изменение размера, полноэкранный режим, горячие клавиши, диалог `Open` и загрузка файлов. Скриншоты содержимого окна снять не удалось: у процесса нет разрешения Screen Recording (`screencapture` возвращает только обои, снимок окна по `CGWindowID` недоступен), поэтому пиксельная картинка в самом окне и ввод в BASIC проверяются косвенно — юнит-тестами `render`/`input` и PPM-скриншотами `zx-cli` (то же ядро, ROM и файлы). Визуальная проверка окна, ввод `LOAD ""` с PC-клавиатуры (включая символы), drag-and-drop и слышимость звука остаются для ручной проверки пользователем.

Подтверждено автоматически в release-GUI:

- окно открывается с заголовком `ZX Spectrum 48K`, внутренний размер 896×624 (внешний 896×652), stderr пуст; изменение размера до 1000×700 работает, попытка 200×100 ограничивается минимумом 448×312 (внешний 448×340);
- `F11` и `Cmd+Ctrl+F` (быстрые тапы по 60 мс) переключают полноэкранный режим туда и обратно (внешний размер 1710×1069 на дисплее 1710×1107);
- запуск с `games/acceptance/berzerk.tap` даёт заголовок `… — berzerk.tap [■]`, с `cherilofthebosque.tzx` — `… — cherilofthebosque.tzx [■]`, с `solomon_part3.sna`/`.z80` — имя без символа ленты; `Cmd+P` меняет `[■]`↔`[▶]`, `Cmd+←` перематывает в `[■]`, `Cmd+R` сбрасывает;
- лента `tiny.tap` (один блок TAP `01 00 00`) после `Cmd+P` доигрывает до конца и без ввода переводит заголовок `[▶]`→`[■]`;
- `Cmd+O` открывает диалог `Open` (повторно после закрытия по `Escape`); через диалог (Cmd+Shift+G, путь, Enter) загружен `solomon_part3.sna` — заголовок `… — solomon_part3.sna`;
- битый `bad.tap`, неподдерживаемый `foo.txt` и отсутствующий файл показывают `— ошибка: …` в заголовке и stderr, окно продолжает работать; `Cmd+R` очищает ошибку;
- `Tab` (удержание 4 с): загрузка CPU ~100% одного ядра против ~36–39% в обычном темпе до оптимизации рендера; после подавления перерисовок неизменного кадра и оптимизации `scale_frame` простой экран BASIC занимает ~11–12% одного ядра (в сэмплинге это в основном `run_frame` ~10%, вызовов `present`/`scale_frame` нет), а динамическое демо Aura Tunnel — ~34–37% (в сэмплинге `present`/CoreGraphics ~20–26%, `scale_frame` ~2,7–3,7%, `run_frame` ~4–5%; на Retina программный `present` остаётся основным ограничением); после отпускания темп и звук возвращаются, stderr пуст;
- аудиоустройство открылось без предупреждений (в сэмплинге видны потоки `cpal-coreaudio-default-output`/CoreAudio); в турбо звук ставится на паузу; на слух звук не проверялся. При переключении полноэкранного режима в одном из ранних прогонов были разовые сообщения `ошибка аудиопотока: A buffer underrun or overrun occurred.` (пауза главного потока на анимации), поток продолжил работу; в финальном прогоне stderr пуст;
- длительный прогон `games/acceptance/solomon_part3.sna` (3 мин 16 с) с вводом стрелок/Space/цифр: процесс жив, RSS ~88–94 МБ без роста, CPU ~36–38% (измерено до оптимизации рендера; после оптимизации динамическая игра в коротком прогоне ~29–34% из-за `present` каждого кадра), stdout/stderr пусты, заголовок `ZX Spectrum 48K — solomon_part3.sna`.

Найденный и исправленный дефект GUI: при быстром тапе `F11` (отпускание во время анимации входа в полноэкранный режим) событие release терялось, `InputState.active` навсегда запоминал `F11`, и последующие нажатия `F11` переставали переключать режим; аналогично `Cmd+O` мог застрять при модальном диалоге. Исправлено: `F11` и hotkey-команды не запоминаются в `active`, а автоповтор отсекается по `KeyEvent::repeat` (тест `input::tests::lost_release_of_hotkeys_and_repeat_events`). Также заголовок синхронизируется после прогона кадров (обновление `[▶]`→`[■]` в конце ленты без ввода) и `ScaleError` реализует `Display`.
