# zx-core: лента TAP/TZX, снапшоты SNA/Z80, zx-cli и z80test — план реализации (план 3 из 4)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** добавить в `zx-core` загрузку и точное воспроизведение ленты `.tap`/`.tzx` с явным транспортом, загрузку снапшотов `.sna` и `.z80` (v1 и 48K v2/v3), исправить отложенные флаги блочных инструкций Z80, сделать headless-утилиту `zx-cli`, прогнать `z80test` на настоящем ROM 48K и первые реальные игры/снапшоты.

**Architecture:** `tape` парсит TAP/TZX в программу блоков (`TapeProgram`: импульсы, паузы, управляющие блоки), `TapePlayer` лениво продвигает её по абсолютному времени машины так же, как ULA, и отдаёт уровень EAR в момент выборки порта `0xFE` (`t+3+wait`). `snapshot` парсит SNA/Z80 в готовое состояние (`Cpu`, 48K RAM, бордюр), `Machine::apply_snapshot` применяет его только после успешного разбора, перематывает время машины в 0, сбрасывает ULA/звук и вынимает ленту. `zx-cli` — отдельный крейт без внешних зависимостей: парсит аргументы вручную, гоняет `Machine`, подаёт клавиатурные события из скрипта и пишет PPM.

**Tech Stack:** Rust stable, edition 2024; `zx-core` без внешних зависимостей и `#![forbid(unsafe_code)]`; `zx-cli` — только std + `zx-core`.

**Spec:** `docs/superpowers/specs/2026-12-21-zx-spectrum-48k-emulator-design.md` (разделы 2, 5, 7.7–7.9, 7.11, 8, 9, 10).

## Global Constraints

- Rust stable, edition 2024; `zx-core` — ноль внешних зависимостей; `#![forbid(unsafe_code)]`; в `zx-cli` тоже без `unsafe`.
- Никаких ROM/игр в репозитории: `roms/` и `games/` уже в `.gitignore`; скачанные файлы туда не коммитятся. Свободные тестовые материалы (`testdata/z80test/` — MIT, с `license.txt` и источником) коммитятся.
- Никаких трепов/перехватов ROM и ускорения загрузки: лента идёт 1:1 с тактами машины; ошибки пользовательских файлов — через `Result` и понятные сообщения, без паник и частичного изменения состояния машины.
- Публичные имена/сигнатуры из блоков **Interfaces** не переименовывать; существующие API `zx-core` (`Machine`, `Config`, `Error`, `Cpu`, `Bus`, `input::*`) не ломать, только расширять. `Error` уже `#[non_exhaustive]` — добавляем варианты `Tape(TapeError)` и `Snapshot(SnapshotError)`.
- `TapeError`, `SnapshotError`, `SnapshotFormat` доступны из корня `zx_core` (`pub use`) и из публичных модулей `zx_core::tape`, `zx_core::snapshot`.
- Контракт `Bus` из плана 1 не менять. В `MachineBus::io_read` EAR берётся на момент `sample_t = t + 3 + wait` (после контеншна и продвижения ULA), а не в начале M-цикла.
- После каждой задачи: `cargo test --workspace` зелёный, `cargo clippy --workspace --all-targets -- -D warnings` и `cargo fmt --check` чистые; в конце — коммит. `z80test`-тесты помечаются `#[ignore]` (долгие) и запускаются отдельно в release.

## Справочные факты (поведение, не код)

### TAP

- Поток блоков: `u16 length` (little-endian) + `length` байт данных (`flag`, данные, контрольная сумма); пустой блок/нулевая длина — `Malformed`.
- Один блок: пилот `8063` импульса по `2168` T, если первый байт данных (flag) `< 0x80` (заголовок), иначе `3223` импульса по `2168` T; затем sync `667`, `735`; затем побитно, старший бит первым, все 8 бит каждого байта: `0` — два импульса по `855` T, `1` — два импульса по `1710` T; после блока пауза `1000` мс = `3_500_000` T (`1 мс = 3500 T` при 3,5 МГц). Контрольная сумма не проверяется (её проверит ROM/загрузчик).
- Сигнал стартует с низкого уровня; каждый импульс переключает уровень в начале и держит его свою длительность; пауза (`pause > 0`) немедленно устанавливает низкий уровень на `ms·3500` T; пауза `0` игнорируется и уровень не меняет.

### TZX v1.20 (поддерживаемое подмножество)

- Заголовок 10 байт: `"ZXTape!\x1A"`, major (`1`), minor (любой при major==1). Блоки идут подряд; смещения полей ниже считаются от байта после ID. Длины little-endian.
- **0x10 Standard speed**: `pause_ms: u16` (0x00), `len: u16` (0x02), `data[len]` (0x04). Тайминги как TAP, но пауза из блока (может быть 0); pilot count по `data[0] < 0x80`.
- **0x11 Turbo speed**: `pilot: u16` (0x00), `sync1: u16` (0x02), `sync2: u16` (0x04), `zero: u16` (0x06), `one: u16` (0x08), `pilot_count: u16` (0x0A), `used_bits: u8` (0x0C, 1..=8), `pause_ms: u16` (0x0D), `len: u24` (0x0F), `data[len]` (0x12). Импульсы: `pilot_count × pilot`, `sync1`, `sync2`, затем биты всех байт MSB-first; у последнего байта передаются только старшие `used_bits` бит; на каждый бит два импульса `zero`/`one`. Затем пауза `pause_ms`.
- **0x12 Pure tone**: `pulse_len: u16`, `count: u16` — `count` импульсов длины `pulse_len`, без паузы.
- **0x13 Pulse sequence**: `n: u8`, `pulses: [u16; n]` — импульсы как есть, без паузы.
- **0x14 Pure data**: `zero: u16`, `one: u16`, `used_bits: u8`, `pause_ms: u16`, `len: u24` (0x07), `data[len]` (0x0A) — только биты (MSB-first, `used_bits` в последнем байте), без пилота/sync; затем пауза.
- **0x20 Pause/Stop**: `pause_ms: u16`; `0` — `TapeBlock::Stop` (останов транспорта), иначе пауза `ms·3500` T (уровень low).
- **0x21 Group start**: `L: u8` + `L` байт — пропустить (но занять индекс блока `Nop`!); **0x22 Group end** — `Nop`.
- **0x23 Jump**: `rel: i16`; цель = индекс этого блока + `rel` (все блоки, включая пропущенные, считаются); выход за границы или `rel == 0` — `InvalidControlFlow`.
- **0x24 Loop start**: `count: u16` (>0), **0x25 Loop end**: тело выполняется `count` раз; вложенные/непарные циклы — `InvalidControlFlow`; `LoopEnd.target` = индекс парного `LoopStart`.
- **0x2A Stop in 48K**: 4-байтовое `len: u32` (0) + `len` байт тела; для 48K — `TapeBlock::Stop`.
- **Пропуск метаданных** (каждый блок занимает индекс `Nop`): `0x30` `N: u8` + `N`; `0x31` `time: u8`, `N: u8`, `N`; `0x32` `len: u16` + `len` байт; `0x33` `N: u8` + `3·N`; `0x35` 10 байт ID + `len: u32` + `len`; `0x5A` 9 байт.
- **0x15, 0x16, 0x17, 0x18, 0x19, 0x1A.., 0x2B, 0x26..0x28, 0x40 и любые неизвестные** — `UnsupportedBlock { id, offset }`. Нулевые длительности импульсов, `used_bits` вне `1..=8`, нулевая длина данных, обрезка посреди поля — `Malformed`/`Truncated` с абсолютным смещением.
- Формат определяется по содержимому: если данные начинаются с `"ZXTape!"` (включая неполный заголовок) — TZX, иначе TAP. Пустой TAP — `EmptyTap`.

### Снапшоты

