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
- `MachineBus::contend_internal` для адресов `0x4000..=0x7FFF` считает ожидания потактово по тому же паттерну `6,5,4,3,2,1,0,0`, что и `contend_read_no_mreq` (Ferranti ULA);
- все внутренние такты CPU (`JR`, `DJNZ`, `INC/DEC rr`, `ADD/ADC/SBC HL`, `PUSH/CALL/RET cc/RST`, `EX (SP),HL`, `LD SP,HL`, `LD I/R`, `RLD/RRD`, блочные операции, `DDCB/FDCB`, `(HL)/(IX+d)` и т. п.) передают реальный адрес на шине адреса (`IR`, `HL`, `DE`, `BC`, `WZ`/`IX+d`, адрес байта смещения/операнда, `SP`).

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

(заполняется в Task 7)

## Известные ограничения

- Поддерживается только ZX Spectrum 48K; 16K, 128K/+2/+2A/+3, Pentagon, Scorpion, Timex и другие клоны не эмулируются.
- Нет AY-3-8910 и музыки 128K — только бипер 48K (бит 4 порта `0xFE`).
- TZX: поддерживается подмножество блоков (стандартные/турбо-блоки, паузы, циклы/переходы, метаданные, в т. ч. `0x30`); блок `0x15` (direct recording) и прочие нестандартные блоки отклоняются с `UnsupportedBlock`.
- Снапшоты только загружаются (SNA и Z80 v1/v2/v3 для 48K); сохранение/создание снапшотов не реализовано.
- Нет записи (RZX, аудио/видео, сохранение на ленту); `zx-spectrum` открывает существующие `.tap/.tzx/.sna/.z80`.
- ПЗУ не входит в репозиторий: для запуска нужен локальный `roms/48.rom` (16 384 Б).
