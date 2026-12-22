# zx-core: машина ZX Spectrum 48K (ULA, видео, звук, ввод, Machine) — план реализации (план 2 из 4)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** превратить готовое ядро Z80 (`zx-core::cpu` + `Bus` из плана 1) в работающую машину ZX Spectrum 48K: память, порты, ULA с покадровым рендером до пикселя, контеншн памяти и портов, floating bus, клавиатура/Kempston, бипер, прерывание кадра и публичный API `Machine`, проверенный юнит-тестами, программами на синтетическом ROM и загрузкой настоящего ROM 48K.

**Architecture:** Подход 1 из дизайна. `Machine` владеет `Cpu`, `Ula`, `Audio`, `Memory`, `Keyboard`, `JoystickState`; приватная `MachineBus` реализует `Bus` из плана 1: на каждый вызов с абсолютным тактом `t` она считает контеншн, лениво продвигает ULA (`Ula::advance_to`) и возвращает такты ожидания. Вся геометрия кадра (69 888 T, 312×224) и пиксельная развёртка (2 пикселя на T, 448×312) выведены из `t = tstates`.

**Tech Stack:** Rust edition 2024, только std, `zx-core` без зависимостей, `#![forbid(unsafe_code)]`.

**Spec:** `docs/superpowers/specs/2026-12-21-zx-spectrum-48k-emulator-design.md` (разделы 2, 5, 7.2, 7.4–7.6, 7.9, 8, 9).

## Global Constraints

- Rust stable, edition 2024; `zx-core` — без внешних зависимостей; `unsafe` запрещён.
- Точность до такта и пикселя; никаких приближений в таймингах/контеншне/floating bus.
- Контракт `Bus` из плана 1 не менять: `t` — абсолютный номер **первого** T-такта M-цикла (= `cpu.tstates` на момент вызова); возвращённые `wait` прибавляются к номиналу (опкод 4, память 3, I/O 4, ack 7).
- Никаких ROM/игр в репозитории: `roms/` и `games/` в `.gitignore`; скачанный ROM используется только локально тестом, который вежливо пропускается при его отсутствии.
- Публичные имена и сигнатуры из блоков **Interfaces** не переименовывать; существующие публичные API плана 1 (`Bus`, `Cpu`, `FLAG_*`, `Cpu::step`) не ломать.
- После каждой задачи: `cargo test --workspace` зелёный, без предупреждений компилятора; в конце — коммит.
- Не копировать код GPL-эмуляторов (Fuse и т. п.) — только поведение по документации и тестовым векторам.

### Справочные факты и источники (поведение, не код)

- **Геометрия 48K:** 224 T/строку, 312 строк, 69 888 T/кадр, тактовая CPU 3,5 МГц (кадр ≈ 50,08 Гц). Строки 0–63 — верхний бордюр/ретрайс, 64–255 — активные 192 строки, 256–311 — нижний бордюр. В строке экрана (отсчёт `rel` = 0..223 от начала строки `line = t/224`): пиксели экрана занимают `rel` 4..132 (128 T × 2 пикселя = 256), остальное — бордюр/ретрайс. Рамка кадра, бордюр, экран: 448×312 пикселей (`x = 2·rel`).
- **INT:** ULA держит /INT активным 32 T в начале кадра: `int_active(t) = (t % 69888) < 32`.
- **Контеншн памяти (48K):** адреса `0x4000..=0x7FFF`. Окно: 192 строки, начиная с `FIRST_CONTENTION_TSTATE = 14335` (за 1 T до строки 64), длиной 128 T на строку, паттерн на 8 T: `[6,5,4,3,2,1,0,0]`. Задержка берётся один раз в начале M-цикла доступа по абсолютному `t` (см. `contention_delay`).
- **Выборка экрана ULA (flying/floating bus):** в каждой 8-T группе `g = 0..15` (окно контеншна начинается в `rel = 8g−1`) ULA читает 4 байта в тактах `rel = 8g+2, 8g+3, 8g+4, 8g+5`: bitmap ячейки `2g`, атрибут ячейки `2g`, bitmap ячейки `2g+1`, атрибут ячейки `2g+1`. В абсолютных тактах кадра для строки `k=0` это 14338 (0x4000), 14339 (0x5800), 14340 (0x4001), 14341 (0x5801), затем 4 T простоя (0xFF) и т. д.; для строки `k` прибавляется `224·k`. Источник: Sinclair Wiki «Floating bus», SCREEN_TIMING.md (kosarev/zx), Fuse `spectrum.c` (комментарий: первый байт на 14338, не 14347).
- **Вывод пикселей экрана:** байты группы `g` выводятся в тактах `rel = 8g+4 .. 8g+12` (16 пикселей, по 2 пикселя за T): ячейка `c` (`0..31`) — в тактах `rel = 4+4c .. 8+4c`, пиксели `p = 0..7` (0 — левый, бит 7 bitmap). Первые пиксели экрана появляются в такте 14340 (= 64·224 + 4), а не 14336. Источник: SCREEN_TIMING.md («first two pixels of the screen area are displayed at CPU tick 64*224+4 = 14340»).
- **Бордюр:** цвет (биты 0–2 записи в порт 0xFE) защёлкивается каждые 4 T (такты, кратные 4), 8 пикселей на защёлку; обновление, пришедшее в такт `tw`, действует со следующей защёлки `L = наименьшее кратное 4 ≥ tw` (если `tw % 4 == 0` — с самого `tw`). Пиксели вне окна экрана рисуются цветом защёлкнутого бордюра (обычная палитра, без bright).
- **Палитра (RGB):** normal `[0x000000, 0x0000D7, 0xD70000, 0xD700D7, 0x00D700, 0x00D7D7, 0xD7D700, 0xD7D7D7]`, bright `[0x000000, 0x0000FF, 0xFF0000, 0xFF00FF, 0x00FF00, 0x00FFFF, 0xFFFF00, 0xFFFFFF]` (индексы 0–15: color | bright<<3).
- **Атрибуты:** бит 7 FLASH (меняет ink/paper местами на 16 кадрах из 32: кадры с `((frame >> 4) & 1) == 1`, нумерация кадров с 0), бит 6 BRIGHT, биты 5–3 PAPER, биты 2–0 INK.
- **Порты 48K:** чётные адреса (`port & 1 == 0`) — ULA: чтение — клавиатура/EAR, запись — бордюр (0–2), MIC (3), бипер (4), биты 5–7 игнорируются; KPENTSTON: чтение при `(port & 0x00E1) == 0x0001` (A7–A5 = 0, A0 = 1), биты: 0 вправо, 1 влево, 2 вниз, 3 вверх, 4 fire (активны 1), 5–7 = 0. Всё остальное — «плавающие» порты (floating bus).
- **Чтение порта 0xFE (Issue 3):** биты 0–4 — клавиатурная матрица (0 = нажата; выбираются полуряды, у которых бит `r` старшего байта адреса = 0, выбранные полуряды объединяются по И); бит 5 = 1; бит 6 = `ear_level || last_write_bit4` (лента или бипер); бит 7 = 1. Без нажатий и при `bit4=0, ear=0` чтение даёт 0xBF.
- **Клавиатурная матрица:** 8 полурядов × 5 бит (см. таблицу в `input.rs`).
- **Контеншн I/O (48K, Fuse `periph.c`/`ula.c`, Sinclair Wiki «Contended I/O»):** для I/O M-цикла (номинал 4 T) с адресом порта `P` и стартом `t`:
  - «ранняя» фаза: если `P` в `0x4000..=0x7FFF` — добавить `contention_delay(cur)`; затем `cur += 1`;
  - «поздняя» фаза: если `P` чётный (ULA) — `cur += contention_delay(cur)`, затем `cur += 2`; иначе если `P` в `0x4000..=0x7FFF` — три раза `cur += contention_delay(cur)` с `cur += 1` после первых двух; иначе `cur += 2`;
  - итого номинал 4 T + сумма задержек; при чтении значение снимается с шины в момент `sample_t = t + 3 + wait` (последний T-такт перед завершением цикла); при записи побочный эффект (бордюр/бипер) происходит в `write_t = t + 1 + early_wait` (после T1, до поздней задержки).
- **Floating bus:** для нечётного порта, не занятого Kempston, `io_read` возвращает `floating_bus_byte(sample_t, memory)`: если `sample_t` в окне выборки ULA — соответствующий байт bitmap/атрибута из памяти (на момент `sample_t`), иначе 0xFF. Формула ULA-адресов: bitmap `0x4000 | ((y & 0xC0)<<5) | ((y & 7)<<8) | ((y & 0x38)<<2) | col`; атрибут `0x5800 + (y>>3)*32 + col` (y = 0..191, col = 0..31).
- **Запись памяти CPU:** эффект в момент `tw = t + wait + 1` (после T1): ULA продвигается до `tw` (выборки до `tw` видят старое значение), затем память меняется. Чтение памяти: `wait = contention_delay(t)` для `0x4000..=0x7FFF`, иначе 0.
- **Звук:** бипер — бит 4 записи в ULA-порт; переключение в `write_t`. Генерация: сэмплы на частоте `config.sample_rate`; граница сэмпла `n`: `start(n) = floor(n · 3 500 000 / sample_rate)` тактов; для каждого сэмпла средний уровень высокого сигнала за интервал `start(n)..start(n+1)`; DC-блокирующий фильтр `y[n] = (avg[n] − prev_avg) + 0.995·y[n−1]`; выход `f32` в диапазоне примерно [−1, 1].
- **Тесты без ROM:** синтетический ROM 16K собирается в тесте (`Machine::new(&rom, config)`); обработчик прерывания IM1 кладётся в ROM по адресу 0x0038; программы — в RAM с 0x8000 через `poke_mem` + `cpu_mut().pc`.