- **SNA**: ровно `27 + 0xC000 = 49_179` байт. Заголовок: 0 I; 1 L'; 2 H'; 3 E'; 4 D'; 5 C'; 6 B'; 7 F'; 8 A'; 9 L; 10 H; 11 E; 12 D; 13 C; 14 B; 15–16 IY (lo,hi); 17–18 IX; 19 бит 2 = IFF2 (IFF1=IFF2); 20 R; 21 F; 22 A; 23–24 SP; 25 IM (0..=2); 26 border (младшие 3 бита). ОЗУ с offset 27 кладётся в `0x4000..=0xFFFF`. PC = слово по адресу SP (читается из RAM, при SP<0x4000 — из ROM), затем `SP = SP.wrapping_add(2)`. `WZ=0`, `halted=false`, `ei_delay=false`, `nmi_pending=false`, `q=false`, `tstates=0`. IM вне 0..=2 — ошибка.
- **Z80 v1**: 30-байтный заголовок; PC по offset 6 (`u16`). Если `PC != 0` — v1:
  - A=b0, F=b1, C=b2, B=b3, L=b4, H=b5, PC=b6..7, SP=b8..9, I=b10, Rlow=b11, flags=b12, E=b13, D=b14, C'=b15, B'=b16, E'=b17, D'=b18, L'=b19, H'=b20, A'=b21, F'=b22, IY=b23..24, IX=b25..26, IFF1=b27!=0, IFF2=b28!=0, IM=b29&3.
  - `flags = if b12 == 0xFF { 1 } else { b12 }`; border=(flags>>1)&7; R=(b11&0x7F)|((flags&1)<<7); бит 4 (SamRam) — `UnsupportedHardware`; бит 5 — сжатие 48K RAM; IM>2 — ошибка.
  - Без сжатия за 30 байтами идут минимум `0xC000` байт RAM (лишние байты игнорировать; меньшая длина — `Truncated`).
  - Сжатие: `ED ED xx yy` = `yy`, повторённый `xx` раз (1..=255; `xx==0` — ошибка); одиночный `ED` без пары — литерал; конец блока — маркер `00 ED ED 00`, встречающийся на границе кодов (не внутри RLE); должно распаковаться ровно `0xC000`; лишние байты после маркера игнорируются; отсутствие маркера/переполнение/недобор — `InvalidCompression`.
- **Z80 v2/v3**: `PC == 0`; на offset 30 `ext_len: u16`, допустимо 23 (v2) или 54/55 (v3); реальный PC — слово на offset 32; блоки памяти начинаются с `32 + ext_len`. `hardware = b34`; для 48K допустимо только `0` (и `b37 & 0x80 == 0`), иначе `UnsupportedHardware`. Остальные регистры/флаги — из первых 30 байт как в v1 (border/R из flags, биты 4–5 не считаются SamRam/сжатием).
  - Блоки: `len: u16`, `page: u8`, затем данные. `len == 0xFFFF` — 16 384 несжатых байт; иначе `len` байт, сжатых тем же RLE **без** end-маркера и распаковывающихся ровно в 16 384 байта. Страницы 48K: `8 -> 0x4000..=0x7FFF`, `4 -> 0x8000..=0xBFFF`, `5 -> 0xC000..=0xFFFF`; другие — `UnsupportedPage`, повтор — `DuplicatePage`, отсутствие любой из трёх — `MissingPage`. Обрезка — `Truncated`.
- Применение снапшота: заменить RAM, CPU (tstates=0), ULA новым с border снапшота и нулевым временем, Audio новым, ленту вынуть (`tape = None`), клавиатуру/Kempston сохранить. Ошибка разбора не меняет машину.
- `Machine::load_snapshot(data)` автоопределяет: длина ровно 49 179 — SNA, иначе Z80. `Machine::load_snapshot_as(data, SnapshotFormat::{Sna,Z80})` — принудительно (его используют CLI/фронтенд по расширению).

### Флаги блочных I/O (Z80, z80undoc3 / Banks 2018)

- **Одна итерация** (`INI/IND/INIR/INDR/OUTI/OUTD/OTIR/OTDR`): S,Z,Y,X — из нового B (как DEC B); Z=1 при B'=0; N = бит 7 значения; H и C = перенос от `base + value > 255`; P/V = чётность `((sum & 7) ^ B')`.
  - Для `INI/IND/INIR/INDR`: `base = C+1` (inc) или `C-1` (dec) в 8 битах.
  - Для `OUTI/OUTD/OTIR/OTDR`: `base = новый L` **после** `HL±1` (не C±1 и не старый L).
- **Повтор** (когда `block_repeat` оставляет PC на адресе `ED`, добавляет 5 T, итого 21 T):
  - `LDIR/LDDR/CPIR/CPDR`: заменить Y и X битами 13 и 11 стартового PC инструкции (`ED`): `f = (f & !(FLAG_X|FLAG_Y)) | ((pc >> 8) as u8 & (FLAG_X|FLAG_Y))` (pc уже откатан на адрес `ED`); остальные флаги как после одиночной итерации.
  - `INIR/INDR/OTIR/OTDR`: при `B' != 0` (повтор) флаги после 21-T итерации:
    ```
    hcf = sum > 0xFF; p = (sum & 7) ^ B';
    f = (B' & FLAG_S) | (((pc >> 8) as u8) & (FLAG_X | FLAG_Y))
      | if value & 0x80 != 0 { FLAG_N } else { 0 };
    if hcf {
        f |= FLAG_C;
        if value & 0x80 != 0 {
            if B' & 0x0F == 0 { f |= FLAG_H; }
            if parity(p ^ ((B' - 1) & 7)) { f |= FLAG_PV; }
        } else {
            if B' & 0x0F == 0x0F { f |= FLAG_H; }
            if parity(p ^ ((B' + 1) & 7)) { f |= FLAG_PV; }
        }
    } else if parity(p ^ (B' & 7)) {
        f |= FLAG_PV;
    }
    ```
    (`Z=0`; `H/C` в этой ветке — только по формуле; при `B'==0` повтора нет и остаются обычные флаги одиночной итерации).

## Review Focus

Пять классов ошибок, которые вероятнее всего сломают пользователя (каждый закрыт тестами в указанных задачах):
1. **Битые/чужие файлы:** обрезанный TAP/TZX/SNA/Z80, неизвестный TZX-блок, неверный `used_bits`, испорченный RLE, непарный цикл, неверный IM/размер — должны давать `TapeError`/`SnapshotError`/`Error`, не паниковать, не зацикливаться и не менять состояние машины частично (Task 1, 3, 4, 6: тесты ошибок и атомарности `load_tape`/`load_snapshot*`).
2. **Неоднозначности снапшотов:** PC со стека SNA + `SP+2`, IFF1=IFF2 из бита IFF2, `R` с битом 7 из flags, v2/v3 48K страницы 4/5/8 и RLE без маркера, отказ от 128K/16K режимов (Task 3, 4: тесты SNA, v1 compressed/uncompressed, v2/v3 compressed/uncompressed и отказов).
3. **Тайминги ленты и транспорт:** EAR снимается в `t+3+wait`, границы импульсов `[start,end)`, пауза сразу low, `pause=0` игнорируется, stop/play посреди импульса сохраняют остаток и уровень, конец останавливает транспорт, `reset` перематывает и ставит на паузу, `load_snapshot` вынимает ленту (Task 2, 3: юнит-тесты плеера, `MachineBus::io_read` и интеграционные тесты).
4. **Управляющие блоки TZX:** индексы прыжков/циклов считают все физические блоки, включая пропущенные метаданные (`Nop`), цикл исполняет тело `count` раз, `Stop`/`pause=0` останавливают транспорт, бесконечный zero-time jump не вешает эмулятор (Task 1, 2: тесты парсера и плеера).
5. **Недоументированные флаги Z80:** `OUTI/OUTD` считают H/C/PV от нового L; repeat-цикл переписывает X/Y из PC и H/PV по формуле Banks; `z80test` (full/flags/doc/docflags/ccf/memptr) проходит (Task 5, 7: точные юнит-векторы и ignored-приёмочные тесты на реальном ROM).

---

### Task 1: Парсер ленты TAP/TZX (`tape`)

**Files:**
- Create: `crates/zx-core/src/tape/mod.rs`, `crates/zx-core/src/tape/tap.rs`, `crates/zx-core/src/tape/tzx.rs`
- Modify: `crates/zx-core/src/lib.rs` (`pub mod tape; pub use tape::TapeError;`)

**Interfaces:**
- Consumes: —
- Produces:
```rust
// zx_core::tape (публично)
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TapeError {
    EmptyTap,
    Truncated { offset: usize },
    InvalidTzxVersion { major: u8, minor: u8 },
    UnsupportedBlock { id: u8, offset: usize },
    Malformed { offset: usize, message: &'static str },
    InvalidControlFlow { offset: usize },
}
impl std::fmt::Display for TapeError { /* понятные сообщения с offset/block id */ }
impl std::error::Error for TapeError {}

// crate-private модель (доступна tape::player и тестам внутри tape)
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TapeProgram { pub(crate) blocks: Vec<TapeBlock> }
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TapeBlock {
    Nop,
    Pulses { pulses: Vec<u16>, pause_ms: u16 },
    Pause { tstates: u64 },
    Stop,
    Jump { target: usize },
    LoopStart { count: u16 },
    LoopEnd { target: usize },
}
impl TapeProgram {
    pub(crate) fn parse(data: &[u8]) -> Result<Self, TapeError>;
}
```
- `TAP_STANDARD` helper (можно в `tap.rs`): `pulses` для стандартного блока + `pause_ms`. Константы: `PILOT_PULSE=2168`, `PILOT_HEADER=8063`, `PILOT_DATA=3223`, `SYNC1=667`, `SYNC2=735`, `BIT0=855`, `BIT1=1710`, `TSTATES_PER_MS=3500`, `TAP_PAUSE_MS=1000`.
- Все TZX-блоки, включая метаданные и `LoopStart/LoopEnd/Stop`, добавляют ровно один элемент `TapeBlock` (для метаданных — `Nop`), чтобы относительные индексы `Jump`/`LoopEnd` совпадали с физическими блоками TZX.

- [ ] **Step 1: Написать падающие юнит-тесты** в `tape/tap.rs`, `tape/tzx.rs`, `tape/mod.rs` (`#[cfg(test)] mod tests`) с маленькими билдерами `u16le/u24le` и сборкой байтов TAP/TZX.

`tape/tap.rs`:
```rust
#[test]
fn tap_block_standard_header_and_data_pulses() {
    // TAP: блок [0x00, 0x00] (header flag 0) и блок [0xFF, 0x00] (data flag 0xFF)
    let data = tap_blocks(&[&[0x00, 0x00], &[0xFF, 0x00]]);
    let prog = TapeProgram::parse(&data).unwrap();
    assert_eq!(prog.blocks.len(), 2);
    let TapeBlock::Pulses { pulses, pause_ms } = &prog.blocks[0] else { panic!() };
    assert_eq!(*pause_ms, 1000);
    assert_eq!(pulses.len(), 8063 + 2 + 2 * 8 * 2);
    assert_eq!(pulses[0], 2168);
    assert_eq!(pulses[8062], 2168);
    assert_eq!((pulses[8063], pulses[8064]), (667, 735));
    assert_eq!(&pulses[8065..8073], &[855, 855, 855, 855, 855, 855, 855, 855]); // flag 0x00: 8 нулей
    let TapeBlock::Pulses { pulses, .. } = &prog.blocks[1] else { panic!() };
    assert_eq!(pulses.len(), 3223 + 2 + 2 * 8 * 2); // data flag 0xFF -> 3223
    assert_eq!(&pulses[3225..3233], &[1710, 1710, 1710, 1710, 1710, 1710, 1710, 1710]);
}
```
Плюс тесты: `tap_empty_or_zero_block_errors` (`EmptyTap`, `Malformed`), `tap_truncated_header_or_body` (`Truncated`).

`tape/tzx.rs` (проверки парсеров, не плеера):
```rust
#[test]
fn tzx_standard_and_turbo_pulses_and_used_bits() {
    // 0x10: [pause=1000, len=1, data=0xFF]
    // 0x11: pilot=100, sync1=20, sync2=30, zero=4, one=8, pilot_count=3,
    //       used_bits=3, pause=0, len=1, data=0b1010_0000 -> только 3 старших бита: 1,0,1
    let tzx = tzx_with_blocks(&[/* ... */]);
    let prog = TapeProgram::parse(&tzx).unwrap();
    // проверяем длину/значения импульсов: 3×100, 20, 30, 2×8, 2×4, 2×8; pause_ms=0
    // у 0x10: 3223 пилотных, 2 sync, 16 импульсов данных, pause_ms=1000
}

#[test]
fn tzx_tone_sequence_pause_and_metadata_skip() {
    // 0x12 tone(5, 4) -> 4 импульса по 5;
    // 0x13 sequence [7, 9] -> 2 импульса;
    // 0x14 pure data zero=2,one=3,used=8,pause=250,len=1,data=0x01 -> 2×2 + 14×3, pause=250;
    // 0x20 pause 10 -> Pause { tstates: 35_000 }; 0x20 pause 0 -> Stop;
    // 0x21 group L=2 "ab"; 0x22; 0x30 text; 0x31 message; 0x32 archive;
    // 0x33 hw; 0x35 custom; 0x5A glue; 0x2A len=0 -> Stop.
    // Каждый блок занимает индекс; между ними Nop/Stop/Pulses/Pause.
    // Проверить, что все метаданные пропущены без ошибок и не сдвинули следующие блоки.
}

#[test]
fn tzx_jump_and_loop_targets_count_all_blocks() {
    // Блоки: 0x10(data), 0x21(group=metadata), 0x23 jump rel=-2 -> target 0,
    // 0x24 loop count=3, 0x20 pause, 0x25 loop end -> LoopEnd.target == индекс LoopStart,
    // 0x23 jump rel=1 -> target = индекс Jump + 1.
    // Проверить конкретные target/индексы.
}

#[test]
fn tzx_errors_are_explicit() {
    // плохой major -> InvalidTzxVersion { major, minor }
    // обрезка в каждом поле (0x10/0x11/0x12/0x13/0x14/0x2A/0x32/0x35/0x5A) -> Truncated { offset }
    // неизвестный id 0x99 -> UnsupportedBlock { id: 0x99, offset }
    // 0x15/0x18/0x19/0x2B -> UnsupportedBlock
    // used_bits 0 и 9 -> Malformed
    // нулевые длины импульсов -> Malformed
    // jump вне диапазона/rel=0, вложенный/непарный loop -> InvalidControlFlow
}
```
`tape/mod.rs`: `parse_dispatches_by_content` (TZX magic, включая обрезанный `ZXTape!` → `Truncated`; иначе TAP), `parse_empty` (`EmptyTap`).

- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-core tape`
Expected: FAIL — модули/типы не существуют.

- [ ] **Step 3: Реализовать**

- `tape/mod.rs`: публичный `TapeError`, `TapeProgram`/`TapeBlock`, `TapeProgram::parse`: если `data.starts_with(b"ZXTape!")` → `tzx::parse`, иначе `tap::parse`.
- `tape/tap.rs`: построчный разбор TAP с проверкой границ; сборка `pulses` стандартного блока по фактам выше (`used_bits=8`, все байты); `pause_ms=1000`.
- `tape/tzx.rs`: проверка заголовка/версии; последовательный разбор блоков с границами; накопление `Vec<TapeBlock>` с `Nop` для метаданных; для `0x23` сохранить `(index, rel)` и после разбора перевести в `target = index ± rel` с проверкой; для циклов вести `Option<usize>` (индекс `LoopStart`), запрещать вложенность и непарность, `LoopEnd.target = start`; `pause=0` у `0x20` → `Stop`; `0x2A` читает `u32 len`, пропускает `len` байт и даёт `Stop`; ошибки — с абсолютным `offset`.
- `lib.rs`: `pub mod tape; pub use tape::TapeError;`.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-core tape` и `cargo clippy -p zx-core --all-targets -- -D warnings`
Expected: PASS, без предупреждений.

- [ ] **Step 5: Commit**

```bash
git add crates/zx-core/src/tape crates/zx-core/src/lib.rs
git commit -m "feat(zx-core): TAP/TZX parser into paused tape program"
```

---

### Task 2: Плеер ленты, транспорт и EAR (`TapePlayer`, `Machine`)

**Files:**
- Create: `crates/zx-core/src/tape/player.rs`
- Modify: `crates/zx-core/src/tape/mod.rs` (`mod player; pub(crate) use player::TapePlayer;`)
- Modify: `crates/zx-core/src/machine.rs` (поле `tape`, `Error::Tape`, методы, `MachineBus::io_read`, `step_instruction`, `reset`)
- Test: `crates/zx-core/tests/tape_machine.rs`