## Review Focus

Пять классов ошибок, которые чаще всего ломают точность 48K (каждый закрыт тестами в задачах):
1. **Гонки записи с ULA на такте:** запись в экран/атрибуты/бордюр должна действовать с точного такта (`tw = t + wait + 1` для памяти, `t + 1 + early_wait` для порта), а ULA читает память в тактах выборки и рисует из защёлок позже; защёлка бордюра — только каждые 4 T. Тесты: `write_mem_effect_time_and_contended_write`, `mid_line_memory_changes_take_effect_at_next_fetch`, тесты защёлки бордюра.
2. **Момент выборки floating bus:** значение снимается в `t + 3 + wait` (с учётом контеншна порта), а не в начале/середине I/O цикла; иначе Arkanoid/Cobra/тесты Float48K ломаются. Тесты: векторы `floating_bus_byte` на 14338..14347, `io_read` контеншн-векторы, программа с `IN A,(0xFF)` на такте 14338.
3. **Формула контеншна I/O:** разные ветки для чётного порта, нечётного в 0x4000–0x7FFF и остальных; ранняя/поздняя фазы; момент записи. Тесты: точные `wait` для 0x00FF/0x40FF/0x00FE/0x40FE и запись 0x00FE/0x40FE.
4. **Синхронизация звука:** бипер меняется в `write_t`, тик аудио идёт на каждом T-такте, границы сэмплов — точная рациональная арифметика `floor(n·3500000/sample_rate)`, DC-блокер непрерывен между кадрами. Тесты: `audio`-векторы (тишина, постоянный высокий, переключение на 79-м такте), интеграция с ULA.
5. **Окно INT и кадровые границы:** INT активен `frame_t < 32`, опрос на границах инструкций; `run_frame` завершается на границе кадра, даже если инструкция пересекает её, а `framebuffer()` показывает последний **завершённый** кадр. Тесты: `int_active` на 0/31/32, программа IM1/HALT (`B == 3` за 3 кадра), `run_frame` ровно на 69 888 T для NOP-лада.

---

### Task 1: Ввод (`input.rs`) и память (`memory.rs`)

**Files:**
- Create: `crates/zx-core/src/input.rs`, `crates/zx-core/src/memory.rs`
- Modify: `crates/zx-core/src/lib.rs` (добавить `pub mod input;`, `mod memory;` — `memory` пока crate-private)

**Interfaces:**
- Consumes: — (независимо от плана 1)
- Produces:
```rust
// input.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpectrumKey { CapsShift, Z, X, C, V, A, S, D, F, G, Q, W, E, R, T,
    Num1, Num2, Num3, Num4, Num5, Num0, Num9, Num8, Num7, Num6,
    P, O, I, U, Y, Enter, L, K, J, H, Space, SymbolShift, M, N, B } // 40 вариантов, построчно
impl SpectrumKey { pub fn row_col(self) -> (usize, u8); } // (полуряд 0..7 = A8..A15, бит 0..4)
pub struct Keyboard { /* rows: [u8; 8] */ }
impl Keyboard {
    pub fn new() -> Self;
    pub fn set_key(&mut self, key: SpectrumKey, pressed: bool);
    pub fn is_pressed(&self, key: SpectrumKey) -> bool;
    pub fn read(&self, high_byte: u8) -> u8; // биты 0..4: И выбранных полурядов (0 = нажата), старшие биты 0
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JoystickState { pub right: bool, pub left: bool, pub down: bool, pub up: bool, pub fire: bool }
impl JoystickState { pub fn kempston_bits(self) -> u8; } // bit0 right, bit1 left, bit2 down, bit3 up, bit4 fire
pub fn is_kempston_port(port: u16) -> bool; // (port & 0x00E1) == 0x0001
// memory.rs (crate-private)
pub const ROM_SIZE: usize = 0x4000; pub const RAM_SIZE: usize = 0xC000;
pub struct Memory { /* rom: [u8; ROM_SIZE], ram: [u8; RAM_SIZE] */ }
impl Memory {
    pub fn new(rom: &[u8; ROM_SIZE]) -> Self;
    pub fn read(&self, addr: u16) -> u8;
    pub fn write(&mut self, addr: u16, val: u8); // запись в ROM (addr < 0x4000) игнорируется
}
```

- [ ] **Step 1: Написать падающие тесты**

`crates/zx-core/src/input.rs` (модуль `#[cfg(test)] mod tests`):
```rust
#[test]
fn key_positions_cover_all_40_keys() {
    assert_eq!(SpectrumKey::CapsShift.row_col(), (0, 0));
    assert_eq!(SpectrumKey::V.row_col(), (0, 4));
    assert_eq!(SpectrumKey::A.row_col(), (1, 0));
    assert_eq!(SpectrumKey::Q.row_col(), (2, 0));
    assert_eq!(SpectrumKey::Num1.row_col(), (3, 0));
    assert_eq!(SpectrumKey::Num5.row_col(), (3, 4));
    assert_eq!(SpectrumKey::Num0.row_col(), (4, 0));
    assert_eq!(SpectrumKey::Num6.row_col(), (4, 4));
    assert_eq!(SpectrumKey::P.row_col(), (5, 0));
    assert_eq!(SpectrumKey::Enter.row_col(), (6, 0));
    assert_eq!(SpectrumKey::Space.row_col(), (7, 0));
    assert_eq!(SpectrumKey::SymbolShift.row_col(), (7, 1));
    assert_eq!(SpectrumKey::B.row_col(), (7, 4));
    let mut seen = std::collections::HashSet::new();
    for k in [SpectrumKey::CapsShift, /* ... перечислить все 40 ... */] { assert!(seen.insert(k.row_col())); }
}

#[test]
fn keyboard_select_and_and() {
    let mut kb = Keyboard::new();
    assert_eq!(kb.read(0xFE), 0x1F); // строка 0, ничего не нажато
    kb.set_key(SpectrumKey::Z, true); // строка 0, бит 1 -> читается как 0
    assert!(kb.is_pressed(SpectrumKey::Z));
    assert_eq!(kb.read(0xFE), 0x1D);
    assert_eq!(kb.read(0xBF), 0x1F); // строка 6 не выбрана -> Z не виден
    kb.set_key(SpectrumKey::O, true); // строка 5, бит 1
    assert_eq!(kb.read(0xDE), 0x1C); // выбраны строки 0 (A8=0) и 5 (A13=0): биты 0 и 1 в 0
    assert_eq!(kb.read(0xFF), 0x1F); // ни одна строка не выбрана
    kb.set_key(SpectrumKey::Z, false);
    assert!(!kb.is_pressed(SpectrumKey::Z));
    assert_eq!(kb.read(0xFE), 0x1F);
}

#[test]
fn kempston_bits_and_port_decode() {
    let mut j = JoystickState::default();
    assert_eq!(j.kempston_bits(), 0);
    j.right = true; assert_eq!(j.kempston_bits(), 0x01);
    j.left = true; j.down = true; j.up = true; j.fire = true;
    assert_eq!(j.kempston_bits(), 0x1F);
    assert!(is_kempston_port(0x001F));
    assert!(is_kempston_port(0x011F));
    assert!(!is_kempston_port(0x00FE));
    assert!(!is_kempston_port(0x00FF));
    assert!(!is_kempston_port(0x003F));
}
```
`crates/zx-core/src/memory.rs` (`#[cfg(test)] mod tests`):
```rust
#[test]
fn rom_ram_mapping_and_write_protection() {
    let mut rom = [0u8; ROM_SIZE]; rom[0] = 0xF3; rom[0x3FFF] = 0xAA;
    let mut m = Memory::new(&rom);
    assert_eq!(m.read(0x0000), 0xF3);
    assert_eq!(m.read(0x3FFF), 0xAA);
    m.write(0x0000, 0x00); m.write(0x3FFF, 0x55);
    assert_eq!(m.read(0x0000), 0xF3); // ROM защищён от записи
    assert_eq!(m.read(0x3FFF), 0xAA);
    m.write(0x4000, 0x12); m.write(0xFFFF, 0x34); m.write(0x8000, 0x56);
    assert_eq!((m.read(0x4000), m.read(0xFFFF), m.read(0x8000)), (0x12, 0x34, 0x56));
    assert_eq!(m.read(0x5555), 0x00); // RAM инициализирована нулями
}
```

- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-core`
Expected: FAIL — модули/типы не существуют.

- [ ] **Step 3: Реализовать**

- `input.rs` по Interfaces. `SpectrumKey::row_col`: варианты объявлены в порядке построчно (строка 0: CapsShift, Z, X, C, V; строка 1: A, S, D, F, G; строка 2: Q, W, E, R, T; строка 3: Num1..Num5; строка 4: Num0, Num9, Num8, Num7, Num6; строка 5: P, O, I, U, Y; строка 6: Enter, L, K, J, H; строка 7: Space, SymbolShift, M, N, B) → `(self as usize / 5, (self as usize % 5) as u8)`.
- `Keyboard::read(high_byte)`: `let mut out = 0x1F; for row in 0..8 { if high_byte & (1 << row) == 0 { out &= !self.rows[row]; } } out & 0x1F`.
- `is_kempston_port`: `(port & 0x00E1) == 0x0001`.
- `Memory`: ROM копируется из `[u8; ROM_SIZE]`, RAM — нули; `read`: `if addr < 0x4000 { rom[addr] } else { ram[addr - 0x4000] }`; `write`: только для `addr >= 0x4000`.
- `lib.rs`: добавить `pub mod input; mod memory;`.

- [ ] **Step 4: Запустить тесты — проходят** (`cargo test -p zx-core`, без предупреждений).

- [ ] **Step 5: Commit** — `git add -A && git commit -m "feat(zx-core): keyboard matrix, Kempston joystick, 48K memory map"`

---

### Task 2: Видео (`video.rs`): палитра, адреса экрана, декодирование атрибутов

**Files:**
- Create: `crates/zx-core/src/video.rs`
- Modify: `crates/zx-core/src/lib.rs` (`mod video;`)

**Interfaces:**
- Consumes: —
- Produces (crate-private `pub(crate)` внутри `video.rs`):
```rust
pub const SCREEN_WIDTH: usize = 448;
pub const SCREEN_HEIGHT: usize = 312;
pub const FRAME_PIXELS: usize = SCREEN_WIDTH * SCREEN_HEIGHT; // 139_776
pub const PALETTE: [u32; 16] = [/* normal 0..7, bright 8..15; формат 0x00RRGGBB */];
pub fn bitmap_address(y: u8, col: u8) -> u16;   // y 0..=191, col 0..=31
pub fn attribute_address(y: u8, col: u8) -> u16; // y 0..=191 (строка пикселей), col 0..=31
pub fn decode_attribute(attr: u8, flash_on: bool) -> (u8, u8); // (ink, paper) — индексы палитры 0..15
pub fn pixel_color(bitmap: u8, attr: u8, pixel_in_cell: u8, flash_on: bool) -> u32;
```

- [ ] **Step 1: Тесты (падают)**
```rust
#[test]
fn palette_values() {
    assert_eq!(PALETTE[0], 0x000000);
    assert_eq!(PALETTE[1], 0x0000D7);
    assert_eq!(PALETTE[2], 0xD70000);
    assert_eq!(PALETTE[7], 0xD7D7D7);
    assert_eq!(PALETTE[8], 0x000000);
    assert_eq!(PALETTE[9], 0x0000FF);
    assert_eq!(PALETTE[10], 0xFF0000);
    assert_eq!(PALETTE[15], 0xFFFFFF);
    assert_eq!((SCREEN_WIDTH, SCREEN_HEIGHT, FRAME_PIXELS), (448, 312, 139_776));
}

#[test]
fn screen_addresses() {
    assert_eq!(bitmap_address(0, 0), 0x4000);
    assert_eq!(bitmap_address(7, 0), 0x4700);
    assert_eq!(bitmap_address(8, 0), 0x4020);
    assert_eq!(bitmap_address(63, 0), 0x47E0);
    assert_eq!(bitmap_address(64, 0), 0x4800);
    assert_eq!(bitmap_address(191, 31), 0x57FF);
    assert_eq!(attribute_address(0, 0), 0x5800);
    assert_eq!(attribute_address(7, 31), 0x581F);
    assert_eq!(attribute_address(8, 0), 0x5820);
    assert_eq!(attribute_address(191, 31), 0x5AFF);
}

#[test]
fn attribute_decoding_and_pixels() {
    assert_eq!(decode_attribute(0x02, false), (2, 0)); // ink red, paper black
    assert_eq!(decode_attribute(0x4A, false), (10, 9)); // bright: ink red, paper blue
    assert_eq!(decode_attribute(0x82, true), (0, 2));   // flash swaps ink/paper
    assert_eq!(decode_attribute(0x02, true), (2, 0));   // flash bit clear — не swap
    assert_eq!(pixel_color(0xFF, 0x07, 0, false), 0xD7D7D7); // ink bit -> white
    assert_eq!(pixel_color(0x00, 0x07, 0, false), 0x000000); // paper bit -> black
    assert_eq!(pixel_color(0b1000_0000, 0x47, 0, false), 0xFFFFFF); // bright ink 7
    assert_eq!(pixel_color(0xFF, 0xC7, 0, true), 0x000000); // flash: ink7->paper(black)
    assert_eq!(pixel_color(0x00, 0xC7, 0, true), 0xFFFFFF); // flash: paper->ink(white)
    assert_eq!(pixel_color(0x01, 0x02, 7, false), 0xD70000); // последний пиксель — бит 0
}
```
Также тест обхода всех 8 пикселей ячейки: `pixel_color(0xA5, 0x38?, ...)` для `pixel_in_cell` 0..7 (биты 7→0).

- [ ] **Step 2: Запустить — падают.**

- [ ] **Step 3: Реализовать**

- `bitmap_address`: `0x4000 | (((y & 0xC0) as u16) << 5) | (((y & 0x07) as u16) << 8) | (((y & 0x38) as u16) << 2) | (col as u16 & 0x1F)`.
- `attribute_address`: `0x5800 + ((y >> 3) as u16) * 32 + (col as u16 & 0x1F)`.
- `decode_attribute`: `ink = (attr & 7) | ((attr & 0x40) >> 3)`; `paper = ((attr >> 3) & 7) | ((attr & 0x40) >> 3)`; если `flash_on && attr & 0x80 != 0` — поменять местами.
- `pixel_color`: `bit = 7 - pixel_in_cell & 7`; `(ink, paper) = decode_attribute(...)`; индекс = `if bitmap & (1 << bit) != 0 { ink } else { paper }`; вернуть `PALETTE[индекс as usize]`.
- `lib.rs`: `mod video;`.

- [ ] **Step 4: Тесты проходят.**

- [ ] **Step 5: Commit** — `feat(zx-core): video palette, screen address layout, attribute decoding`

---

### Task 3: Звук (`audio.rs`): интегратор бипера и DC-блокер

**Files:**
- Create: `crates/zx-core/src/audio.rs`
- Modify: `crates/zx-core/src/lib.rs` (`mod audio;`)

**Interfaces:**
- Consumes: —
- Produces (crate-private):
```rust
pub const CPU_CLOCK_HZ: u64 = 3_500_000;
pub const DC_BLOCK_R: f32 = 0.995;
pub fn sample_start(n: u64, sample_rate: u32) -> u64; // floor(n * CPU_CLOCK_HZ / sample_rate), через u128
pub struct Audio { /* sample_rate, samples, sample_index, ticks_in_sample, high_ticks, prev_avg, prev_out */ }
impl Audio {
    pub fn new(sample_rate: u32) -> Self; // debug_assert!(sample_rate > 0)
    pub fn tick(&mut self, beeper_high: bool); // ровно один T-такт, хронологически
    pub fn take(&mut self, out: &mut Vec<f32>); // дописать накопленные сэмплы и очистить буфер
}
```

- [ ] **Step 1: Тесты (падают)**
```rust
#[test]
fn sample_boundaries_floor_rational() {
    assert_eq!(sample_start(0, 44_100), 0);
    assert_eq!(sample_start(1, 44_100), 79);
    assert_eq!(sample_start(2, 44_100), 158);
    assert_eq!(sample_start(3, 44_100), 238);
    assert_eq!(sample_start(880, 44_100), 69_841);
    assert_eq!(sample_start(881, 44_100), 69_920);
    assert_eq!(sample_start(1, 48_000), 72);
}

#[test]
fn silence_and_constant_high() {
    let mut a = Audio::new(44_100);
    for _ in 0..1000 { a.tick(false); }
    let mut out = Vec::new(); a.take(&mut out);
    // start(13)=1031 > 1000, start(12)=952 <= 1000 -> 12 сэмплов
    assert_eq!(out.len(), 12);
    assert!(out.iter().all(|&v| v == 0.0));
    let mut a = Audio::new(44_100);
    for _ in 0..317 { a.tick(true); } // start(4)=317 -> 4 сэмпла
    let mut out = Vec::new(); a.take(&mut out);
    assert_eq!(out.len(), 4);
    let expect = [1.0f32, 0.995, 0.995 * 0.995, 0.995f32.powi(3)];
    for (o, e) in out.iter().zip(expect) { assert!((o - e).abs() < 1e-5, "{o} vs {e}"); }
}