**Interfaces:**
- Consumes: `TapeProgram`, `TapeBlock`, `TapeError` из Task 1; `MachineBus` из плана 2.
- Produces:
```rust
// tape/player.rs (crate-private)
pub(crate) struct TapePlayer { /* ... */ }
impl TapePlayer {
    pub(crate) fn new(program: TapeProgram) -> Self; // пауза в начале, level=false, pc=0
    pub(crate) fn play(&mut self, now: u64);         // no-op если уже play или at_end
    pub(crate) fn stop(&mut self, now: u64);         // advance_to(now), затем playing=false
    pub(crate) fn rewind(&mut self);                 // в начало, level=false, playing=false
    pub(crate) fn advance_to(&mut self, now: u64);   // ленивое продвижение по абсолютному t
    pub(crate) fn level_at(&mut self, now: u64) -> bool; // advance_to(now), вернуть level
    pub(crate) fn is_playing(&self) -> bool;
}

// machine.rs
pub enum Error {
    InvalidRomSize { got: usize },
    InvalidSampleRate,
    Tape(TapeError),
    // Snapshot(SnapshotError) добавится в Task 3
}
impl Machine {
    pub fn load_tape(&mut self, data: &[u8]) -> Result<(), Error>; // атомарно; вставка = rewind + paused
    pub fn tape_play(&mut self);
    pub fn tape_stop(&mut self);
    pub fn tape_rewind(&mut self);
    pub fn has_tape(&self) -> bool;
    pub fn tape_playing(&self) -> bool;
}
```
- `Machine` больше не хранит `ear_level: bool`: EAR = `tape.level_at(sample_t)` (если лента есть) `|| ula.beeper_high()`.
- `MachineBus<'a>` получает `tape: &'a mut Option<TapePlayer>`; в `io_read` после `ula.advance_to(sample_t, ...)` забирает `ear = tape.as_mut().is_some_and(|t| t.level_at(sample_t))`; для чётных портов бит 6 = `ear || ula.beeper_high()`.
- `step_instruction`: после `cpu.step(&mut bus)` (bus в отдельном блоке/drop) и `ula.advance_to(cpu.tstates, ...)` вызвать `if let Some(t) = tape.as_mut() { t.advance_to(cpu.tstates); }`.
- `reset`: CPU/ULA/Audio как раньше; если лента есть — `tape.rewind()` (остаётся вставленной на паузе в начале). RAM/клавиатура/Kempston сохраняются.
- Контракт `TapePlayer`: импульс переключает уровень в свой начальный момент и держится `[start, start+duration)`; после импульса следующий импульс (в том же или следующем блоке без паузы) переключает уровень в точке границы; пауза `>0` сразу ставит low на `tstates` T и по её окончании уровень остаётся low; пауза `0` не создаёт события; `Stop` останавливает транспорт в этой точке; конец программы останавливает транспорт (`is_playing()==false`) и держит последний уровень. В `play(now)` первый импульс/пауза начинаются ровно в `now`, поэтому `level_at(now)` уже видит уровень первого импульса/паузы. `stop(now)` сначала продвигает плеер до `now`, поэтому остановка посреди импульса сохраняет остаток и уровень; повторный `play(now2)` продолжает остаток с `now2`. `rewind` сбрасывает и позицию, и уровень в low. `LoopStart { count }` исполняет тело `count` раз (счётчик на кадре цикла); `Jump` идёт на абсолютный `target`; цепочка управляющих блоков без времени ограничена (не более `blocks.len()+16` переходов за один вызов продвижения — при превышении транспорт останавливается, чтобы bad TZX не повесил эмулятор).
- В `load_tape` сначала полностью разобрать `TapeProgram::parse(data).map_err(Error::Tape)?`, и только при успехе заменить `self.tape = Some(TapePlayer::new(program))` (существующая лента при ошибке остаётся как была).

- [ ] **Step 1: Написать падающие тесты**

`tape/player.rs` (`#[cfg(test)] mod tests`, вспомогательные билдеры `pulses(&[u64], pause_ms)`):
```rust
#[test]
fn pulses_toggle_at_boundaries_and_stop_at_end() {
    // blocks = [Pulses { pulses: vec![100,100,100,100], pause_ms: 0 }]
    let mut t = TapePlayer::new(program);
    assert!(!t.level_at(0));
    t.play(1000);
    assert!(t.level_at(1000));   // первый импульс high [1000,1100)
    assert!(t.level_at(1099));
    assert!(!t.level_at(1100));
    assert!(t.level_at(1200));
    assert!(!t.level_at(1300));
    assert!(t.level_at(1399));
    assert!(!t.level_at(1400));
    assert!(!t.is_playing());
}
#[test]
fn stop_holds_remaining_and_resume_continues() {
    // pulses [100,100] play(1000); stop(1050); level_at(5000)==true; play(5000);
    // level_at(5049)==true, level_at(5050)==false, после 5100 конец
}
#[test]
fn pause_forces_low_and_zero_pause_is_ignored() {
    // [Pulses{pulses:vec![10], pause_ms:0}, Pause{tstates:100}, Pulses{pulses:vec![10],pause_ms:0}]
    // play(0): high 0..10, low 10..110 (пауза сразу low), high 110..120;
    // level_at(119)==true; после 120 конец, level_at(120)==true (последний уровень держится)
    // [Pulses{vec![10],0}, Pulses{vec![10],0}] без паузы: high 0..10, low 10..20
}
#[test]
fn loop_runs_body_count_times_and_stop_halts() {
    // [LoopStart{count:2}, Pulses{vec![5],0}, LoopEnd{target:0}]: high 0..5, low 5..10, конец
    // [Pulses{vec![10],0}, Stop, Pulses{vec![10],0}]: high 0..10, затем stopped, second never plays
}
#[test]
fn jump_cycle_without_time_stops_instead_of_hanging() {
    // [Jump{target:0}] play(0); level_at(1) returns false, !is_playing()
}
#[test]
fn rewind_resets_to_start_low_and_paused() {
    // play pulse, advance, rewind -> level_at(now)==false, !is_playing(); play заново начинает с первого импульса
}
```
`machine.rs` тесты (в существующем `mod tests`):
```rust
#[test]
fn ear_bit_uses_tape_level_at_sampled_tick() {
    // TZX 0x12: pulse_len=100, count=4 -> 4 импульса по 100 T
    let tzx = ...; // собрать в тесте
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_tape(&tzx).unwrap();
    assert!(m.has_tape() && !m.tape_playing());
    // На t<14335 wait=0; io_read(t, 0x00FE) снимает значение в sample_t=t+3
    m.tape_play(); // tstates == 0, первый импульс high [0,100)
    let mut bus = m.bus();
    assert_eq!(bus.io_read(0, 0x00FE).0 & 0x40, 0x40);       // sample 3 -> high
    assert_eq!(bus.io_read(97, 0x00FE).0 & 0x40, 0x00);      // sample 100 -> low
    assert_eq!(bus.io_read(197, 0x00FE).0 & 0x40, 0x40);     // sample 200 -> high (3-й импульс)
    assert_eq!(bus.io_read(397, 0x00FE).0 & 0x40, 0x00);     // sample 400 -> конец, low
    assert!(!m.tape_playing());
}
#[test]
fn load_tape_error_is_atomic_and_reset_rewinds_pause() {
    // загрузить валидную ленту, play, сдвинуть кадр; load_tape(&[0x01]) -> Err(Error::Tape(..)),
    // has_tape/tape_playing не изменились; reset() -> лента осталась, tape_playing()==false,
    // чтение 0xFE на t=0 даёт bit6=0
}
```
`crates/zx-core/tests/tape_machine.rs`:
```rust
#[test]
fn tape_ends_naturally_after_frames() {
    // TZX с 0x12 pulse_len=100,count=100 (10_000 T); load_tape, play, run_frame -> !tape_playing(),
    // transport stopped; has_tape()==true
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-core tape_machine` / `cargo test -p zx-core tape::player`
Expected: FAIL — нет `TapePlayer`/методов.

- [ ] **Step 3: Реализовать**

- `tape/player.rs`: состояние курсора (индекс блока, индекс импульса/остаток, остаток паузы, текущий уровень, `playing`, `anchor`/`last_now`, стек/кадр цикла для одного уровня, `at_end`); `advance_to` потребляет `now - last` T, обрабатывает нулевые управляющие переходы и старт следующего события на точной границе (в том числе при `delta==0` в конце импульса/паузы), паузы `Pause` и `pause_ms>0` у `Pulses` ставят `level=false`; `stop` вызывает `advance_to(now)`, затем `playing=false`; `play` при `at_end` — no-op; при старте с границы блока сразу запускает первое событие в `now`; защита от zero-time control loop.
- `machine.rs`: заменить `ear_level` на `tape: Option<TapePlayer>`, добавить `Error::Tape`, реализовать `Display`/`Error`, `load_tape` (парсинг до мутации), `tape_play/stop/rewind`, `has_tape`, `tape_playing`, `reset` с `rewind`; обновить `MachineBus`, `io_read`, `step_instruction`, `Machine::new` и тестовый `bus()`.
- `tape/mod.rs`: подключить `player` и реэкспортировать `TapePlayer` crate-private.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-core` (все старые тесты + новые), `cargo clippy -p zx-core --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/zx-core/src/tape crates/zx-core/src/machine.rs crates/zx-core/tests/tape_machine.rs
git commit -m "feat(zx-core): tape player, transport API and EAR sampling at port 0xFE"
```

---

### Task 3: Снапшоты SNA и Z80 v1, `Machine::load_snapshot*`

**Files:**
- Create: `crates/zx-core/src/snapshot.rs`
- Modify: `crates/zx-core/src/lib.rs` (`pub mod snapshot; pub use snapshot::{SnapshotError, SnapshotFormat};`)
- Modify: `crates/zx-core/src/memory.rs` (`rom()`, `load_ram()`)
- Modify: `crates/zx-core/src/ula.rs` (`with_border(border: u8)`)
- Modify: `crates/zx-core/src/machine.rs` (`Error::Snapshot`, `load_snapshot`, `load_snapshot_as`, `apply_snapshot`)
- Test: `crates/zx-core/tests/snapshots.rs`

**Interfaces:**
- Consumes: `Cpu`, `Memory`, `Ula`, `Audio`, `TapePlayer` из предыдущих задач.
- Produces:
```rust
// zx_core::snapshot (публично)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotFormat { Sna, Z80 }

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SnapshotError {
    InvalidSnaLength { got: usize },
    Truncated { needed: usize, got: usize },
    UnsupportedZ80Version { extension_length: u16 },
    UnsupportedHardware { mode: u8 },
    UnsupportedInterruptMode { im: u8 },
    InvalidCompression,
    DuplicatePage { page: u8 },
    MissingPage { page: u8 },
    UnsupportedPage { page: u8 },
}
impl std::fmt::Display for SnapshotError { /* ... */ }
impl std::error::Error for SnapshotError {}