#[test]
fn toggle_at_79_and_partial_interval() {
    let mut a = Audio::new(44_100);
    for _ in 0..79 { a.tick(false); } // сэмпл 0: [0,79) — 0.0
    for _ in 79..158 { a.tick(true); } // сэмпл 1: [79,158) — весь высокий
    let mut out = Vec::new(); a.take(&mut out);
    assert_eq!(out.len(), 2);
    assert!(out[0].abs() < 1e-6);
    assert!((out[1] - 1.0).abs() < 1e-6);
    // частичный интервал: low 0..100, high 100..158 -> сэмпл 1 [79,158): 58 из 79 высоких
    let mut a = Audio::new(44_100);
    for _ in 0..100 { a.tick(false); }
    for _ in 100..158 { a.tick(true); }
    let mut out = Vec::new(); a.take(&mut out);
    assert_eq!(out.len(), 2);
    let avg = 58.0f32 / 79.0;
    assert!((out[1] - avg).abs() < 1e-5, "{} vs {avg}", out[1]);
    // take очищает буфер
    let mut again = Vec::new(); a.take(&mut again); assert!(again.is_empty());
}
```

- [ ] **Step 2: Запустить — падают.**

- [ ] **Step 3: Реализовать**

- `sample_start(n, sr) = ((n as u128 * CPU_CLOCK_HZ as u128) / sr as u128) as u64`.
- `Audio::tick(high)`: `self.high_ticks += u32::from(high); self.ticks_in_sample += 1;` если `ticks_in_sample == sample_start(n+1,sr) - sample_start(n,sr)`: `avg = high_ticks as f32 / ticks_in_sample as f32; let y = (avg - self.prev_avg) + DC_BLOCK_R * self.prev_out; samples.push(y); prev_avg = avg; prev_out = y; sample_index += 1; ticks_in_sample = 0; high_ticks = 0;`.
- `take(out)`: `out.extend(self.samples.drain(..));`.
- `lib.rs`: `mod audio;`.

- [ ] **Step 4: Тесты проходят.**

- [ ] **Step 5: Commit** — `feat(zx-core): beeper audio sampler with exact integration and DC blocker`

---

### Task 4: ULA — чистые функции таймингов (`ula.rs`)

**Files:**
- Create: `crates/zx-core/src/ula.rs`
- Modify: `crates/zx-core/src/lib.rs` (`mod ula;`)

**Interfaces:**
- Consumes: `memory::Memory`, `video::{bitmap_address, attribute_address}`.
- Produces (crate-private):
```rust
pub const TSTATES_PER_LINE: u64 = 224;
pub const LINES_PER_FRAME: u64 = 312;
pub const TSTATES_PER_FRAME: u64 = 69_888;
pub const FIRST_DISPLAY_LINE: u64 = 64;
pub const DISPLAY_LINES: u64 = 192;
pub const FIRST_CONTENTION_TSTATE: u64 = 14_335;
pub const INT_LENGTH: u64 = 32;
pub const CONTENTION_PATTERN: [u32; 8] = [6, 5, 4, 3, 2, 1, 0, 0];
pub fn frame_tstate(t: u64) -> u64;   // t % TSTATES_PER_FRAME
pub fn line_of(t: u64) -> u64;        // frame_tstate(t) / TSTATES_PER_LINE
pub fn line_tstate(t: u64) -> u64;    // frame_tstate(t) % TSTATES_PER_LINE
pub fn contention_delay(t: u64) -> u32;
pub fn int_active(t: u64) -> bool;    // frame_tstate(t) < INT_LENGTH
pub fn floating_bus_byte(t: u64, memory: &Memory) -> u8;
```

- [ ] **Step 1: Тесты (падают)**
```rust
#[test]
fn contention_pattern_and_windows() {
    assert_eq!(contention_delay(0), 0);
    assert_eq!(contention_delay(14_334), 0);
    let expected = [(14_335u64, 6u32), (14_336, 5), (14_337, 4), (14_338, 3), (14_339, 2),
                    (14_340, 1), (14_341, 0), (14_342, 0), (14_343, 6)];
    for (t, d) in expected { assert_eq!(contention_delay(t), d, "t={t}"); }
    assert_eq!(contention_delay(14_335 + 127), 0); // конец окна строки 64
    assert_eq!(contention_delay(14_335 + 128), 0); // бордюр
    assert_eq!(contention_delay(14_335 + 224), 6); // строка 65
    assert_eq!(contention_delay(14_335 + 191 * 224), 6); // последняя строка экрана (255)
    assert_eq!(contention_delay(14_335 + 191 * 224 + 128), 0);
    assert_eq!(contention_delay(57_344), 0); // нижний бордюр строки 256+
    assert_eq!(contention_delay(69_888 + 14_335), 6); // следующий кадр
}

#[test]
fn int_window_and_line_helpers() {
    assert!(int_active(0)); assert!(int_active(31)); assert!(!int_active(32));
    assert!(int_active(69_888)); assert!(int_active(69_919)); assert!(!int_active(69_920));
    assert_eq!((line_of(0), line_tstate(0)), (0, 0));
    assert_eq!((line_of(14_336), line_tstate(14_336)), (64, 0));
    assert_eq!((line_of(69_887), line_tstate(69_887)), (311, 223));
    assert_eq!(frame_tstate(69_889), 1);
}

#[test]
fn floating_bus_fetch_schedule() {
    let mut mem = Memory::new(&[0u8; ROM_SIZE]);
    mem.write(0x4000, 0x11); mem.write(0x5800, 0x22);
    mem.write(0x4001, 0x33); mem.write(0x5801, 0x44);
    mem.write(0x4002, 0x55); mem.write(0x5802, 0x66);
    mem.write(0x4100, 0x77); // bitmap строка 1
    mem.write(0x57E0, 0x88); // bitmap строка 191 (y=191, col=0)
    let cases: &[(u64, u8)] = &[
        (14_336, 0xFF), (14_337, 0xFF),
        (14_338, 0x11), (14_339, 0x22), (14_340, 0x33), (14_341, 0x44),
        (14_342, 0xFF), (14_343, 0xFF), (14_344, 0xFF), (14_345, 0xFF),
        (14_346, 0x55), (14_347, 0x66),
        (14_464, 0xFF), // конец активной части строки 64 (rel 128) — бордюр
        (14_562, 0x77), // строка 65 (y=1), rel 2 -> bitmap(1,0)=0x4100
        (57_122, 0x88), // строка 255 (y=191), rel 2 -> bitmap(191,0)=0x57E0
        (57_120 + 6, 0xFF),
        (100, 0xFF),
    ];
    for &(t, v) in cases { assert_eq!(floating_bus_byte(t, &mem), v, "t={t}"); }
}
```
Примечание к вектору `(57_120 + 6)`: rel 6 → idle → 0xFF; строка 255 начинается с `255*224 = 57_120`, `bitmap_address(191,0)` = 0x57E0 (вычислено в Task 2? там проверялось 0x57FF для col 31; 0x57E0 — для col 0).

- [ ] **Step 2: Запустить — падают.**

- [ ] **Step 3: Реализовать**

- `contention_delay(t)`:
  ```rust
  let ft = frame_tstate(t);
  if ft < FIRST_CONTENTION_TSTATE { return 0; }
  let off = ft - FIRST_CONTENTION_TSTATE;
  if off / TSTATES_PER_LINE >= DISPLAY_LINES { return 0; }
  let pos = off % TSTATES_PER_LINE;
  if pos >= 128 { return 0; }
  CONTENTION_PATTERN[(pos % 8) as usize]
  ```
- `int_active(t) = frame_tstate(t) < INT_LENGTH`.
- `floating_bus_byte(t, memory)`:
  ```rust
  let line = line_of(t); let rel = line_tstate(t);
  if !(FIRST_DISPLAY_LINE..FIRST_DISPLAY_LINE + DISPLAY_LINES).contains(&line) || rel >= 128 { return 0xFF; }
  let y = (line - FIRST_DISPLAY_LINE) as u8;
  let g = (rel / 8) as u8;
  match rel % 8 {
      2 => memory.read(bitmap_address(y, 2 * g)),
      3 => memory.read(attribute_address(y, 2 * g)),
      4 => memory.read(bitmap_address(y, 2 * g + 1)),
      5 => memory.read(attribute_address(y, 2 * g + 1)),
      _ => 0xFF,
  }
  ```
- `line_of`/`line_tstate`/`frame_tstate` — тривиально от `t % TSTATES_PER_FRAME`.
- `lib.rs`: `mod ula;`.

- [ ] **Step 4: Тесты проходят.**

- [ ] **Step 5: Commit** — `feat(zx-core): ULA timing functions — contention, INT window, floating bus`

---

### Task 5: ULA — состояние, бордюр, кадровые буферы, бипер/звук (`ula.rs`)

**Files:**
- Modify: `crates/zx-core/src/ula.rs`, `crates/zx-core/src/lib.rs` (если нужно — без изменений)

**Interfaces:**
- Consumes: Task 2 (`PALETTE`, `FRAME_PIXELS`), Task 3 (`Audio`), Task 4 (константы/frame_tstate).
- Produces (crate-private):
```rust
pub struct Ula { /* time, border_pending, border_latched, last_port_fe, beeper_high,
                     frame_current, frame_completed, completed_frames, line, rel, latches... */ }