// crate-private
pub(crate) struct Snapshot { pub(crate) cpu: Cpu, pub(crate) ram: Box<[u8; RAM_SIZE]>, pub(crate) border: u8 }
pub(crate) fn parse_snapshot(
    data: &[u8],
    format: Option<SnapshotFormat>,
    rom: &[u8; ROM_SIZE],
) -> Result<Snapshot, SnapshotError>;
```
- `Memory`: `pub fn rom(&self) -> &[u8; ROM_SIZE]`, `pub fn load_ram(&mut self, ram: &[u8; RAM_SIZE])`.
- `Ula::with_border(border: u8) -> Self` (crate-private constructor: как `new()`, но `border_pending = border_latched = border & 7`).
- `Machine`:
```rust
pub fn load_snapshot(&mut self, data: &[u8]) -> Result<(), Error>; // длина == 49_179 => Sna, иначе Z80
pub fn load_snapshot_as(&mut self, data: &[u8], format: SnapshotFormat) -> Result<(), Error>;
```
  Обе функции: `parse_snapshot(data, Some/None, self.memory.rom()).map_err(Error::Snapshot)?` до любых изменений; при успехе заменить RAM, `cpu = snap.cpu` (tstates=0), `ula = Ula::with_border(snap.border)`, `audio = Audio::new(sample_rate)`, `tape = None`; клавиатуру/Kempston не менять. `Error::Snapshot(SnapshotError)` в `Display`/`Error`.

- [ ] **Step 1: Написать падающие юнит-тесты** в `snapshot.rs` (билдеры `sna_bytes`, `z80_header`, `z80_v1`):
```rust
#[test]
fn sna_restores_registers_stack_pc_and_border() {
    // SNA: A=0x11,F=0x22,BC=0x3344,HL=0x5566,DE=0x7788, IX=0x1234,IY=0x5678,
    // A'=0x99,F'=0xAA,BC'=0xBBCC,DE'=0xDDEE,HL'=0xF011, I=0x42,R=0x5A,
    // IFF2 bit in byte19=1, IM=2, border=5, SP=0x9000; в RAM по 0x9000: PC=0x8000.
    let s = parse_snapshot(&sna, Some(SnapshotFormat::Sna), &[0u8; 0x4000]).unwrap();
    assert_eq!((s.cpu.a, s.cpu.f, s.cpu.b, s.cpu.c, s.cpu.h, s.cpu.l, s.cpu.d, s.cpu.e), ...);
    assert_eq!((s.cpu.ix, s.cpu.iy, s.cpu.i, s.cpu.r, s.cpu.im), (0x1234, 0x5678, 0x42, 0x5A, 2));
    assert!(s.cpu.iff1 && s.cpu.iff2);
    assert_eq!((s.cpu.sp, s.cpu.pc, s.cpu.tstates), (0x9002, 0x8000, 0));
    assert_eq!((s.border, s.ram[0x9000 - 0x4000]), (5, 0x00));
    assert!(!s.cpu.halted && !s.cpu.ei_delay && !s.cpu.nmi_pending && !s.cpu.q);
}
#[test]
fn sna_errors_invalid_length_im_and_reads_rom_stack() {
    // len != 49179 -> InvalidSnaLength { got }
    // IM=3 -> UnsupportedInterruptMode { im: 3 }
    // SP=0x3FFE (стек в ROM) читает PC из переданного ROM-массива
}
#[test]
fn z80_v1_uncompressed_and_compressed() {
    // v1 header: PC=0x8000, flags byte12 = border2|Rbit7|compressed; проверить border=(flags>>1)&7,
    // R=(b11&0x7F)|0x80, IFF1/IFF2, IM, alt regs, все пары.
    // uncompressed: 30+49152; compressed: RAM с повторами/литералами ED;
    // маркер 00 ED ED 00; проверить точное восстановление RAM и PC=0x8000.
}
#[test]
fn z80_v1_compression_edge_cases_and_errors() {
    // данные: ED ED 03 41 -> "AAA"; ED 00 -> [ED,00]; ED ED 02 ED -> два ED;
    // marker 00 ED ED 00 завершает; после маркера мусор игнорируется.
    // ошибки: обрезка заголовка/RLE, xx==0, переполнение >0xC000, недобор, нет маркера,
    // flags bit4 SamRam -> UnsupportedHardware, flags==0xFF трактуется как 1 (несжатый, border=0),
    // IM=3 -> UnsupportedInterruptMode, короткий uncompressed -> Truncated.
}
```
`crates/zx-core/tests/snapshots.rs`:
```rust
#[test]
fn load_sna_runs_program_and_sets_border() {
    // SNA с PC=0x8000 (на стеке в SP=0x9000), RAM: программа INC B; JR $ (0x04, 0x18, 0xFD);
    // border=2 (красный). load_snapshot(&sna) -> tstates()==0, cpu().pc==0x8000, sp==0x9002.
    // run_frame() -> cpu().b==1; framebuffer()[0]==0xD70000 и fb[last]==0xD70000
    // (бордюр снапшота применён с нулевого такта, программа не меняет порт 0xFE).
}
#[test]
fn load_z80_v1_compressed_and_auto_detection() {
    // валидный сжатый v1 (PC=0x8000, программа INC B; JR $), load_snapshot() автоопределяет Z80,
    // run_frame() -> cpu().b увеличился; load_snapshot_as(..., Sna) -> ошибка, состояние не изменилось.
}
#[test]
fn snapshot_load_is_atomic_and_ejects_tape() {
    // загрузить валидную ленту (TZX tone), poke_mem, cpu_mut().pc=0x9000, tstates после run_frame;
    // load_snapshot(&[0u8; 10]) -> Err(Error::Snapshot(..)); pc/ram/tape/tstates не изменились.
    // затем load_snapshot(валидная SNA) -> has_tape()==false; RAM/CPU применены; клавиша/джойстик сохранены.
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-core snapshot`
Expected: FAIL — модуль/методы отсутствуют.

- [ ] **Step 3: Реализовать**

- `snapshot.rs`: `SnapshotError`, `SnapshotFormat`, `Snapshot`, `parse_snapshot` (авто: `len == 49_179` → SNA, иначе Z80), `parse_sna` (проверка длины, регистры, PC из RAM/ROM по SP, `SP+2`), `parse_z80_v1` (заголовок, нормализация flags, сжатие/без, создание `Cpu`), `decompress_v1` (скан по кодовым границам с маркером, RLE `ED ED count value`, проверка ровно `0xC000`), `parse_z80` пока возвращает `UnsupportedZ80Version` для v2/v3 (Task 4 заменит). Заполнить все поля `Cpu` включая альтернативные и `wz=0`.
- `lib.rs`: `pub mod snapshot; pub use snapshot::{SnapshotError, SnapshotFormat};`.
- `memory.rs`, `ula.rs`: методы из Interfaces.
- `machine.rs`: `Error::Snapshot`, `load_snapshot`, `load_snapshot_as`, приватный `apply_snapshot`; обновить `Display`/`Error`; проверить, что `reset` после снапшота работает как обычно.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-core` (включая новые `snapshots`), `cargo clippy -p zx-core --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/zx-core/src/snapshot.rs crates/zx-core/src/{lib,memory,ula,machine}.rs crates/zx-core/tests/snapshots.rs
git commit -m "feat(zx-core): SNA and Z80 v1 snapshot loading with atomic apply"
```

---

### Task 4: Z80 v2/v3 для 48K (сжатые и несжатые страницы)

**Files:**
- Modify: `crates/zx-core/src/snapshot.rs`
- Modify: `crates/zx-core/tests/snapshots.rs`

**Interfaces:**
- Consumes: `parse_snapshot`, `Snapshot`, `SnapshotError` из Task 3.
- Produces: то же публичное API (`load_snapshot`/`load_snapshot_as`); v2/v3 48K теперь разбираются, остальные режимы явно отвергаются.

- [ ] **Step 1: Написать падающие тесты** в `snapshot.rs` / `tests/snapshots.rs`:
```rust
#[test]
fn z80_v2_uncompressed_pages() {
    // header PC=0, byte12 border=3 + R bit7, IFF1=1,IFF2=0, IM=1; ext_len=23, real PC=0x8000,
    // hardware=0, flags37=0; страницы 4,5,8 сырыми блоками (len=0xFFFF); проверить карту
    // 8->0x4000, 4->0x8000, 5->0xC000 и запуск программы с 0x8000.
}
#[test]
fn z80_v3_compressed_pages_without_marker() {
    // ext_len=54 и 55; страницы сжаты ED ED count value без маркера (например 16384 нуля:
    // 64×ED ED FF 00 + ED ED 40 00 = 260 байт на страницу); проверить RAM и PC из offset 32.
}
#[test]
fn z80_v2_v3_errors() {
    // ext_len 24/56 -> UnsupportedZ80Version
    // hardware mode 4/6/1 -> UnsupportedHardware
    // byte37 bit7 -> UnsupportedHardware
    // страница 3/9 -> UnsupportedPage; повтор страницы -> DuplicatePage; нет 4/5/8 -> MissingPage
    // обрезка заголовка/блока/страницы -> Truncated; compressed не 16384 -> InvalidCompression;
    // лишние байты <3 после блоков -> Truncated.
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-core z80_v`
Expected: FAIL — v2/v3 возвращают `UnsupportedZ80Version`.

- [ ] **Step 3: Реализовать**

- В `parse_z80`: при `PC==0` читать `ext_len` (30..32), проверить 23/54/55, длину `32+ext_len`, `pc` (32..34), `hardware` (34), `byte37 bit7`; взять остальные регистры/флаги из первых 30 байт (нормализация `flags==0xFF -> 1`, border/R); `offset = 32 + ext_len`.
- Цикл блоков до конца данных: заголовок 3 байта (`len u16`, `page u8`); если `len==0xFFFF` — ровно 16 384 сырых байт, иначе `len` байт RLE-распаковки без end-маркера ровно в 16 384 (`decompress_page(data, 16384) -> Result<Vec<u8>, SnapshotError>`); проверка page/duplicate, копирование в `ram` по `8->0, 4->0x4000, 5->0x8000` (смещения в 48K RAM); после цикла проверить наличие 8,4,5 (`MissingPage`). `state`/`tstates` как в v1.
- Общие ошибки: `Truncated { needed, got }` с абсолютными размерами.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-core snapshot` и `cargo clippy -p zx-core --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/zx-core/src/snapshot.rs crates/zx-core/tests/snapshots.rs
git commit -m "feat(zx-core): Z80 v2/v3 48K snapshots (pages, RLE, hardware checks)"
```

---

### Task 5: Флаги блочных I/O и repeat-цикла Z80

**Files:**
- Modify: `crates/zx-core/src/cpu/ed.rs`
- Modify: `crates/zx-core/src/cpu/tests.rs`

**Interfaces:**
- Consumes: `Cpu`, `Bus`, `alu::parity`, `block_repeat`/`internal` из плана 1.
- Produces: без изменения публичных сигнатур; исправленное поведение `INI/IND/INIR/INDR/OUTI/OUTD/OTIR/OTDR` и repeat-цикла всех блочных (`LDIR/LDDR/CPIR/CPDR/INIR/INDR/OTIR/OTDR`) по разделу «Флаги блочных I/O» выше.

- [ ] **Step 1: Написать/обновить тесты** в `cpu/tests.rs`:
```rust
#[test]
fn outi_outd_flags_use_new_l() {
    // OUTI (ED A3): B=0x10,C=0x7F,HL=0x4000,[HL]=0x90 -> B'=0x0F, HL=0x4001 (new L=1);
    // sum=1+0x90=0x91 (no H/C), p=(1^0x0F)=14 parity odd -> PV=0; X из B' (0x08), N (val.7) ->
    // F = FLAG_X | FLAG_N = 0x0A (старая C+1 формула дала бы H|C).
    // OUTD (ED AB): B=0x08,C=0x7F,HL=0x4000,[HL]=0x01 -> B'=0x07, new L=0xFF;
    // sum=0x100 -> H|C; F = FLAG_H | FLAG_C = 0x11 (старая C-1 формула без переноса).
}
#[test]
fn repeat_cycle_sets_xy_from_start_pc_and_banks_h_pv() {
    // OTIR (ED B3) в PC=0x2800 (bits13/11 = 1/1 -> Y|X=0x28), B=2,C=0,HL=0x4000,[HL]=0x80:
    // new B'=1, new L=1, sum=0x81 (hcf=0), p=(1^1)=0 parity even -> PV; N=1; S/Z=0;
    // F = Y|X|N|PV = 0x2E; PC после шага снова 0x2800, tstates=21.
    // Тот же OTIR в PC=0x8000 (X/Y=0), B=2,C=0,HL=0x3FFE,[HL]=0x80 ->
    // new L=0xFF, sum=0x17F (hcf=1), B'=1 low nibble !=0 -> H=0, C=1, N=1,
    // p=(7^1)=6 parity even -> PV=1; F = C|N|PV = 0x07.
    // INIR (ED B2): аналогично X/Y от PC; проверить ветку hcf=1, N=0:
    // например PC=0x8000, B=2,C=0xFE (C+1=0xFF), [port]=0x01 -> sum=0x100 hcf, B'=1,
    // value.7=0 -> N=0; B' low nibble !=0xF -> H=0, C=1; p=(0^1)=1, (B'+1)&7=2,
    // p^2=3 (2 единицы) -> PV=1; F = C|PV = 0x05.
}
#[test]
fn ldir_cpir_repeat_rewrites_xy_from_start_pc() {
    // LDIR (ED B0) с PC=0x2800, BC=2 -> после шага PC=0x2800, tstates=21; X/Y = 0x28;
    // CPIR (ED B1) с A != (HL), BC=2 -> X/Y = 0x28.
}
```
Обновить старые ожидания в `outi_outd_otir_otdr_semantics_flags_and_wz`, `block_io_flags_gimeno_vectors` и другие тесты, где зашита старая C-формула/отсутствие repeat-флагов.

- [ ] **Step 2: Запустить — новые/обновлённые тесты падают**

Run: `cargo test -p zx-core cpu::tests::outi_outd_flags_use_new_l cpu::tests::repeat_cycle_sets_xy_from_start_pc`
Expected: FAIL — `OUTI/OUTD` используют C±1, repeat не меняет X/Y/H/PV.

- [ ] **Step 3: Реализовать**

- В `ed.rs` вынести `io_block_flags(base: u8, val: u8, new_b: u8) -> u8` (сумма `base+val`, S/Z/Y/X из `new_b`, N=val.7, H|C при переносе, PV=parity((sum&7)^new_b)); для `INI/IND/INIR/INDR` передавать `C+1`/`C-1`; для `OUTI/OUTD/OTIR/OTDR` — **новый L** после обновления HL.
- `block_repeat` разделить/параметризовать: для всех повторов после `pc -= 2` и `internal(5)` переписать X/Y из `(pc>>8) as u8 & (FLAG_X|FLAG_Y)`; для I/O-повторов применить формулу Banks из справочного раздела (использовать `sum`, `new_b`, `value`, `value.7`, `parity`); для `new_b==0`/одиночных итераций оставить обычные флаги. `WZ`/`q`/тайминги не менять без необходимости (их проверит `z80memptr` в Task 7).
- В `ed.rs` вызвать новый helper с контекстом для `LDI/LDD/LDIR/LDDR/CPI/CPD/CPIR/CPDR` и `INI..OTDR`.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-core` и `cargo clippy -p zx-core --all-targets -- -D warnings`
Expected: PASS (все старые + новые).

- [ ] **Step 5: Commit**

```bash
git add crates/zx-core/src/cpu/ed.rs crates/zx-core/src/cpu/tests.rs
git commit -m "fix(cpu): OUTI/OUTD L-based flags and block repeat-cycle X/Y/H/PV"
```

---

### Task 6: Headless-утилита `zx-cli`

**Files:**
- Modify: `Cargo.toml` (добавить `"crates/zx-cli"` в `members`)
- Create: `crates/zx-cli/Cargo.toml`
- Create: `crates/zx-cli/src/args.rs`, `crates/zx-cli/src/keys.rs`, `crates/zx-cli/src/main.rs`
- Create: `crates/zx-cli/tests/cli.rs`

**Interfaces:**
- Consumes: `zx_core::{Config, Error, Machine, SnapshotFormat, input::SpectrumKey}`.
- Produces:
```rust
// args.rs
pub const DEFAULT_FRAMES: u64 = 50;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunArgs {
    pub rom: PathBuf,
    pub tape: Option<PathBuf>,
    pub snapshot: Option<PathBuf>,
    pub tape_play_frame: Option<u64>,
    pub frames: u64,
    pub screenshot: Option<PathBuf>,
    pub keys: Option<PathBuf>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli { Help, Run(RunArgs) }
pub fn parse_args(args: &[String]) -> Result<Cli, String>;

// keys.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent { pub frame: u64, pub key: SpectrumKey, pub pressed: bool }
pub fn parse_key_script(text: &str) -> Result<Vec<KeyEvent>, String>;
```
- `crates/zx-cli/Cargo.toml`: `name = "zx-cli"`, `edition = "2024"`, `publish = false`, `[dependencies] zx-core = { path = "../zx-core" }` — без clap и других зависимостей.
- CLI: `zx-cli run --rom <file> [--tape <file> [--tape-play-frame N] | --snapshot <file>] [--frames N] [--screenshot out.ppm] [--keys keys.txt]`; `--help`/`-h` печатает usage и выходит 0. Дубли флагов, неизвестные флаги, отсутствие значения, `--tape` вместе с `--snapshot`, `--tape-play-frame` без `--tape`, нечисловой N — ошибка (stderr `zx-cli: ...`, код 1).
- `--keys`: текстовый файл, строки `<frame> <KeyName> <down|up>`; пустые строки и строки, начинающиеся с `#`, игнорируются; `KeyName` — точные имена вариантов `SpectrumKey` (`CapsShift`, `Z`, ..., `Num0`..`Num9`, `Enter`, `Space`, `SymbolShift`, ...); ошибка указывает номер строки. События применяются в файле по порядку перед кадром с этим номером.
- Кадры 0-based: для `frame in 0..frames`: применить все `KeyEvent` с `frame == frame`, затем если `tape_play_frame == Some(frame)` вызвать `tape_play()`, затем `run_frame()`, затем `take_audio(&mut scratch); scratch.clear()` (буфер звука не растёт). `frames=0` допустим (скриншот — стартовый пустой кадр).
- `--tape` грузит байты через `machine.load_tape`; `--snapshot`: формат по расширению (`.sna` → `SnapshotFormat::Sna`, `.z80` → `SnapshotFormat::Z80`, иначе понятная ошибка) и `load_snapshot_as`. `--screenshot` пишет бинарный PPM `P6\n448 312\n255\n` + RGB по `framebuffer()` (`0x00RRGGBB`: R=(p>>16)&0xFF, G=(p>>8)&0xFF, B=p&0xFF); ошибки чтения/записи — сообщением и кодом 1.

- [ ] **Step 1: Написать падающие тесты**

`args.rs` unit-тесты:
```rust
#[test]
fn parses_minimal_and_all_flags_with_defaults() {
    // ["run","--rom","rom.bin"] -> RunArgs { rom, tape:None, snapshot:None, tape_play_frame:None,
    //   frames:50, screenshot:None, keys:None }
    // полный набор флагов в произвольном порядке -> все поля;
    // ["--help"]/["run","--help"] -> Cli::Help
}
#[test]
fn rejects_bad_arguments() {
    // нет run/--rom; --tape и --snapshot вместе; --tape-play-frame без --tape;
    // --frames abc; --frames -1; неизвестный флаг; дубль --frames; отсутствие значения
}
```
`keys.rs` unit-тесты:
```rust
#[test]
fn parses_key_script_comments_and_events() {
    // "# c\n300 L down\n304 L up\n380 Space down\n380 SymbolShift down\n"
    // -> 4 события в порядке файла; frame/key/pressed совпадают
}
#[test]
fn key_script_errors_include_line() {
    // "300 Nope down" / "300 L press" / "x L down" / "300 L" -> Err с номером строки
}
```
`crates/zx-cli/tests/cli.rs` (integration, `env!("CARGO_BIN_EXE_zx-cli")`, временная папка `std::env::temp_dir().join(format!("zx-cli-test-{}-{}", process::id(), nanos))`, убрать в конце):
```rust
#[test]
fn run_writes_ppm() {
    // synthetic ROM 16K нулей -> файл rom.bin; запуск:
    // run --rom rom.bin --frames 1 --screenshot out.ppm
    // exit success; out.ppm начинается с "P6\n448 312\n255\n";
    // len == header.len()+448*312*3; первые 3 байта пикселя == [0,0,0].
}
#[test]
fn run_with_tzx_tape_and_play_frame_succeeds() {
    // синтетический TZX 0x12 (pulse_len=100,count=10) в tape.tzx;
    // run --rom rom.bin --frames 1 --tape tape.tzx --tape-play-frame 0 --screenshot out.ppm -> success
}
#[test]
fn cli_errors_exit_nonzero_without_panic() {
    // отсутствующий rom; битый tape (Err загрузки); конфликт --tape/--snapshot;
    // --snapshot file.xyz; отсутствующий keys-файл -> status != 0, stderr содержит "zx-cli:".
}
```

- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-cli`
Expected: FAIL — пакет/бинарь отсутствует.

- [ ] **Step 3: Реализовать**

- `Cargo.toml` workspace member; `crates/zx-cli/Cargo.toml`.
- `args.rs`: ручной разбор `args` (без program name), `--flag value`, значения путей `PathBuf`, `--frames`/`--tape-play-frame` `u64`; `--help`; валидации; текст ошибок.
- `keys.rs`: парсер строк с `split_whitespace`, сопоставление имён всем 40 вариантам `SpectrumKey`, ошибки с `line N`.
- `main.rs`: `main() -> ExitCode`; help/usage; `run` с чтением файлов, `Machine::new`, загрузкой tape/snapshot, применением событий по кадрам, осушением аудио, записью PPM; ошибки в stderr и код 1; никаких `unwrap()` на пользовательских данных.
- `tests/cli.rs`: временные файлы, проверки exit code/stdout/stderr/ppm.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-cli`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml crates/zx-cli
git commit -m "feat(zx-cli): headless runner with tape/snapshot, key scripts and PPM screenshots"
```

---

### Task 7: `z80test` на реальном ROM, скрипт загрузки и добивка CPU

**Files:**
- Create: `testdata/z80test/` (скачанные TAP-файлы, `license.txt`, `readme.txt`, `SOURCE.md`)
- Create: `testdata/scripts/load.scr` (скрипт набора `LOAD ""` + Enter + старт ленты)
- Create: `crates/zx-core/tests/z80test.rs`
- Modify (при падениях): `crates/zx-core/src/cpu/*`, `crates/zx-core/src/cpu/tests.rs` (регрессии)

**Interfaces:**
- Consumes: `Machine`, `SpectrumKey`, реальный ROM `roms/48.rom` (тест вежливо пропускается, если ROM отсутствует — как `boot_rom.rs`), TAP из `testdata/z80test/`.
- Produces: `testdata/z80test/` с исходниками/лицензией; ignored-тесты `z80doc_tap_all_tests_passed`, `z80full_tap_all_tests_passed`, `z80flags_tap_all_tests_passed`, `z80docflags_tap_all_tests_passed`, `z80ccf_tap_all_tests_passed`, `z80memptr_tap_all_tests_passed`; `testdata/scripts/load.scr` для CLI.

- [ ] **Step 1: Добавить `testdata/z80test/` и `testdata/scripts/load.scr`**

- Скачать `https://github.com/raxoft/z80test/releases/download/v1.2a/z80test-1.2a.zip` (MIT, Patrik Rak, v1.2a, SHA-256 zip `7df0443d703e6b3114ea04b4cdef3e13b91421c62e37185c1036d06864cacbaf`), распаковать; скопировать в `testdata/z80test/`: `z80full.tap`, `z80flags.tap`, `z80doc.tap`, `z80docflags.tap`, `z80ccf.tap`, `z80ccfscr.tap`, `z80memptr.tap`, `license.txt`, `readme.txt`; добавить `SOURCE.md` с URL, версией v1.2a, SHA-256 zip и пометкой MIT (автор Patrik Rak).
- `testdata/scripts/load.scr` — ровно эти события (формат `frame key down|up`, 0-based кадры):
```
# Cold boot waits ~300 frames, then types LOAD "" + Enter.
300 L down
304 L up
308 O down
312 O up
316 A down
320 A up
324 D down
328 D up
332 Space down
336 Space up
340 SymbolShift down
344 P down
348 P up
352 SymbolShift up
356 Enter down
360 Enter up
# Use with --tape-play-frame 380: tape starts, Space presses "any key" to start loading.
380 Space down
384 Space up
```

- [ ] **Step 2: Написать падающие/ignored тесты** `crates/zx-core/tests/z80test.rs`

Хелперы в тесте:
- `rom_path()` как в `boot_rom.rs`; если `roms/48.rom` отсутствует — `eprintln!("skipping: ...")` и `return`.
- `fn decode_screen(m: &Machine, rom: &[u8]) -> Vec<String>`: 24 строки по 32 символа. Для каждого знакоместа (`row 0..24`, `col 0..32`) собрать 8 байт по `bitmap_address(y, col)`? В тесте использовать формулу адреса экрана напрямую (`0x4000 | ((y & 0xC0)<<5) | ((y & 7)<<8) | ((y & 0x38)<<2) | col`), сверить с 8-байтовыми глифами ROM-шрифта по адресу `0x3D00 + (ch-0x20)*8` для `ch in 0x20..=0x7F`; неизвестный глиф — `'?'`. (Проверить на загрузочном экране: в тексте есть `Sinclair`.)
- `fn press_key(m: &mut Machine, key: SpectrumKey)`: `set_key(key, true); run 4 frames; set_key(key, false); run 4 frames;` (SymbolShift для `"` удерживать вокруг `press_key(P)`).
- `fn load_and_run_tap(tap: &[u8], rom: &[u8]) -> Vec<String>`: `Machine::new`, загрузить `load_tape(tap)` (лента на паузе), 300×`run_frame`; напечатать `L,O,A,D,Space`, `SymbolShift`+`P` (как в `load.scr`), `Enter`; подождать 20 кадров после `Enter` (появляется приглашение ROM), затем `tape_play()`, нажать `Space`; затем цикл: пачками по 10 кадров `run_frame`, каждые 10 кадров `decode_screen`; остановиться, когда текст содержит `"all tests passed."` или `"tests failed."`; лимит `1_000_000` кадров (при превышении — `panic!("z80test timeout; screen:\n{}", text)`).
- Тесты `#[ignore = "long: runs z80test TAP in release"]`: для каждого файла загрузить `testdata/z80test/<name>.tap` (если нет — `panic!`, т.к. файл коммитится), прогнать, `assert!(text.contains("all tests passed."), "...")` и `assert!(!text.contains("tests failed."))`.

- [ ] **Step 3: Запустить в release — проверить, что падает/проходит**

Run:
```bash
cargo test --release -p zx-core --test z80test -- --ignored --nocapture
```
Expected: сначала возможно FAIL на конкретных тестах CPU (печатается экран с `FAILED`/CRC); исправить причину в `cpu/` строго по z80undoc3/z80test (не подгонять тесты), добавить точечный юнит-тест в `cpu/tests.rs` на каждый исправленный случай; повторять, пока все шесть тестов не напечатают `all tests passed.` (z80ccfscr можно отдельно не запускать или проверить визуально).

- [ ] **Step 4: Проверить `zx-cli` на реальном ROM + z80test TAP**

Run (пример; число кадров подобрать так, чтобы тест завершился, и проверить PPM глазами/по наличию `all tests passed` в декодированном экране):
```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape testdata/z80test/z80memptr.tap --keys testdata/scripts/load.scr \
  --tape-play-frame 380 --frames 100000 --screenshot target/z80memptr.ppm
```
Expected: exit 0, файл PPM создан; при необходимости поправить `load.scr`/кадры и зафиксировать рабочие значения.

- [ ] **Step 5: Полный прогон и коммит**

Run:
```bash
cargo test --workspace
cargo test --release -p zx-core --test z80test -- --ignored --nocapture
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check
```
Expected: всё зелёное, `z80test` — `all tests passed.`

```bash
git add testdata/z80test testdata/scripts/load.scr crates/zx-core/tests/z80test.rs crates/zx-core/src/cpu
git commit -m "test(zx-core): run raxoft z80test 1.2a on real 48K ROM; fix remaining CPU flags"
```

---

### Task 8: Первые реальные игры и снапшоты через `zx-cli` (smoke-приёмка)

**Files:**
- Create (локально, gitignored): `games/plan3/berzerk.tap`, `games/plan3/cherilofthebosque.tzx`, `games/plan3/aura-tunnel.sna`, `games/plan3/aura-tunnel.z80` (локальная конвертация SNA→v1 для проверки `.z80`; не коммитить)
- Modify (только если найдены дефекты): `crates/zx-core/src/{tape,snapshot,machine,cpu}/*`, соответствующие тесты
- Create/обновить при необходимости: `testdata/scripts/load.scr` (если тайминги набора требуют правки)

**Interfaces:**
- Consumes: `zx-cli`, `testdata/scripts/load.scr`, реальный `roms/48.rom`.
- Produces: подтверждение загрузки/запуска реальных TAP, TZX и SNA через настоящий ROM/машину; исправления и регрессионные тесты, если обнаружены дефекты.

- [ ] **Step 1: Скачать файлы в `games/plan3/`**

```bash
mkdir -p games/plan3
curl -L https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/berzerk.tap -o games/plan3/berzerk.tap
curl -L https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/cherilofthebosque.tzx -o games/plan3/cherilofthebosque.tzx
curl -L https://github.com/danamini/aura-tunnel/releases/latest/download/aura-tunnel.sna -o games/plan3/aura-tunnel.sna
wc -c games/plan3/*
```
Ожидается: `aura-tunnel.sna` ровно 49 179 байт; TAP/TZX непустые; `games/` остаётся вне git.
`games/plan3/aura-tunnel.z80` сделать одноразовым локальным скриптом (Python, вне репозитория): разобрать SNA (взять PC из слова по SP, сделать `SP+2`, перенести регистры/альтернативные регистры/I/R/IFF/IM/border в 30-байтный Z80 v1 header, RAM из SNA — в 48K dump) — достаточно для проверки загрузки `.z80`; либо взять публичный 48K `.z80`, если найден.

- [ ] **Step 2: Прогнать TAP и TZX через ROM**

```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape games/plan3/berzerk.tap --keys testdata/scripts/load.scr \
  --tape-play-frame 380 --frames 20000 --screenshot target/berzerk.ppm
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape games/plan3/cherilofthebosque.tzx --keys testdata/scripts/load.scr \
  --tape-play-frame 380 --frames 20000 --screenshot target/cheril.ppm
```
Ожидается: обе команды завершаются кодом 0; PPM не пустой (не все пиксели чёрные/белые; виден экран загрузки/игры). Если игра не стартует/падает загрузка — разобрать причину (тайминги ленты, TZX-блок, ROM-загрузчик), исправить в ядре и добавить регрессионный тест на синтетическом TAP/TZX (не на copyrighted файле).

- [ ] **Step 3: Прогнать SNA и Z80**

```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --snapshot games/plan3/aura-tunnel.sna --frames 100 --screenshot target/aura-sna.ppm
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --snapshot games/plan3/aura-tunnel.z80 --frames 100 --screenshot target/aura-z80.ppm
```
Ожидается: exit 0; PPM содержит меняющуюся картинку демо (не пустой экран). Дополнительно можно скачать `inkfall.z80` (128K, v2 hardware=3) и убедиться, что CLI возвращает понятную ошибку `SnapshotError::UnsupportedHardware`, а не паникует.

- [ ] **Step 4: Проверить регрессии и зафиксировать**

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`
Expected: PASS. Если в шагах 2–3 были исправления — коммит с ними и новыми тестами:
```bash
git add crates testdata
git commit -m "fix(zx-core): real tape/snapshot acceptance regressions"
```
(Если исправлений не потребовалось — коммит не создавать, только сообщить результат.)

---

## Execution Handoff

После сохранения и self-review плана: показать путь `docs/superpowers/plans/2026-12-22-zx-core-tape-snapshots-cli.md`, дождаться подтверждения пользователя и выбора способа исполнения:
- **Subagent-driven** (рекомендуется): 8 задач с чистыми интерфейсами, свежий исполнитель и ревьюер на задачу, затем общее ревью ветки; ошибки в парсерах/флагах CPU дорого ловить в конце.
- **Native**: выполнять задачи подряд в этой сессии, затем одно свежее ревью ветки.