impl Ula {
    pub fn new() -> Self;
    pub fn time(&self) -> u64;
    pub fn completed_frames(&self) -> u64;
    pub fn framebuffer(&self) -> &[u32];   // 448*312, последний завершённый кадр (0x00RRGGBB)
    pub fn current_frame(&self) -> &[u32]; // 448*312, текущий (ещё не завершённый) кадр — для юнит-тестов
    pub fn border_color(&self) -> u8;      // защёлкнутый цвет бордюра 0..7
    pub fn beeper_high(&self) -> bool;
    pub fn advance_to(&mut self, t: u64, memory: &Memory, audio: &mut Audio);
    pub fn port_write(&mut self, t: u64, val: u8, memory: &Memory, audio: &mut Audio);
}
```
(в этой задаче `advance_to` рисует бордюрным цветом **все** пиксели; окно экрана добавит Task 6, не меняя бордюрные участки и API).

- [ ] **Step 1: Тесты (падают)**
```rust
#[test]
fn border_latched_every_4_tstates_and_write_timing() {
    let mem = Memory::new(&[0u8; ROM_SIZE]);
    let mut audio = Audio::new(44_100);
    let mut ula = Ula::new();
    assert_eq!((ula.time(), ula.completed_frames()), (0, 0));
    assert_eq!(ula.framebuffer().len(), FRAME_PIXELS);
    // запись в такт 5: тики 0..5 уже нарисованы старым цветом (защёлка на 4 T — старая)
    ula.port_write(5, 0x02, &mem, &mut audio);
    ula.advance_to(12, &mem, &mut audio);
    let row = &ula.current_frame()[0..448];
    assert!(row[0..16].iter().all(|&p| p == 0x000000)); // тики 0..7 — старый цвет
    assert!(row[16..24].iter().all(|&p| p == 0xD70000)); // тики 8..11 — красный
    // запись ровно в границу 4 T: действует с этого же такта
    let mut ula = Ula::new(); let mut audio = Audio::new(44_100);
    ula.port_write(8, 0x04, &mem, &mut audio);
    ula.advance_to(12, &mem, &mut audio);
    let row = &ula.current_frame()[0..448];
    assert!(row[0..16].iter().all(|&p| p == 0));
    assert!(row[16..24].iter().all(|&p| p == 0x00D700));
    assert_eq!(ula.border_color(), 4);
    // запись в такт 4 (граница): порт-запись сначала продвигает ULA до t -> тик 4 ещё не нарисован
    let mut ula = Ula::new(); let mut audio = Audio::new(44_100);
    ula.port_write(4, 0x01, &mem, &mut audio);
    ula.advance_to(8, &mem, &mut audio);
    assert!(ula.current_frame()[0..8].iter().all(|&p| p == 0)); // тики 0..3 — чёрные
    assert!(ula.current_frame()[8..16].iter().all(|&p| p == 0x0000D7)); // тики 4..7 — синие
}

#[test]
fn beeper_drives_audio_on_every_tick() {
    let mem = Memory::new(&[0u8; ROM_SIZE]);
    let mut audio = Audio::new(44_100);
    let mut ula = Ula::new();
    ula.port_write(0, 0x10, &mem, &mut audio); // beeper high с такта 0
    assert!(ula.beeper_high());
    ula.advance_to(158, &mem, &mut audio);
    let mut out = Vec::new(); audio.take(&mut out);
    assert_eq!(out.len(), 2);
    assert!((out[0] - 1.0).abs() < 1e-5);
    assert!((out[1] - 0.995).abs() < 1e-5);
    ula.port_write(158, 0x00, &mem, &mut audio); // low начиная с такта 158
    assert!(!ula.beeper_high());
    ula.advance_to(238, &mem, &mut audio);
    let mut out = Vec::new(); audio.take(&mut out);
    assert_eq!(out.len(), 1); // сэмпл 2: [158,238) — низкий
    let expect = 0.0 - 1.0 + 0.995 * 0.995;
    assert!((out[0] - expect).abs() < 1e-4, "{} vs {expect}", out[0]);
    assert_eq!(ula.border_color(), 0); // бит 4 не трогает бордюр
    // порт 0xFE: младшие 3 бита — бордюр
    ula.port_write(238, 0x07, &mem, &mut audio);
    ula.advance_to(244, &mem, &mut audio);
    assert_eq!(ula.border_color(), 7);
}

#[test]
fn frame_completion_swaps_buffers_and_counts_frames() {
    let mem = Memory::new(&[0u8; ROM_SIZE]);
    let mut audio = Audio::new(44_100);
    let mut ula = Ula::new();
    ula.port_write(20, 0x02, &mem, &mut audio); // advance_to(20), затем защёлка на 20 -> x=40 красный
    ula.advance_to(69_888, &mem, &mut audio);
    assert_eq!((ula.time(), ula.completed_frames()), (69_888, 1));
    let fb = ula.framebuffer();
    assert_eq!(fb[0], 0x000000); // пиксель (line 0, x 0) — ещё чёрный
    assert_eq!(fb[448 + 40], 0xD70000); // line 1, x=40 (тик 20+) — красный
    assert_eq!(fb[311 * 448 + 447], 0xD70000); // последний пиксель кадра
    let mut out = Vec::new(); audio.take(&mut out);
    assert_eq!(out.len(), 880); // start(880)=69841 <= 69888 < start(881)=69920
    ula.advance_to(2 * 69_888, &mem, &mut audio);
    assert_eq!(ula.completed_frames(), 2);
    assert_eq!(ula.framebuffer()[448 + 2], 0xD70000); // во втором кадре бордюр уже красный с тика 0
}
```
Примечание: у `Ula` в начале `frame_completed` нули; после первого кадра буфер завершённого кадра — нарисованный кадр 0; текущий буфер очищается в 0.

- [ ] **Step 2: Запустить — падают.**

- [ ] **Step 3: Реализовать**

- Поля `Ula`: `time: u64`, `frame_pos: u64` (0..69888 для скорости), `line: u64`, `rel: u64` (кэш позиции для горячего цикла), `border_pending: u8`, `border_latched: u8`, `last_port_fe: u8`, `beeper_high: bool`, `frame_current: Vec<u32>` (нули), `frame_completed: Vec<u32>` (нули), `completed_frames: u64`, заготовки защёлок для Task 6 (`bitmap_latch: [u8; 2]`, `attr_latch: [u8; 2]`).
- `advance_to(t, memory, audio)`: цикл `while self.time < t`:
  1. если `self.rel % 4 == 0` → `self.border_latched = self.border_pending;`
  2. цвет = `video::PALETTE[self.border_latched as usize]`; записать в `frame_current` по индексам `line*448 + 2*rel` и `+1`.
  3. `audio.tick(self.beeper_high);`
  4. `self.time += 1; self.frame_pos += 1; self.rel += 1;` если `rel == 224 { rel = 0; line += 1; }` если `line == 312 { line = 0; frame_pos = 0; }` и при завершении кадра (`frame_pos == 0` после инкремента, т.е. `time % 69888 == 0`): `std::mem::swap(&mut frame_current, &mut frame_completed); frame_current.fill(0); completed_frames += 1;`.
  (Проверять завершение кадра по `frame_pos == 0` после инкремента, не по `time %`.)
- `port_write(t, val, memory, audio)`: `self.advance_to(t, memory, audio); self.last_port_fe = val; self.border_pending = val & 0x07; self.beeper_high = val & 0x10 != 0;`.
- `new()` — всё по нулям, буферы `vec![0u32; FRAME_PIXELS]`.
- `time()`, `completed_frames()`, `framebuffer() -> &frame_completed`, `current_frame() -> &frame_current` (`#[cfg(test)]`), `border_color() -> border_latched` (`#[cfg(test)]`), `beeper_high()`. Методы `time()`/`current_frame()`/`border_color()` в план 2 используются только тестами — пометить `#[cfg(test)]`, чтобы в обычной сборке не было dead_code-предупреждений (`completed_frames()` и `beeper_high()` нужны `Machine`).
- `lib.rs` уже содержит `mod ula;`; нужно `use crate::video;` и `use crate::audio::Audio;` в `ula.rs`.

- [ ] **Step 4: Тесты проходят.**

- [ ] **Step 5: Commit** — `feat(zx-core): Ula core — border latch, frame buffers, beeper/audio ticking`

---

### Task 6: ULA — конвейер экрана (выборка, атрибуты, яркость, вспышка, смена на лету)

**Files:**
- Modify: `crates/zx-core/src/ula.rs`

**Interfaces:**
- Consumes: Tasks 2, 4, 5.
- Produces: то же публичное API `Ula`; `advance_to` в окне экрана рисует пиксели из защёлок (border-участки не меняются).

- [ ] **Step 1: Тесты (падают)**
```rust
#[test]
fn screen_pixels_come_from_fetches_at_exact_ticks() {
    let mut mem = Memory::new(&[0u8; ROM_SIZE]);
    for c in 0..32u16 { mem.write(0x5800 + c, 0x07); } // ink white, paper black, normal
    mem.write(0x4000, 0xAA); // 1010_1010
    mem.write(0x4001, 0xCC); // 1100_1100
    let mut audio = Audio::new(44_100);
    let mut ula = Ula::new();
    ula.advance_to(14_340, &mem, &mut audio); // тики < 14340: пиксели экрана ещё не рисовались
    assert!(ula.current_frame()[64 * 448 + 8..64 * 448 + 16].iter().all(|&p| p == 0));
    ula.advance_to(14_341, &mem, &mut audio); // тик 14340 = rel 4: первые 2 пикселя ячейки 0
    assert_eq!(&ula.current_frame()[64 * 448 + 8..64 * 448 + 10], &[0xD7D7D7, 0x000000]);
    ula.advance_to(14_344, &mem, &mut audio); // ячейка 0 дорисована (тики 14340..14343, rel 4..7)
    assert_eq!(&ula.current_frame()[64 * 448 + 8..64 * 448 + 16],
               &[0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000]);
    assert!(ula.current_frame()[64 * 448 + 16..64 * 448 + 24].iter().all(|&p| p == 0)); // ячейка 1 ещё не выведена
    ula.advance_to(14_348, &mem, &mut audio); // тик 14344 = rel 8: ячейка 1 (0xCC)
    assert_eq!(&ula.current_frame()[64 * 448 + 16..64 * 448 + 24],
               &[0xD7D7D7, 0xD7D7D7, 0x000000, 0x000000, 0xD7D7D7, 0xD7D7D7, 0x000000, 0x000000]);
    // бордюр слева/справа от экрана: rel 0..3 -> x 0..7, rel 132 -> x 264
    assert_eq!(ula.current_frame()[64 * 448], 0x000000);
    ula.advance_to(14_469, &mem, &mut audio); // тик rel 132 (14468) — правый бордюр
    assert_eq!(ula.current_frame()[64 * 448 + 264], 0x000000);
}

#[test]
fn bright_and_flash_attributes() {
    let mut mem = Memory::new(&[0u8; ROM_SIZE]);
    mem.write(0x5800, 0x4A); // bright, ink red(2), paper blue(1)
    mem.write(0x4000, 0xF0); // 1111_0000
    let mut audio = Audio::new(44_100);
    let mut ula = Ula::new();
    ula.advance_to(14_348, &mem, &mut audio); // кадр 0, ячейка 0
    let cell0 = |ula: &Ula| ula.current_frame()[64 * 448 + 8..64 * 448 + 16].to_vec();
    assert_eq!(&cell0(&ula)[0..2], &[0xFF0000, 0xFF0000]); // bright ink red
    assert_eq!(&cell0(&ula)[4..6], &[0x0000FF, 0x0000FF]); // bright paper blue
    // flash: attr 0x82 (flash, ink red 2, paper black 0), bitmap 0xFF -> кадр 0 ink red
    let mut mem = Memory::new(&[0u8; ROM_SIZE]);
    mem.write(0x5800, 0x82); mem.write(0x4000, 0xFF);
    let mut ula = Ula::new(); let mut audio = Audio::new(44_100);
    ula.advance_to(14_348, &mem, &mut audio);
    assert_eq!(ula.current_frame()[64 * 448 + 8], 0xD70000);
    // кадр 16 (flash_on): ink/paper меняются -> пиксель-«1» становится paper (чёрный)
    ula.advance_to(16 * 69_888 + 14_348, &mem, &mut audio);
    assert_eq!(ula.current_frame()[64 * 448 + 8], 0x000000);
    // кадр 32: снова нормально
    ula.advance_to(32 * 69_888 + 14_348, &mem, &mut audio);
    assert_eq!(ula.current_frame()[64 * 448 + 8], 0xD70000);
}

#[test]
fn mid_line_memory_changes_take_effect_at_next_fetch() {
    let mut mem = Memory::new(&[0u8; ROM_SIZE]);
    for c in 0..32u16 { mem.write(0x5800 + c, 0x07); } // ink white, paper black
    mem.write(0x4001, 0x00); mem.write(0x4002, 0x00);
    let mut audio = Audio::new(44_100);
    let mut ula = Ula::new();
    // к тику 14344 уже прошли выборки bitmap1 (rel 4 = тик 14340) и attr1 (rel 5 = тик 14341)
    ula.advance_to(14_344, &mem, &mut audio);
    mem.write(0x4001, 0xFF); // поздно для ячейки 1 текущего кадра
    ula.advance_to(14_348, &mem, &mut audio);
    assert!(ula.current_frame()[64 * 448 + 16..64 * 448 + 24].iter().all(|&p| p == 0x000000));
    // ячейка 2: bitmap2 выбирается на rel 10 = тик 14346; меняем до этого тика
    ula.advance_to(14_345, &mem, &mut audio);
    mem.write(0x4002, 0xFF);
    ula.advance_to(14_356, &mem, &mut audio); // ячейка 2 выведена в тиках 14348..14351 (x 24..31)
    assert!(ula.current_frame()[64 * 448 + 24..64 * 448 + 32].iter().all(|&p| p == 0xD7D7D7));
    // ячейка 3: bitmap3 (0x4003) выбирается на rel 12 = тик 14348, атрибут (0x5803) — на rel 13 = 14349;
    // меняем оба до этих выборок (до тика 14348), вывод ячейки 3 — тики rel 16..19 (14352..14355)
    ula.advance_to(14_348, &mem, &mut audio);
    mem.write(0x5803, 0x47); // bright ink white (вместо обычного белого 0x07)
    mem.write(0x4003, 0xFF); // все пиксели — ink
    ula.advance_to(14_356, &mem, &mut audio);
    assert!(ula.current_frame()[64 * 448 + 32..64 * 448 + 40].iter().all(|&p| p == 0xFFFFFF));
}
```

- [ ] **Step 2: Запустить — падают.**

- [ ] **Step 3: Реализовать**

В цикле `advance_to` для тика `(line, rel)` (порядок действий внутри тика):
0. Если `rel % 4 == 0` → `self.border_latched = self.border_pending;` — на **каждом** таком тике, в том числе в строках экрана (чтобы к правому бордюру и следующей строке цвет был актуален).
1. **Выборка (если `line` в `64..256` и `rel < 128`):** `y = (line - 64) as u8; g = (rel / 8) as u8;` по `rel % 8`:
   - `2` → `bitmap_latch[0] = memory.read(bitmap_address(y, 2*g))`
   - `3` → `attr_latch[0] = memory.read(attribute_address(y, 2*g))`
   - `4` → `bitmap_latch[1] = memory.read(bitmap_address(y, 2*g + 1))`
   - `5` → `attr_latch[1] = memory.read(attribute_address(y, 2*g + 1))`
2. **Вывод:** если `line` в `64..256` и `rel` в `4..132`:
   - `c = (rel - 4) / 4; slot = (c & 1) as usize; phase = ((rel - 4) % 4) as u8;`
   - `flash_on = ((self.completed_frames >> 4) & 1) == 1;` (номер рисуемого кадра = `completed_frames`)
   - `x = (2 * rel) as usize; y = (line - 64) as usize;`
   - `frame_current[y*448 + x] = pixel_color(bitmap_latch[slot], attr_latch[slot], phase*2, flash_on);`
   - `frame_current[y*448 + x + 1] = pixel_color(..., phase*2+1, flash_on);`
3. Иначе (вне окна экрана) — цвет `PALETTE[border_latched]` в `frame_current[line*448 + 2*rel]` и `+1`.
4. `audio.tick(self.beeper_high)`, инкременты `time/frame_pos/rel/line`, завершение кадра (swap/clear/completed_frames += 1) — без изменений.

- [ ] **Step 4: Тесты проходят** (включая тесты Task 5: тесты Task 5 используют строку 0 и цвета, не затрагивающие экран; если какой-то тест Task 5 смотрит в область экрана строк 64..255 — поправить его на бордюрные строки).

- [ ] **Step 5: Commit** — `feat(zx-core): Ula screen pipeline — fetch latches, attributes, flash, mid-line changes`

---

### Task 7: Машина (`machine.rs`): `MachineBus`, публичный API `Machine`, интеграционные программы

**Files:**
- Create: `crates/zx-core/src/machine.rs`
- Modify: `crates/zx-core/src/lib.rs` (`pub mod machine; pub use machine::{Config, Error, Machine};`)
- Create: `crates/zx-core/tests/machine_48k.rs`

**Interfaces:**
- Consumes: `cpu::{Bus, Cpu}`, `memory::Memory`, `ula::{Ula, floating_bus_byte, int_active, contention_delay}`, `audio::Audio`, `input::{Keyboard, SpectrumKey, JoystickState, is_kempston_port}`.
- Produces (публичный API):
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config { pub sample_rate: u32 }
impl Default for Config { fn default() -> Self { Self { sample_rate: 44_100 } } }

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error { InvalidRomSize { got: usize }, InvalidSampleRate }
impl std::fmt::Display for Error { /* понятные сообщения */ }
impl std::error::Error for Error {}

pub struct Machine { /* cpu, ula, audio, memory, keyboard, kempston, ear_level, sample_rate */ }
impl Machine {
    pub fn new(rom: &[u8], config: Config) -> Result<Self, Error>;
    pub fn reset(&mut self);
    pub fn run_frame(&mut self);
    pub fn step_instruction(&mut self);
    pub fn framebuffer(&self) -> &[u32];        // 448*312
    pub fn take_audio(&mut self, out: &mut Vec<f32>);
    pub fn set_key(&mut self, key: SpectrumKey, pressed: bool);
    pub fn set_kempston(&mut self, joy: JoystickState);
    pub fn tstates(&self) -> u64;
    pub fn peek_mem(&self, addr: u16) -> u8;
    pub fn poke_mem(&mut self, addr: u16, val: u8);
    pub fn cpu(&self) -> &Cpu;
    pub fn cpu_mut(&mut self) -> &mut Cpu;
}
```
- [ ] **Step 1: Написать падающие юнит-тесты в `machine.rs` (`#[cfg(test)] mod tests`)** — приватная `MachineBus<'a>` (`ula: &'a mut Ula, memory: &'a mut Memory, audio: &'a mut Audio, keyboard: &'a Keyboard, kempston: JoystickState, ear_level: bool`), приватные тест-хелперы в `#[cfg(test)] impl Machine`: `fn bus(&mut self) -> MachineBus<'_>` и `fn ula_advance_for_tests(&mut self, t: u64)` (`self.ula.advance_to(t, &self.memory, &mut self.audio)`); в юнит-тестах для незавершённого кадра используется `m.ula.current_frame()`, для завершённого — `m.framebuffer()`. Тесты:
```rust
#[test]
fn new_validates_rom_and_sample_rate() {
    let rom = [0u8; 0x4000];
    assert_eq!(Machine::new(&[], Config::default()).err(), Some(Error::InvalidRomSize { got: 0 }));
    assert_eq!(Machine::new(&[0u8; 16_385], Config::default()).err(), Some(Error::InvalidRomSize { got: 16_385 }));
    assert_eq!(Machine::new(&rom, Config { sample_rate: 0 }).err(), Some(Error::InvalidSampleRate));
    assert!(Machine::new(&rom, Config { sample_rate: 44_100 }).is_ok());
}

#[test]
fn memory_contention_waits() {
    for (t, w) in [(14_334u64, 0u32), (14_335, 6), (14_336, 5), (14_337, 4), (14_338, 3), (14_339, 2),
                   (14_340, 1), (14_341, 0), (14_342, 0), (14_343, 6), (57_344, 0)] {
        let rom = [0u8; 0x4000];
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        let mut bus = m.bus();
        assert_eq!(bus.read_mem(t, 0x4000).1, w, "read at {t}");
        assert_eq!(bus.read_mem(t, 0x8000).1, 0);
        assert_eq!(bus.read_mem(t, 0x3FFF).1, 0);
    }
}

#[test]
fn write_mem_effect_time_and_contended_write() {
    // t=14334: запись успевает к выборке bitmap 0x4000 на 14338 -> ячейка 0 белая
    let rom = [0u8; 0x4000];
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); bus.write_mem(10, 0x5800, 0x07); let w = bus.write_mem(14_334, 0x4000, 0xFF); assert_eq!(w, 0); }
    m.ula_advance_for_tests(14_348);
    assert!(m.ula.current_frame()[64 * 448 + 8..64 * 448 + 16].iter().all(|&p| p == 0xD7D7D7));
    // t=14335: контеншн 6 -> запись в 14342, выборка 14338 видит старый 0 -> чёрные пиксели
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); bus.write_mem(10, 0x5800, 0x07); let w = bus.write_mem(14_335, 0x4000, 0xFF); assert_eq!(w, 6); }
    m.ula_advance_for_tests(14_348);
    assert!(m.ula.current_frame()[64 * 448 + 8..64 * 448 + 16].iter().all(|&p| p == 0));
}

#[test]
fn io_read_wait_vectors_and_ports() {
    let rom = [0u8; 0x4000];
    // нечётный неконтеншн-порт 0x00FF: wait 0, выборка в t+3
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    m.poke_mem(0x4000, 0x11);
    { let mut bus = m.bus(); assert_eq!(bus.io_read(14_335, 0x00FF), (0x11, 0)); } // sample 14338
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    m.poke_mem(0x5800, 0x22);
    { let mut bus = m.bus(); assert_eq!(bus.io_read(14_336, 0x00FF), (0x22, 0)); } // sample 14339
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_read(14_339, 0x00FF), (0xFF, 0)); } // sample 14342 — idle
    // 0x40FF (нечётный, high byte 0x40 — контеншн): wait 12, выборка 14350 -> idle 0xFF
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_read(14_335, 0x40FF), (0xFF, 12)); }
    // 0x00FE (чётный, high 0x00): wait = contention_delay(14336) = 5, выборка 14343; клавиш нет, бипер/лента 0 -> 0xBF
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_read(14_335, 0x00FE), (0xBF, 5)); }
    // 0x40FE (чётный и контеншн): early delay(14335)=6, late delay(14342)=0 -> wait 6
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_read(14_335, 0x40FE), (0xBF, 6)); }
    // клавиатура: LD-подобная установка не нужна — порт 0xFEFE выбирает строку 0 (A8=0); нажата Z -> 0x1D
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    m.set_key(SpectrumKey::Z, true);
    { let mut bus = m.bus(); assert_eq!(bus.io_read(200, 0xFEFE), (0xBD, 0)); } // 0x1D | 0xA0
    // Kempston: right+fire -> 0x11, wait 0
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    m.set_kempston(JoystickState { right: true, fire: true, ..Default::default() });
    { let mut bus = m.bus(); assert_eq!(bus.io_read(300, 0x001F), (0x11, 0)); }
    // бипер (бит 4) читается в бите 6 порта 0xFE
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_write(100, 0x00FE, 0x10), 0); }
    { let mut bus = m.bus(); assert_eq!(bus.io_read(200, 0x00FE), (0xFF, 0)); } // 0x1F|0xA0|0x40
}

#[test]
fn io_write_contention_and_write_tick() {
    let rom = [0u8; 0x4000];
    // 0x00FE: early delay 0, write_t=14336, поздний delay(14336)=5 -> wait 5
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_write(14_335, 0x00FE, 0x02), 5); }
    m.ula_advance_for_tests(14_348);
    // защёлка бордюра на 14336 (rel 0) -> пиксель (line 64, rel 0, x=0) красный
    assert_eq!(m.ula.current_frame()[64 * 448], 0xD70000);
    // 0x40FE: early delay(14335)=6 -> write_t=14342; поздний delay(14342)=0 -> wait 6
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    { let mut bus = m.bus(); assert_eq!(bus.io_write(14_335, 0x40FE, 0x02), 6); }
}
```

- [ ] **Step 2: Интеграционные тесты `tests/machine_48k.rs`**
```rust
use zx_core::{Config, Machine, input::SpectrumKey};

#[test]
fn run_frame_is_exactly_69888_tstates_with_nop_rom() {
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.run_frame();
    assert_eq!(m.tstates(), 69_888);
    m.run_frame();
    assert_eq!(m.tstates(), 139_776);
    // reset: время/состояние CPU сбрасываются, RAM сохраняется
    m.poke_mem(0x8000, 0x42);
    m.reset();
    assert_eq!(m.tstates(), 0);
    assert_eq!(m.cpu().pc, 0);
    assert_eq!(m.peek_mem(0x8000), 0x42);
}

#[test]
fn im1_frame_interrupts_increment_b_each_frame() {
    let mut rom = [0u8; 0x4000];
    rom[0x38..0x3C].copy_from_slice(&[0x04, 0xFB, 0xED, 0x4D]); // INC B; EI; RETI
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    let prog = [0xF3, 0xED, 0x56, 0x31, 0x00, 0x90, 0xFB, 0x76, 0x18, 0xFD]; // DI; IM 1; LD SP,9000; EI; HALT; JR -3
    for (i, b) in prog.iter().enumerate() { m.poke_mem(0x8000 + i as u16, *b); }
    m.cpu_mut().pc = 0x8000;
    m.run_frame(); m.run_frame(); m.run_frame();
    assert_eq!(m.cpu().b, 3);
    assert!(m.cpu().halted);
    assert_eq!(m.cpu().pc, 0x8008);
    assert_eq!(m.cpu().sp, 0x9000);
    assert!(m.cpu().iff1);
    assert_eq!(m.cpu().im, 1);
}

#[test]
fn floating_bus_in_a_ff_reads_bitmap_at_tick_14338() {
    let rom = [0u8; 0x4000];
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    // 3582 NOP (RAM уже нули = NOP) с 0x8000, затем IN A,(0xFF) на 0x8DFE
    m.poke_mem(0x8DFE, 0xDB); m.poke_mem(0x8DFF, 0xFF);
    m.poke_mem(0x4000, 0xAB);
    m.cpu_mut().pc = 0x8000;
    for _ in 0..3583 { m.step_instruction(); }
    assert_eq!(m.cpu().a, 0xAB);
    assert_eq!(m.cpu().pc, 0x8E00);
    assert_eq!(m.tstates(), 14_339); // 3582*4 + 11
}

#[test]
fn keyboard_and_border_out_programs() {
    // LD A,0xFE; IN A,(0xFE) — строка 0, нажата Z -> A = 0xBD
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.poke_mem(0x8000, 0x3E); m.poke_mem(0x8001, 0xFE); m.poke_mem(0x8002, 0xDB); m.poke_mem(0x8003, 0xFE);
    m.set_key(SpectrumKey::Z, true);
    m.cpu_mut().pc = 0x8000;
    m.step_instruction(); m.step_instruction();
    assert_eq!(m.cpu().a, 0xBD);
    // LD A,2; OUT (0xFE),A; JR $ -> бордюр красный с защёлки 16 (x=32), левый край (x=0) чёрный
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    let prog = [0x3E, 0x02, 0xD3, 0xFE, 0x18, 0xFE];
    for (i, b) in prog.iter().enumerate() { m.poke_mem(0x8000 + i as u16, *b); }
    m.cpu_mut().pc = 0x8000;
    m.run_frame();
    let fb = m.framebuffer();
    assert_eq!(fb[0], 0x000000);          // line 0, x=0 (тик 0)
    assert_eq!(fb[30], 0x000000);         // x=30, тик 15
    assert_eq!(fb[32], 0xD70000);         // x=32, тик 16 — новая защёлка
    assert_eq!(fb[300 * 448 + 200], 0xD70000); // нижний бордюр
}
```
(В `keyboard_and_border_out_programs` проверить первый сценарий: `LD A,0xFE` 7T, `IN A,(0xFE)` 11T: порт = (A<<8)|0xFE = 0xFEFE (выбрана строка 0, A8=0); wait 0 (t<14335); чтение: keys 0x1D, 0xA0, bit6=0 → 0xBD ✓. Во втором сценарии: `LD A,2` (t=0..7), `OUT (0xFE),A` (t=7..18, IO cycle t=14..18, write_t=15, защёлка на 16 → x=32) ✓.)

- [ ] **Step 3: Запустить — падают** (`cargo test -p zx-core`).

- [ ] **Step 4: Реализовать**

- `machine.rs`: структуры по Interfaces.
- `MachineBus` реализация `Bus`:
  - `read_opcode(t, addr)` и `read_mem(t, addr)`: `let wait = if (0x4000..=0x7FFF).contains(&addr) { contention_delay(t) } else { 0 }; (self.memory.read(addr), wait)`.
  - `write_mem(t, addr, val)`: `wait` аналогично; `let tw = t + u64::from(wait) + 1; self.ula.advance_to(tw, self.memory, self.audio); self.memory.write(addr, val); wait`.
  - `io_read(t, port)`: алгоритм из раздела фактов (ранняя/поздняя фазы; `sample_t = t + 3 + wait`); `self.ula.advance_to(sample_t, self.memory, self.audio)`; значение: чётный порт → `0xA0 | keyboard.read((port >> 8) as u8) | if ear_level || ula.beeper_high() { 0x40 } else { 0 }`; иначе `is_kempston_port(port)` → `kempston.kempston_bits()`; иначе `floating_bus_byte(sample_t, self.memory)`. Вернуть `(value, wait)`.
  - `io_write(t, port, val)`: ранняя фаза (`contended` → `cur += d; wait += d`), `cur += 1`, `write_t = cur`; если чётный порт → `self.ula.port_write(write_t, val, self.memory, self.audio)`; поздняя фаза (`ula_port` → `cur += d; wait += d; cur += 2`; иначе `if contended { 3× (d, +1 после первых двух) } else { cur += 2 }`); вернуть `wait`.
  - `int_ack(t)`: `self.ula.advance_to(t, self.memory, self.audio); (0xFF, 0)`.
  - `int_active(t)`: `crate::ula::int_active(t)` после `self.ula.advance_to(t, self.memory, self.audio)`.
- `Machine`:
  - `new(rom, config)`: проверить `rom.len() == 0x4000` (иначе `InvalidRomSize { got }`), `config.sample_rate != 0` (иначе `InvalidSampleRate`); `let rom_arr: &[u8; 0x4000] = rom.try_into().unwrap();` создать `Memory::new(rom_arr)`, `Cpu::new()`, `Ula::new()`, `Audio::new(sample_rate)`, `Keyboard::new()`, `kempston: default`, `ear_level: false`.
  - `reset`: `self.cpu = Cpu::new(); self.ula = Ula::new(); self.audio = Audio::new(self.sample_rate);` (RAM, клавиатура, джойстик, `ear_level` сохраняются).
  - `step_instruction`: destructure `Machine { cpu, ula, audio, memory, keyboard, kempston, ear_level, .. }`; `let mut bus = MachineBus { ula, memory, audio, keyboard, kempston: *kempston, ear_level: *ear_level }; cpu.step(&mut bus); ula.advance_to(cpu.tstates, memory, audio);`.
  - `run_frame`: `let target = self.ula.completed_frames() + 1; while self.ula.completed_frames() < target { self.step_instruction(); }`.
  - `take_audio`: `self.audio.take(out)`; остальные методы — делегирование (`framebuffer` → `ula.framebuffer`, `tstates` → `cpu.tstates`, `peek_mem` → `memory.read`, `poke_mem` → `memory.write`, `set_key` → `keyboard.set_key`, `set_kempston` → `self.kempston = joy`, `cpu`/`cpu_mut`).
  - Для юнит-тестов внутри `machine.rs`: `#[cfg(test)] impl Machine { fn bus(&mut self) -> MachineBus<'_> { ... } fn ula_advance_for_tests(&mut self, t: u64) { ... } }` — в обычной сборке эти хелперы не компилируются (нет dead_code-предупреждений).
- `lib.rs`: `pub mod machine; pub use machine::{Config, Error, Machine};`.

- [ ] **Step 5: Тесты проходят** (`cargo test -p zx-core`, все, включая прежние 104).

- [ ] **Step 6: Commit** — `feat(zx-core): Machine 48K — MachineBus, ports, contention, floating bus, public API`

---

### Task 8: Bring-up на настоящем ROM 48K и финальная проверка

**Files:**
- Create: `crates/zx-core/tests/boot_rom.rs`
- (локально, вне git) `roms/48.rom`

**Interfaces:**
- Consumes: публичный API `Machine` из Task 7.
- Produces: интеграционный тест загрузки, который выполняется при наличии `roms/48.rom` и пропускается (return) при отсутствии.

- [ ] **Step 1: Скачать ROM (вне git)**

```bash
mkdir -p roms
curl -fsSL -o roms/48.rom https://raw.githubusercontent.com/rastersoft/fbzx/master/data/spectrum-roms/48.rom
```
Проверить: размер ровно 16 384 байта, SHA-1 `5ea7c2b824672e914525d1d5c419d71b84a426a2` (при несовпадении — найти другой публичный источник того же ROM 48K; `roms/` в `.gitignore`). Убедиться `git status --short` не показывает `roms/`.

- [ ] **Step 2: Написать тест `crates/zx-core/tests/boot_rom.rs` (сначала падает/пропускается)**
```rust
use std::path::PathBuf;
use zx_core::{Config, Machine};

fn rom_path() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../roms/48.rom") }

#[test]
fn boots_real_48k_rom_to_basic() {
    let path = rom_path();
    let Ok(rom) = std::fs::read(&path) else {
        eprintln!("skipping boot test: {} not found", path.display());
        return;
    };
    assert_eq!(rom.len(), 16_384);
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    for _ in 0..200 { m.run_frame(); }
    // ROM дошёл до BASIC: прерывания включены, PC в ROM, экран отрисован
    assert!(m.cpu().iff1);
    assert_eq!(m.cpu().im, 1);
    assert!(m.cpu().pc < 0x4000);
    let screen_nonzero = (0x4000u16..0x5800).filter(|&a| m.peek_mem(a) != 0).count();
    assert!(screen_nonzero > 50, "экран пуст: {screen_nonzero} ненулевых байт");
    let fb = m.framebuffer();
    let white = fb.iter().filter(|&&p| p == 0xD7D7D7).count();
    let other_in_screen: usize = (64..256).map(|line| {
        let row = &fb[line * 448 + 8..line * 448 + 264];
        row.iter().filter(|&&p| p != 0xD7D7D7 && p != 0x000000).count()
    }).sum();
    assert!(white > 20_000, "нет белого поля BASIC: {white}");
    assert!(other_in_screen > 0);
    // аудио-буфер наполняется и опустошается
    let mut audio = Vec::new(); m.take_audio(&mut audio); assert!(!audio.is_empty());
    let mut again = Vec::new(); m.take_audio(&mut again); assert!(again.is_empty());
}
```
(Если реальный вывод ROM отличается — например, атрибуты/цвета иные — допускается уточнить пороги/условия теста по фактическому поведению настоящего ROM, но не ослаблять проверку «ROM реально дошёл до BASIC»: `iff1`, `pc < 0x4000`, непустой экран.)

- [ ] **Step 3: Прогнать полную проверку**

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: PASS (все тесты, включая boot; без предупреждений; при необходимости `cargo fmt`). Если clippy потребует `Default` для `new()` (например, `Keyboard`, `Ula`) или найдёт другой lint — исправить без изменения поведения и публичных интерфейсов.

- [ ] **Step 4: Commit** — `test(zx-core): real 48K ROM boot test (skips without roms/48.rom)`

(Коммитить только `crates/zx-core/tests/boot_rom.rs` и возможные правки; `roms/` не коммитить. Если по ходу bring-up найдены баги ULA/Machine — исправить их в этой же задаче с тестами и отметить в отчёте.)
