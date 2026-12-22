# zx-app: фронтенд `zx-spectrum`, приёмка демо/игр, README и `docs/compatibility.md` — план реализации (план 4 из 4)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** сделать нативное окно `zx-spectrum` (winit + softbuffer + cpal + rfd) с точной эмуляцией/темпом/вводом/звуком/загрузкой файлов, провести приёмочные прогоны тайминговых тестов, демо и подборки реальных 48K-игр и оформить `README.md` и `docs/compatibility.md`.

**Architecture:** Новый крейт `crates/zx-app` (bin `zx-spectrum`) использует `zx-core` как единственный эмуляционный источник. Чистые модули `render` (nearest-масштаб в окно), `input` (winit KeyCode → `SpectrumKey`/Kempston/команды с refcount), `session` (загрузка `.tap/.tzx/.sna/.z80`, заголовок, ошибки, команды), `audio` (ring buffer + cpal, конверсия mono→каналы), `pacing` (аудио-клок/таймер 50,08 Гц/турбо) тестируются юнит-тестами; `app.rs` — тонкая клеющая логика `ApplicationHandler` + `softbuffer`. `main.rs` разбирает аргументы и запускает `EventLoop`.

**Tech Stack:** Rust edition 2024, `zx-core` (path), `winit = "0.30.13"`, `softbuffer = "0.4.8"`, `cpal = "0.18.2"`, `rfd = "0.18.0"`; без `unsafe` в наших крейтах.

**Spec:** `docs/superpowers/specs/2026-12-21-zx-spectrum-48k-emulator-design.md` (разделы 1–5, 7.1, 7.9–7.10, 8, 9, 10).

## Global Constraints

- Rust stable, edition 2024; `zx-core` остаётся без внешних зависимостей и `#![forbid(unsafe_code)]`; `zx-app` использует только std + `zx-core` + `winit 0.30.13` + `softbuffer 0.4.8` + `cpal 0.18.2` + `rfd 0.18.0`; `#![forbid(unsafe_code)]` в `lib.rs` и `main.rs` `zx-app`.
- Версии крейтов зафиксированы в `Cargo.toml` (минимальные требования: `winit 0.30.13`, `softbuffer 0.4.8`, `cpal 0.18.2`, `rfd 0.18.0`; `rfd 0.18` требует rustc ≥ 1.92 — отразить в README).
- Не менять существующий публичный API `zx-core` и `zx-cli` без необходимости; ошибки пользовательских файлов/устройств — через `Result`/сообщения, без паник. Никаких ROM-трепов, «магии» автостарта и подмены поведения ROM.
- ROM/игры/демо не коммитятся: `roms/`, `games/` уже в `.gitignore`. Скачанные файлы для приёмки кладутся в `games/` локально; источники, версии, размеры и SHA-256 фиксируются в `docs/compatibility.md`. Свободные тестовые материалы — только в `testdata/` с лицензией.
- Окно: кадр 448×312 (`0x00RRGGBB`), nearest neighbor, целочисленный масштаб, вписанный в окно (чёрные поля), полноэкранный режим; заголовок с именем файла и состоянием ленты `▶`/`■`; без меню/настроек.
- Ввод и команды — ровно по 7.10: буквы/цифры/основные символы, Left Shift=CapsShift, Right Shift=SymbolShift, Space=Space+Fire, стрелки=5/6/7/8+Kempston, Backspace=CapsShift+0, Escape=CapsShift+Space, Enter=Enter, Tab=турбо (удержание); Cmd+O, Cmd+R, Cmd+P, Cmd+Left, Cmd+Ctrl+F/F11; прочие Cmd-сочетания не уходят в Spectrum.
- Темп: аудио-клок с целью буфера ~90 мс (низшая ватерлиния 70 мс, максимум 200 мс), турбо без ожидания и без звука, fallback-таймер 50,08 Гц при недоступном аудио. Звук: моно-сэмплы `zx-core` дублируются на все каналы, переполнение/недостача без паник.
- После каждой задачи: `cargo test --workspace` зелёный, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`; коммит в рабочей ветке. Долгие `z80test` остаются `#[ignore]` и запускаются в release отдельно.

## Справочные факты (поведение и API, не код)

### `zx-core`, доступный фронтенду (план 1–3)

- `zx_core::{Config, Error, Machine, SnapshotFormat}`; `Config { sample_rate: u32 }`; `Machine::new(&rom, config) -> Result<Self, Error>` (ROM ровно 16 384 Б, sample_rate > 0).
- `Machine::{reset, run_frame, framebuffer, take_audio, load_tape, tape_play, tape_stop, tape_rewind, has_tape, tape_playing, set_key, set_kempston, tstates, peek_mem, poke_mem, load_snapshot, load_snapshot_as}`; `framebuffer() -> &[u32]` (448×312 = 139 776 пикселей, `0x00RRGGBB`); `take_audio(&mut Vec<f32>)` дописывает и очищает буфер; `set_key(key: SpectrumKey, pressed: bool)`; `set_kempston(joy: JoystickState)`.
- `zx_core::input::{SpectrumKey, JoystickState}`; `SpectrumKey` содержит 40 клавиш (CapsShift, Z..V, A..G, Q..T, Num1..Num5, Num0, Num9..Num6, P..Y, Enter..H, Space, SymbolShift, M,N,B); `JoystickState { right,left,down,up,fire }`.
- `SnapshotFormat::{Sna, Z80}`; `Error::{InvalidRomSize{got}, InvalidSampleRate, Tape(TapeError), Snapshot(SnapshotError)}`; загрузка ошибочных файлов атомарна; `load_snapshot*` вынимает ленту и сбрасывает время/звук.
- `Machine::take_audio`: `f32` примерно в `[-1,1]`; 1 сэмпл на T-такт → ~44 100/48 000 сэмплов/с; на 1 кадр (69 888 T) ~880.6 сэмплов при 44,1 кГц (~19.968 мс).

### Winit 0.30 / softbuffer 0.4.8 / cpal 0.18.2 / rfd 0.18.0 (проверено по Context7)

- Winit: `EventLoop::new()?`, `event_loop.run_app(&mut app)?`; `ApplicationHandler` с `resumed(&mut self, &ActiveEventLoop)`, `window_event(&mut self, &ActiveEventLoop, WindowId, WindowEvent)`, `about_to_wait(&mut self, &ActiveEventLoop)`; окно создаётся в `resumed` через `event_loop.create_window(Window::default_attributes()...)?`.
- `WindowAttributes`: `.with_title(...)`, `.with_inner_size(LogicalSize::new(896.0, 624.0))`, `.with_min_inner_size(LogicalSize::new(448.0, 312.0))`. `WindowEvent`: `CloseRequested`, `RedrawRequested`, `Resized(PhysicalSize<u32>)`, `KeyboardInput { event, .. }` (`event.physical_key: PhysicalKey`, `event.state: ElementState`, `event.repeat: bool`), `ModifiersChanged(mods)` (`mods.state() -> ModifiersState`, `super_key()`, `control_key()`), `DroppedFile(PathBuf)`, `Focused(bool)`. `window.set_fullscreen(Some(Fullscreen::Borderless(None)))` / `None`; `window.fullscreen().is_some()`; `window.request_redraw()`; `window.set_title(&str)`.
- `KeyCode` (winit::keyboard): `KeyA..KeyZ`, `Digit0..Digit9`, `ArrowLeft/Right/Up/Down`, `Enter`, `Escape`, `Backspace`, `ShiftLeft`, `ShiftRight`, `Space`, `Tab`, `F11`, `KeyO/KeyP/KeyR/KeyF`, `Quote`, `Comma`, `Period`, `Slash`, `Semicolon`, `Minus`, `Backslash`, `BracketLeft`, `BracketRight`.
- Softbuffer: `Context::new(display_handle)`; `Surface::new(&context, window)`; на `RedrawRequested`: `surface.resize(NonZeroU32::new(w)?, NonZeroU32::new(h)?)?`, `let mut buf = surface.buffer_mut()?`, заполнить `&mut [u32]` (0x00RRGGBB), `buf.present()?`. Для `Arc<Window>` использовать его как display/window handle; ошибки `SoftBufferError` логировать, не паниковать.
- Cpal 0.18: `cpal::default_host()`, `host.default_output_device()`, `device.default_output_config() -> Result<SupportedStreamConfig, ...>`; `config.sample_format()`, `.channels()`, `.sample_rate().0`; `let stream_config = config.config();` и `device.build_output_stream::<T,_,_>(stream_config, data_cb, err_cb, None)` для `T = f32 | i16 | u16`; `stream.play()` / `stream.pause()` (StreamTrait); данные в callback приходят как `&mut [T]`, каналы чередуются (`channels = config.channels()`), при недоступном устройстве/формате вернуть `Err(String)` и работать по таймеру.
- Rfd 0.18: `rfd::FileDialog::new().add_filter("ZX Spectrum", &["tap","tzx","sna","z80"]).pick_file() -> Option<PathBuf>`; синхронный вызов из обработчика окна допустим.

### Точные решения UI/логики

- **Масштаб (`render`)**: `scale = max(1, min(w / 448, h / 312))`; `sw = 448*scale`, `sh = 312*scale`; `ox = (w.saturating_sub(sw))/2`, `oy = (h.saturating_sub(sh))/2`; фон окна залить `0`; каждый пиксель `src[y*448+x]` рисовать блоком `scale×scale` в `(ox+x*scale, oy+y*scale)`; если блок выходит за окно — обрезать (маленькое окно/минимум игнорирован ОС), паники нет. Ноль-размер окна — пропуск кадра.
- **Ввод и refcount**: удерживать счётчики для каждой `SpectrumKey` и каждого бита `JoystickState`, чтобы перекрывающиеся источники (например, `LeftShift` + `Backspace` → `CapsShift`, `Space` + `Escape` → `Space`, `Num5` + `ArrowLeft` → `Num5`) не отпускали клавишу раньше времени. Автоповтор (`event.repeat`/повторный `Pressed` уже нажатой физической клавиши) игнорировать. При `Focused(false)` отпустить все удерживаемые Spectrum/Kempston, выключить турбо и очистить active-set.
- **Раскладка**:
  - `KeyA..=KeyZ` → одноимённая `SpectrumKey::A..Z`; `Digit0..=Digit9` → `Num0..Num9`.
  - `ShiftLeft → CapsShift`, `ShiftRight → SymbolShift`, `Enter → Enter`.
  - `Space → Space` + Kempston `fire=true`.
  - `ArrowLeft → Num5` + Kempston left; `ArrowDown → Num6` + down; `ArrowUp → Num7` + up; `ArrowRight → Num8` + right.
  - `Backspace → CapsShift + Num0`; `Escape → CapsShift + Space` (без Kempston fire).
  - `Tab` → турбо только на удержании (press → `Turbo(true)`, release → `Turbo(false)`, повтор игнорировать).
  - Основные символы: `Quote → SymbolShift+P` (`"`), `Comma → SymbolShift+N` (`,`), `Period → SymbolShift+M` (`.`), `Slash → SymbolShift+V` (`/`), `Semicolon → SymbolShift+O` (`;`), `Minus → SymbolShift+D` (`-`), `Backslash → SymbolShift+F` (`\`), `BracketLeft → SymbolShift+Y` (`[`), `BracketRight → SymbolShift+T` (`]`).
  - При `modifiers.super_key()`: `KeyO → OpenFile`, `KeyR → Reset`, `KeyP → ToggleTape`, `ArrowLeft → RewindTape`, `KeyF` при `control_key() → ToggleFullscreen`; остальные Super-сочетания не маппятся в Spectrum. `F11` (без Super или с ним) → `ToggleFullscreen`. Команда срабатывает только на первом `Pressed`, не на повторе/release.
- **Загрузка/сессия**:
  - Расширение файла (ASCII lowercase): `.tap`/`.tzx` → `machine.load_tape(data)` (вставка перематывает и ставит на паузу); `.sna` → `load_snapshot_as(data, Sna)`; `.z80` → `load_snapshot_as(data, Z80)` (вынимает ленту); иное — ошибка без изменения машины.
  - Успешная загрузка: `loaded_name = basename(name)`, `error = None`. Ошибка чтения/разбора: `error = Some(msg)`, машина и `loaded_name` не меняются; сообщение также пишется в stderr. `load_path` при ошибке чтения: `не удалось прочитать '<path>': <err>`; неподдерживаемое расширение: `неподдерживаемый формат файла '<name>': ожидается .tap, .tzx, .sna или .z80`; ошибка ядра: `не удалось загрузить '<name>': <err>`.
  - `title()`: база `ZX Spectrum 48K`; если `loaded_name` — ` — <name>`; если `machine.has_tape()` — ` [▶]` при `tape_playing()==true` иначе ` [■]`; если `error` — ` — ошибка: <msg>`. (Снапшот после загрузки: `has_tape()==false`, символа ленты нет.)
  - `reset()`: `machine.reset()`, `error=None`, `loaded_name` сохраняется (лента остаётся вставленной на паузе [■], если была); `toggle_tape()`: при наличии ленты `tape_stop()` если играет, иначе `tape_play()`; `rewind_tape()`: `tape_rewind()`.
- **Аргументы `zx-spectrum`**: `zx-spectrum [--rom <path>] [file]`; ROM по умолчанию `roms/48.rom`; `--rom` можно в любом месте; один опциональный позиционный файл; `--help`/`-h` печатает usage и выходит 0; дубли `--rom`, неизвестные флаги, несколько файлов, отсутствие значения — ошибка exit 1 с префиксом `zx-spectrum:` в stderr. Ошибка чтения/размера ROM — exit 1 (окно не создаётся). Ошибка опционального файла/перетаскивания — окно продолжает работать, сообщение в stderr и в заголовке.
- **Аудио/pacing**:
  - `AudioBuffer`: ring на `Arc<Mutex<AudioRing>>`; ёмкость `max(1, sample_rate * 200 / 1000)` моно-сэмплов; `push_mono` при переполнении выбрасывает самые старые и возвращает число выброшенных; `fill_f32/i16/u16(out)` заполняет `out.chunks_mut(channels)` одним моно-сэмплом на кадр (все каналы равны), при недостаче — нули; конверсия: `f32` clamp `[-1,1]`; `i16 = (v*32767.0).round()`; `u16 = (((v+1)*0.5).clamp(0,1)*65535.0).round()`. Mutex poison не паникует (берём inner).
  - `AudioOutput::start()`: default host/device/config; формат только F32/I16/U16 (иначе `Err`), строит поток с error-callback, который печатает `ошибка аудиопотока: ...`, вызывает `play()`. `set_paused(bool)` вызывает `stream.pause()/play()`. Если `start()` вернул `Err`, приложение печатает предупреждение и работает без звука по fallback-таймеру.
  - `Pacer::step(now_ns, queued_samples, sample_rate, turbo) -> PaceStep`:
    - `turbo == true`: `Run { frames: 1, audio: false }` и `next_deadline_ns = now_ns + FALLBACK_FRAME_NANOS`.
    - audio включён и `sample_rate > 0`: `target = sample_rate*90/1000`; `frame_samples = max(1, sample_rate*19_968/1_000_000)`; если `queued >= target` → `Wait(Duration::from_millis((queued*1000/sample_rate).saturating_sub(70).max(1) as u64))`; иначе `Run { frames: ceil((target-queued)/frame_samples).clamp(1,8), audio: true }`.
    - fallback: если `now_ns >= next_deadline_ns` → `Run { frames: 1, audio: false }`, `next_deadline_ns = now_ns + 19_968_000`; иначе `Wait(Duration::from_nanos(next_deadline_ns - now_ns))`.
    - `set_audio_enabled(enabled, now_ns)`: при выключении `next_deadline_ns = now_ns` (первый fallback-кадр сразу в срок); включение просто меняет флаг. При `audio_enabled && sample_rate == 0` (до деления) вернуть `PaceStep::Wait(Duration::from_millis(1))`.
  - В `about_to_wait`: `Run { frames, audio }` → выполнить `frames` раз `session.machine_mut().run_frame()`, затем `take_audio(&mut scratch)`; если `audio` — `audio.buffer().push_mono(&scratch)`, иначе (турбо/без устройства) просто очистить scratch (буфер машины не растёт); `window.request_redraw()`; `ControlFlow::Poll`. `Wait(d)` → `ControlFlow::WaitUntil(Instant::now() + d)`. При входе в турбо — `audio.set_paused(true)` и `buffer.clear()`, при выходе — `set_paused(false)`; если аудио нет — не вызывать.
  - `RedrawRequested`: если размеры окна > 0, `surface.resize(w,h)`, `buffer_mut()`, `render::scale_frame(session.machine().framebuffer(), &mut buffer, w, h)`, `buffer.present()`; ошибки `eprintln!`, без паник. `resumed` создаёт окно/контекст/поверхность; `CloseRequested` → `event_loop.exit()`.

### Приёмочные материалы (скачиваются в `games/`, не коммитятся)

- Тайминговые/ULA-тесты (публичные TAP с zxe.io):
  - `Minfo` (2011-08-20, Bobrowski): `https://zxe.io/depot/software/ZX%20Spectrum/Minfo%20%282011-08-20%29%28Bobrowski%2C%20Jan%29%5B%21%5D.tap` (781 Б).
  - `ZX Spectrum Timing Tests 48K v1.0 (Sane Loader)` (2025-05-05, Mark Woodmass): `https://zxe.io/depot/software/ZX%20Spectrum/ZX%20Spectrum%20Timing%20Tests%20-%2048K%20v1.0%20%282025-05-05%29%28Woodmass%2C%20Mark%29%28Sane%20Loader%29%5B%21%5D.tap` (23 473 Б).
  - `ULA Test 3` (2011-08-24, Bobrowski): `https://zxe.io/depot/software/ZX%20Spectrum/ULA%20Test%203%20%282011-08-24%29%28Bobrowski%2C%20Jan%29%5B%21%5D.tap` (1 522 Б).
- Демо с визуальными эффектами: `Aura Tunnel` 48K SNA (`https://github.com/danamini/aura-tunnel/releases/latest/download/aura-tunnel.sna`, 49 179 Б) и `Another World` intro TAP (`https://raw.githubusercontent.com/antirez/anotherworld-zx-spectrum-48k/master/anotherworld.tap`, 35 913 Б).
- Игры (публичные homebrew, retrobrews):
  - TAP: `berzerk.tap` (29 042 Б), `minesweeper48.tap` (11 975 Б), `snaked3.tap` (3 588 Б) — `https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/<file>`.
  - TZX: `cherilofthebosque.tzx` (37 565 Б), `sirababol.tzx` (37 320 Б) — тот же репозиторий (проверяет TZX standard + metadata `0x30`).
  - Снапшоты: один публичный 48K `.sna` и один 48K `.z80` (v1/v2/v3, hardware mode 0) скачать из публичного архива/репозитория с явным источником и записью в `docs/compatibility.md`; проверить заголовок (48K, не 128K) и что игра запускается.
- Для CLI-загрузки используется новый `testdata/scripts/load_tape.scr` (общий префикс набора `LOAD ""` + Enter без z80memptr-хвоста); существующий `testdata/scripts/load.scr` не ломать (он остаётся для z80test/scroll).

## Review Focus

Пять классов ошибок, которые вероятнее всего сломают пользователя (каждый закрыт тестами/проверками в задачах):
1. **Окно/масштаб:** произвольные и нечётные размеры окна, минимальный размер, полноэкранный режим, нулевой размер при сворачивании — кадр не паникует, масштаб целочисленный nearest, поля чёрные, картинка не съезжает (Task 1 render-тесты; Task 5 обработка ошибок/нулевого размера).
2. **Ввод/фокус:** перекрывающиеся источники (LeftShift+Backspace, Space+Escape, Num5+ArrowLeft), автоповтор, потеря фокуса с зажатыми клавишами, Cmd-сочетания не утекают в Spectrum, Tab-турбо только на удержании, отпускание после фокуса (Task 2 input-тесты; Task 5 применение actions).
3. **Файлы/состояние:** битые/пустые/неизвестные файлы и ошибки чтения не меняют машину и показываются в заголовке/stderr; `.tap/.tzx` вставляют на паузе, `.sna/.z80` вынимают ленту; reset сохраняет RAM/перематывает ленту; заголовок с именем/`▶`/`■`/ошибкой (Task 3 session-тесты; Task 5 drop/dialog/args).
4. **Звук/темп:** нет аудиоустройства/неподдерживаемый формат → fallback 50,08 Гц без паники; переполнение/недостача ring buffer, конверсия f32/i16/u16 и дублирование на все каналы; турбо без звука и без роста буфера; пауза/продолжение потока (Task 4 audio-тесты; Task 5 pacing-тесты и дренаж `take_audio`).
5. **Реальные файлы и документация:** тайминговые тесты/демо/игры реально загружаются и запускаются через ROM/снапшоты, а `docs/compatibility.md`/README честно фиксируют источники, версии, форматы, команды и ограничения (Task 6 timing/demo, Task 7 games, Task 8 README/manual-проверка).

---

### Task 1: Крейт `zx-app`, каркас бинаря и масштабирование кадра (`render.rs`)

**Files:**
- Modify: `Cargo.toml` (workspace members += `"crates/zx-app"`)
- Create: `crates/zx-app/Cargo.toml`
- Create: `crates/zx-app/src/lib.rs`
- Create: `crates/zx-app/src/main.rs`
- Create: `crates/zx-app/src/render.rs`

**Interfaces:**
- Consumes: —
- Produces:
```rust
// zx-app Cargo.toml
// [package] name="zx-app", version="0.1.0", edition="2024", publish=false
// [[bin]] name="zx-spectrum", path="src/main.rs"
// [dependencies] zx-core = { path = "../zx-core" }

// lib.rs
#![forbid(unsafe_code)]
pub mod render;

// render.rs
pub const FRAME_WIDTH: usize = 448;
pub const FRAME_HEIGHT: usize = 312;
pub const FRAME_PIXELS: usize = FRAME_WIDTH * FRAME_HEIGHT; // 139_776

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleError {
    ZeroSize,
    BadSourceLength { got: usize },
    BadTargetLength { expected: usize, got: usize },
}

pub fn scale_frame(
    src: &[u32],
    dst: &mut [u32],
    width: usize,
    height: usize,
) -> Result<(), ScaleError>;
```
- `scale_frame` по точной формуле из «Точных решений»: ошибки длины/нулевого размера, фон `0`, `scale = max(1,min(w/448,h/312))`, центрирование `saturating_sub/2`, nearest-блоки `scale×scale`, обрезка по границам окна. `main.rs` пока `#![forbid(unsafe_code)] fn main() {}`.

- [ ] **Step 1: Написать падающие юнит-тесты** в `render.rs` (`#[cfg(test)] mod tests`):
```rust
#[test]
fn identity_scale_frame() {
    // src[i] = i as u32; dst len 448*312; scale_frame(...) == Ok(())
    // dst == src;
}
#[test]
fn double_scale_and_letterbox_even_odd_sizes() {
    // 896x624 -> 2x2 блоки каждого пикселя (проверить (0,0),(1,1),(2,0),(895,623));
    // 1000x700 -> scale 2, ox=52, oy=38; пиксель (52,38)==src[0], (51,37)==0,
    // (52+895,38+623)==src[last], (52+896,38)==0;
    // 1366x768 -> scale 2, ox=235, oy=72; (235,72)==src[0], (234,71)==0.
}
#[test]
fn tiny_window_crops_without_panic() {
    // 300x200 -> scale 1, ox=oy=0; dst[i] == src[i] для width*height видимой части,
    // остаток src не читается за пределы; no panic.
}
#[test]
fn errors_on_zero_or_wrong_lengths() {
    // 0x100/448x0 -> ZeroSize;
    // src len != FRAME_PIXELS -> BadSourceLength { got };
    // dst len != w*h -> BadTargetLength { expected: w*h, got };
    // encode цветов: 0xD7D7D7 -> dst 0xD7D7D7 (0x00RRGGBB не меняется).
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-app`
Expected: FAIL — пакета/файлов нет.

- [ ] **Step 3: Реализовать**

- Добавить `"crates/zx-app"` в workspace, создать манифест (пока только зависимость `zx-core`), `lib.rs`, `main.rs`, `render.rs` по Interfaces. Никаких других модулей/зависимостей пока.
- В `scale_frame` сначала проверить `width==0||height==0`, затем длины (`width.checked_mul(height)`; при переполнении вернуть `BadTargetLength { expected: usize::MAX, got: dst.len() }`), заполнить `dst` нулями и нарисовать блоки с проверкой границ.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-app` (4 passed), `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/zx-app
git commit -m "feat(zx-app): crate skeleton and nearest-neighbor frame scaling"
```

---

### Task 2: Раскладка ввода и hotkeys (`input.rs`)

**Files:**
- Modify: `crates/zx-app/Cargo.toml` (добавить `winit = "0.30.13"`)
- Modify: `crates/zx-app/src/lib.rs` (`pub mod input;`)
- Create: `crates/zx-app/src/input.rs`

**Interfaces:**
- Consumes: `zx_core::input::{SpectrumKey, JoystickState}`; типы `winit::keyboard::{KeyCode, ModifiersState}`, `winit::event::ElementState`.
- Produces:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    OpenFile,
    Reset,
    ToggleTape,
    RewindTape,
    ToggleFullscreen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    Key { key: SpectrumKey, pressed: bool },
    Kempston(JoystickState),
    Turbo(bool),
    Command(AppCommand),
}

#[derive(Debug, Default)]
pub struct InputState { /* active bindings, per-key/joystick refcounts, turbo, hotkey active set */ }

impl InputState {
    pub fn new() -> Self;
    pub fn handle_key(
        &mut self,
        code: KeyCode,
        state: ElementState,
        modifiers: ModifiersState,
    ) -> Vec<InputAction>;
    pub fn focus_lost(&mut self) -> Vec<InputAction>;
    pub fn turbo(&self) -> bool;
}
```
- Точная таблица из «Точных решений»; действия возвращаются только на переходах счётчиков (0→1 press / 1→0 release), Kempston — при изменении `JoystickState`; `focus_lost` возвращает release-действия для всех зажатых ключей/Kempston `default`, `Turbo(false)` если турбо было включено, очищает состояние. Команды — только на первом `Pressed` при соответствующих модификаторах; Super-сочетания вне списка не дают Spectrum-действий. Повторный `Pressed` для уже зажатой физической клавиши игнорируется.

- [ ] **Step 1: Написать падающие юнит-тесты** в `input.rs`:
```rust
#[test]
fn letters_digits_shifts_space_enter() {
    // KeyA + Empty modifiers: Pressed -> Key{A,true}; Repeated/Pressed -> пусто;
    // Released -> Key{A,false}; отпускание незажатой клавиши -> пусто.
    // Digit0->Num0, ShiftLeft->CapsShift, ShiftRight->SymbolShift, Enter->Enter.
    // Space Pressed -> Key{Space,true} + Kempston{fire:true}; Released -> оба false.
}
#[test]
fn arrows_and_composites_refcount_overlaps() {
    // ArrowLeft -> Num5 + Kempston left; одновременный Num5 держит Num5 после release ArrowLeft;
    // release Num5 -> Num5 false. ArrowDown/Up/Right -> Num6/7/8 + down/up/right.
    // Backspace -> CapsShift+Num0; при зажатом LeftShift release Backspace не отпускает CapsShift;
    // Escape -> CapsShift+Space (без fire); при зажатом Space release Escape не отпускает Space.
}
#[test]
fn symbols_map_to_shift_combinations() {
    // Quote -> SymbolShift+P; Comma -> SymbolShift+N; Period -> SymbolShift+M;
    // Slash -> SymbolShift+V; Semicolon -> SymbolShift+O; Minus -> SymbolShift+D;
    // Backslash -> SymbolShift+F; BracketLeft -> SymbolShift+Y; BracketRight -> SymbolShift+T.
    // Проверить press/release для каждого (KeyDown/Up SymbolShift и буквы с учётом refcount).
}
#[test]
fn hotkeys_and_super_swallow_keys() {
    // SUPER + KeyO/R/P/ArrowLeft -> Command(OpenFile/Reset/ToggleTape/RewindTape), без Spectrum-клавиш;
    // SUPER|CONTROL + KeyF -> ToggleFullscreen; F11 (Empty/Super) -> ToggleFullscreen;
    // SUPER+KeyA и SUPER+ArrowRight -> пусто (и release пусто); повторный Pressed hotkey -> пусто.
}
#[test]
fn tab_turbo_and_focus_lost() {
    // Tab Pressed -> Turbo(true), повтор -> пусто; Released -> Turbo(false); turbo()==true/false.
    // Закрыть все данные клавиши (Space, LeftShift, Backspace, Tab, ArrowLeft), затем focus_lost():
    // получить release всех Spectrum-клавиш с нулевыми счётчиками, Kempston default, Turbo(false),
    // turbo()==false; повторный focus_lost() -> пусто.
}
#[test]
fn modifiers_checked_from_argument() {
    // KeyP с пустыми/Shift/CONTROL без SUPER -> Spectrum Key P; с SUPER -> только ToggleTape;
    // KeyF с CONTROL без SUPER -> Spectrum Key F; с SUPER|CONTROL -> только ToggleFullscreen.
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-app input`
Expected: FAIL — модуль отсутствует.

- [ ] **Step 3: Реализовать**

- `input.rs` по Interfaces. Для refcount достаточно `HashMap<SpectrumKey, u8>` (или массив по 40 клавишам + метод индекса) и `[u8;5]`/структура для Kempston-битов; хранить для активной физической клавиши её вклад (`Vec<SpectrumKey>` + `[u8;5]`) в `HashMap<KeyCode, Binding>`, чтобы release снимал ровно его вклады. Для hotkeys — `HashSet<KeyCode>`. Сформировать `JoystickState` из счётчиков → сравнивать с предыдущим и добавлять `InputAction::Kempston(new_state)` при изменении. `winit` KeyCode Hash+Eq.
- `lib.rs`: `pub mod input;`.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-app`, `cargo test --workspace`, clippy, fmt
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/zx-app
git commit -m "feat(zx-app): Spectrum keyboard/Kempston mapping and Cmd hotkeys"
```

---

### Task 3: Сессия загрузки/заголовка/команд (`session.rs`) и аргументы `zx-spectrum` (`args.rs`)

**Files:**
- Modify: `crates/zx-app/src/lib.rs` (`pub mod args; pub mod session;`)
- Create: `crates/zx-app/src/session.rs`
- Create: `crates/zx-app/src/args.rs`

**Interfaces:**
- Consumes: `zx_core::{Config, Error, Machine, SnapshotFormat}`.
- Produces:
```rust
// session.rs
pub struct Session { /* machine, loaded_name: Option<String>, error: Option<String> */ }
impl Session {
    pub fn new(rom: &[u8], sample_rate: u32) -> Result<Self, Error>;
    pub fn machine(&self) -> &Machine;
    pub fn machine_mut(&mut self) -> &mut Machine;
    pub fn load_path(&mut self, path: &Path) -> Result<(), String>;
    pub fn load_named_bytes(&mut self, name: &str, data: &[u8]) -> Result<(), String>;
    pub fn reset(&mut self);
    pub fn toggle_tape(&mut self);
    pub fn rewind_tape(&mut self);
    pub fn title(&self) -> String;
    pub fn last_error(&self) -> Option<&str>;
}

// args.rs
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppArgs {
    pub rom: PathBuf,          // default "roms/48.rom"
    pub file: Option<PathBuf>, // optional positional tape/snapshot
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedArgs {
    Help,
    Run(AppArgs),
}
pub fn parse_args(args: &[String]) -> Result<ParsedArgs, String>;
```
- Точные правила загрузки/ошибок/`title()`/команд и синтаксис args из «Точных решений». `load_path` читает файл (`fs::read`) и делегирует в `load_named_bytes` с basename для сообщений; при ошибке чтения также записывает `error`. `load_named_bytes` определяет расширение из `name` (`Path::new(name).extension()`), приводит к ASCII lowercase; `.tap/.tzx` → `machine.load_tape`, `.sna/.z80` → `machine.load_snapshot_as`; на неуспехе формирует сообщение, кладёт в `error`, возвращает `Err(msg)`; на успехе `loaded_name = basename`, `error=None`. `Session::new` не хранит ROM-ошибку как `error` (возвращает Err).

- [ ] **Step 1: Написать падающие юнит-тесты**

`args.rs`:
```rust
#[test]
fn default_and_full_args() {
    // [] -> Run{rom:"roms/48.rom", file:None}
    // ["--rom","custom.rom"] -> custom; ["game.tap","--rom","r"] -> file+rom;
    // ["--help"]/["-h"]/["--rom","x","--help"] -> Help (help token anywhere).
}
#[test]
fn arg_errors() {
    // ["--rom"] (нет значения), ["--rom","a","--rom","b"] дубль,
    // ["--nope"], ["a","b"] два файла, ["--rom","--foo"] значение-флаг? 
    // (по правилу: значение после --rom начинается с '-' -> ошибка "нет значения").
}
```
`session.rs` (билдеры минимальных валидных TAP/TZX/SNA/Z80 прямо в тесте: TAP блок `len=1, data=[0]`; TZX `"ZXTape!\x1A\x01\x14"` + блок `0x12` pulse=100,count=2; SNA 49 179 байт с SP=0x9000 и PC=0x8000 в RAM; Z80 v1 30+49 152 байт, PC=0x8000, flags=0):
```rust
#[test]
fn tap_and_tzx_load_into_paused_tape_and_title() {
    // Session::new(valid rom, 44100).unwrap();
    // load_named_bytes("My Game.tap", &tap).unwrap();
    // machine().has_tape(), !machine().tape_playing(), title()=="ZX Spectrum 48K — My Game.tap [■]";
    // toggle_tape() -> tape_playing(), title ... [▶]; toggle_tape() -> stopped [■];
    // rewind_tape() -> still has_tape, stopped; load_named_bytes("tone.tzx", &tzx) -> title name tzx [■].
}
#[test]
fn snapshots_replace_machine_and_eject_tape() {
    // После загрузки TAP загрузить SNA с A=0x42, border...: machine().has_tape()==false,
    // machine().cpu().a==0x42, title()=="ZX Spectrum 48K — snap.sna" (без ▶/■);
    // Z80 v1 с PC=0x8000: cpu().pc==0x8000, loaded_name обновлён; машина исполняет код после run_frame.
}
#[test]
fn load_errors_are_atomic_and_visible_in_title() {
    // Успешная загрузка TAP; затем load_named_bytes("bad.tap", &[0x01]) -> Err;
    // has_tape/tape_playing/loaded_name прежние; title содержит "— ошибка: ";
    // last_error() Some; загрузка неизвестного расширения "x.rom" -> Err без изменения;
    // load_path(nonexistent) -> Err с "не удалось прочитать" и title с ошибкой;
    // успешная загрузка/ reset очищают error.
}
#[test]
fn reset_keeps_ram_and_rewinds_tape() {
    // poke_mem(0x8000,0x99) или machine_mut().poke_mem; загрузить и запустить ленту;
    // reset() -> machine().tstates()==0, память сохранена, tape still present & paused,
    // title [■], error None.
}
```
Плюс тест `session_new_rejects_bad_rom_and_sample_rate`.

- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-app args session`
Expected: FAIL — модули отсутствуют.

- [ ] **Step 3: Реализовать**

- `session.rs`, `args.rs` по Interfaces. Для расширения использовать `to_str()`/lossy, ASCII lowercase (`eq_ignore_ascii_case`). Никаких `unwrap` на пользовательских данных; внутренние ошибки `Machine::new` пробрасывать как `Error`, в `Session::new` ок.
- `lib.rs`: добавить модули.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-app`, `cargo test --workspace`, clippy, fmt
Expected: PASS. В `cargo test --workspace` все старые 196+ тестов зелёные.

- [ ] **Step 5: Commit**

```bash
git add crates/zx-app Cargo.lock
git commit -m "feat(zx-app): session file loading/title/commands and CLI args"
```

---

### Task 4: Аудиобуфер, конверсия и поток cpal (`audio.rs`)

**Files:**
- Modify: `crates/zx-app/Cargo.toml` (добавить `cpal = "0.18.2"`)
- Modify: `crates/zx-app/src/lib.rs` (`pub mod audio;`)
- Create: `crates/zx-app/src/audio.rs`

**Interfaces:**
- Consumes: `cpal::{traits::{DeviceTrait, HostTrait, StreamTrait}, SampleFormat, ...}`.
- Produces:
```rust
pub const TARGET_BUFFER_MS: u32 = 90;
pub const MAX_BUFFER_MS: u32 = 200;

#[derive(Clone)]
pub struct AudioBuffer { /* Arc<Mutex<AudioRing>>, channels: u16, sample_rate: u32, capacity: usize */ }

impl AudioBuffer {
    pub fn for_rate(sample_rate: u32, channels: u16) -> Self; // capacity = max(1, rate*200/1000)
    pub fn new(capacity_mono_samples: usize, sample_rate: u32, channels: u16) -> Self;
    pub fn channels(&self) -> u16;
    pub fn sample_rate(&self) -> u32;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    pub fn queued_ms(&self) -> u32;
    pub fn push_mono(&self, samples: &[f32]) -> usize; // число выброшенных старых сэмплов
    pub fn clear(&self);
    pub fn fill_f32(&self, out: &mut [f32]);
    pub fn fill_i16(&self, out: &mut [i16]);
    pub fn fill_u16(&self, out: &mut [u16]);
}

pub struct AudioOutput { /* buffer: AudioBuffer, _stream: cpal::Stream, sample_rate: u32 */ }
impl AudioOutput {
    pub fn start() -> Result<Self, String>;
    pub fn buffer(&self) -> AudioBuffer;
    pub fn sample_rate(&self) -> u32;
    pub fn channels(&self) -> u16;
    pub fn set_paused(&self, paused: bool) -> Result<(), String>;
}
```
- Точные правила ring/конверсии из «Точных решений»; `fill_*` используют `out.chunks_mut(channels as usize)`: на каждый кадр-чанк брать один моно-сэмпл (или 0.0 при пустом ring), писать во все каналы; лишние элементы неполного чанка тоже заполнить тем же/нулём (cpal всегда даёт кратный channels, но не паниковать). `push_mono` с capacity: если добавляем больше ёмкости, оставить последние `capacity`; вернуть сколько старых/новых было отброшено (суммарно `dropped`), тесты фиксируют. `AudioOutput::start`: default host/device/config, формат `F32/I16/U16`, иначе `Err("неподдерживаемый формат аудиовывода: ...")`; ошибки device/config/stream — `Err(String)`; callback'и вызывают `buffer.fill_*` и error-callback печатает `ошибка аудиопотока: {err}`; `stream.play()`; `set_paused(bool)` — `pause`/`play` с маппингом ошибки в `Err(String)`. Никаких паник/`unwrap` на ошибках устройства.

- [ ] **Step 1: Написать падающие юнит-тесты** в `audio.rs`:
```rust
#[test]
fn ring_capacity_and_overflow_keeps_newest() {
    // cap 3; push &[1.0,2.0,3.0,4.0,5.0] -> dropped 2, len 3; fill_f32 stereo 3 кадра:
    // [3,3,4,4,5,5] (старые 1,2 выброшены);
    // push_mono(&[6.0]) при полном -> dropped 1, содержимое 4,5,6.
}
#[test]
fn underflow_fills_silence_and_clamps() {
    // пустой buffer channels=2 out len 4 -> все 0.0;
    // push_mono(&[2.0,-2.0,0.5]); fill_f32 channels=2 (len 6) -> [1,1,-1,-1,0.5,0.5];
    // неполный последний чанк (out len 5, channels2) не паникует.
}
#[test]
fn i16_u16_duplication_and_rounding() {
    // channels=3; push [0.5,-1.0,1.0]; fill_i16 len 9 ->
    // [16384,16384,16384, -32767... , 32767...];
    // fill_u16 -> [49151? проверить формулу: (0.5+1)*0.5*65535=49151.25 -> 49151]
    // [49151, -1->0, 1->65535], все каналы равны;
    // при недостаче кадров 0.0 -> i16 0, u16 32768 (0.0 конвертируется как средний уровень).
}
#[test]
fn queued_ms_rate_edges_and_clear() {
    // sample_rate 44100, channels2: for_rate len 0; push 4410 сэмплов -> queued_ms==100;
    // clear -> empty; sample_rate 0 не паникует (queued_ms==0);
    // channels=0 в new не паникует: fill_* обрабатывает/не зацикливается (защитить channels.max(1)).
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-app audio`
Expected: FAIL — модуль отсутствует.

- [ ] **Step 3: Реализовать**

- `audio.rs`: `AudioRing { samples: VecDeque<f32>, capacity }`; `AudioBuffer` с `Arc<Mutex<...>>`; методы с `lock().unwrap_or_else(|poisoned| poisoned.into_inner())`; `for_rate` и `new`; `channels.max(1)` для безопасности.
- `AudioOutput::start` использует `cpal::default_host()`, `default_output_device().ok_or_else(...)`, `default_output_config()`, match format F32/I16/U16 + `build_output_stream::<T,_,_>(supported.config(), move |data, _| buffer.fill_*(data), move |err| eprintln!("ошибка аудиопотока: {err}"), None)`, `stream.play()`. Хранить `buffer`, `stream`, `sample_rate`.
- `lib.rs`: `pub mod audio;`.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-app`, `cargo test --workspace`, clippy, fmt
Expected: PASS (compilation cpal 0.18.2 на текущей платформе).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/zx-app
git commit -m "feat(zx-app): audio ring buffer, mono-to-device conversion and cpal output"
```

---

### Task 5: Темп (`pacing.rs`) и окно/цикл (`app.rs`, `main.rs`)

**Files:**
- Modify: `crates/zx-app/Cargo.toml` (добавить `softbuffer = "0.4.8"`, `rfd = "0.18.0"`)
- Modify: `crates/zx-app/src/lib.rs` (`pub mod pacing; pub mod app;`)
- Create: `crates/zx-app/src/pacing.rs`
- Create: `crates/zx-app/src/app.rs`
- Modify: `crates/zx-app/src/main.rs` (реальный main)

**Interfaces:**
- Consumes: `Session`, `AppArgs`, `ParsedArgs`, `InputState`/`InputAction`/`AppCommand`, `AudioOutput`/`AudioBuffer`, `render::scale_frame`; winit/softbuffer/rfd.
- Produces:
```rust
// pacing.rs
pub const FALLBACK_FRAME_NANOS: u64 = 19_968_000; // 69_888 T / 3.5 MHz

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaceStep {
    Run { frames: usize, audio: bool },
    Wait(std::time::Duration),
}

pub struct Pacer { /* audio_enabled, next_deadline_ns */ }
impl Pacer {
    pub fn new(audio_enabled: bool) -> Self;
    pub fn set_audio_enabled(&mut self, enabled: bool, now_ns: u64);
    pub fn step(&mut self, now_ns: u64, queued_samples: usize, sample_rate: u32, turbo: bool) -> PaceStep;
}

// app.rs
pub fn run(args: AppArgs) -> Result<(), String>; // создаёт EventLoop и запускает ApplicationHandler
```
- `Pacer::step` — строго по формулам из «Точных решений». `app::run`:
  - `AudioOutput::start()` → при Err `eprintln!("аудио недоступно, используется таймер 50.08 Гц: {err}")`, `sample_rate=44100`; при Ok `sample_rate=audio.sample_rate()`.
  - Прочитать ROM `fs::read(&args.rom)` (Ошибка → `Err("не удалось прочитать ROM '<path>': ...")`); `Session::new(&rom, sample_rate)` (Ошибка → `Err("не удалось создать машину: ...")`); если `args.file` Some — `session.load_path(path)`; при ошибке `eprintln!("{}", err)` (ошибка уже в `session.error`/заголовке), но окно запускается.
  - `EventLoop::new()` и `run_app(&mut app)` с маппингом ошибок в `Err(String)`.
  - `struct App` хранит `session: Session`, `audio: Option<AudioOutput>`, `input: InputState`, `modifiers: ModifiersState`, `start: Instant`, `pacer: Pacer`, `scratch: Vec<f32>`, `window: Option<Arc<Window>>`, `context/surface` (softbuffer), `last_title: String`.
  - `resumed`: создать окно с title `session.title()`, `LogicalSize(896,624)`, min `LogicalSize(448,312)`; создать `softbuffer::Context`/`Surface` (`Arc<Window>` handles); если ошибка — eprintln + `event_loop.exit()`; `window.request_redraw()`.
  - `window_event`: `CloseRequested` exit; `Resized` request_redraw; `RedrawRequested` — рендер (проверить w/h>0, `resize`, `buffer_mut`, `scale_frame`, `present`, ошибки eprintln); `KeyboardInput` — если `PhysicalKey::Code(code)`, `input.handle_key(code, event.state, self.modifiers)` применить actions: `Key` → `machine_mut().set_key`, `Kempston` → `set_kempston`, `Turbo(t)` → при t: `audio.set_paused(true)`+`buffer.clear()`, при false: `set_paused(false)`, `Command` → `OpenFile` (rfd pick_file, фильтр, при Some `load_path`), `Reset`, `ToggleTape`, `RewindTape`, `ToggleFullscreen` (`set_fullscreen` переключить `Some(Fullscreen::Borderless(None))`/`None`), затем синхронизировать заголовок; `ModifiersChanged` → `self.modifiers = mods.state()`; `DroppedFile(path)` → `load_path`, лог ошибки, синхронизировать заголовок; `Focused(false)` → применить `input.focus_lost()` (клавиши/Kempston/turbo, при турбо снять паузу/очистить звук), sync title; `Focused(true)` ничего.
  - `about_to_wait`: вычислить `now_ns = start.elapsed().as_nanos() as u64`, `queued = audio.buffer().len()`/rate (или 0/44100), вызвать `pacer.step(..., input.turbo())`; `Run { frames, audio }` → прогнать кадры, дренируя `take_audio` в `scratch` (при `audio` пушить в буфер, иначе просто `scratch.clear()`), `window.request_redraw()`, `event_loop.set_control_flow(ControlFlow::Poll)`; `Wait(d)` → `ControlFlow::WaitUntil(Instant::now() + d)`.
  - `main.rs`: `#![forbid(unsafe_code)]`; `parse_args` на `std::env::args().skip(1)`; `Help` — напечатать usage в stdout (`zx-spectrum [--rom <path>] [file]`, описание управления/форматов) и exit 0; ошибка args — `zx-spectrum: ...` в stderr exit 1; `Run(args)` — `zx_app::app::run(args)`, ошибка → stderr `zx-spectrum: ...` exit 1.

- [ ] **Step 1: Написать падающие юнит-тесты** в `pacing.rs`:
```rust
#[test]
fn audio_pacing_fills_target_then_waits() {
    // Pacer::new(true), rate 44100, queued 0 -> Run{frames:5,audio:true}
    // (target=3969, frame_samples=880 => ceil(4.51)=5);
    // queued 3969 -> Wait(20ms) (90ms-70ms);
    // queued 3500 (79ms) -> ceil(469/880)=1 -> Run{1,true};
    // queued 4410 (100ms) -> Wait(30ms);
    // rate 48000 target=4320, frame_samples=958 -> queued 0 => ceil(4320/958)=5.
}
#[test]
fn turbo_runs_one_frame_without_audio() {
    // step(1_000, 0, 44100, true) -> Run{1,false}, даже если audio_enabled=false/true;
    // turbo до того как deadline; затем turbo=false и audio_enabled=false:
    // deadline установлен now+19_968_000, сначала Wait, на нём Run.
}
#[test]
fn fallback_timer_50_08_hz() {
    // Pacer::new(false).step(0,0,44100,false) -> Run{1,false};
    // step(0,...) -> Wait(19_968_000ns); step(19_967_999) -> Wait(1ns);
    // step(19_968_000) -> Run{1,false}; step(50_000_000) -> Run{1,false} (просрочка один кадр,
    // следующий deadline=now+19_968_000, без пачки кадров).
}
#[test]
fn enable_disable_audio_and_zero_rate_no_panic() {
    // set_audio_enabled(false, 123) -> на step(123) Run; set_audio_enabled(true, ...) ->
    // step с queued 0 -> Run{frames>0,audio:true}; audio_enabled=true, sample_rate=0 ->
    // Wait(Duration::from_millis(1)), без деления на ноль.
}
```
- [ ] **Step 2: Запустить — падают**

Run: `cargo test -p zx-app pacing`
Expected: FAIL — модуль отсутствует.

- [ ] **Step 3: Реализовать**

- `pacing.rs` по Interfaces.
- `app.rs`/`main.rs` по описанию выше. Использовать `std::num::NonZeroU32` для resize; `winit::dpi::LogicalSize`; `winit::window::{Fullscreen, Window}`; `winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop}`; `winit::application::ApplicationHandler`; `winit::event::{ElementState, WindowEvent}`; `winit::keyboard::{Key, ModifiersState, PhysicalKey}`; `softbuffer::{Context, Surface}`; `rfd::FileDialog`.
- `lib.rs`: `pub mod pacing; pub mod app;`.
- Без `unwrap` на пользовательских данных/ошибках устройства; допустимы `NonZeroU32::new(w).ok_or`/ранний return при 0; ошибки окна/поверхности/рендера — eprintln/exit без паники. Если `softbuffer::Surface` требует иных generic-параметров для `Arc<Window>`, подобрать типы по компилятору, сохранив поведение.
- Убедиться, что при `--rom` + `file` окно стартует с загруженным файлом/ошибкой в заголовке; при `--help` окно не создаётся.

- [ ] **Step 4: Запустить — проходят**

Run: `cargo test -p zx-app`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo run -p zx-app -- --help` (exit 0), `cargo run -p zx-app -- --rom` (exit 1, stderr `zx-spectrum:`)
Expected: PASS. При наличии дисплея — короткий smoke-запуск `zx-spectrum --rom roms/48.rom` (процесс живёт несколько секунд, без паники; закрыть).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/zx-app
git commit -m "feat(zx-app): winit/softbuffer window, input commands, audio pacing and turbo"
```

---

### Task 6: Приёмка тайминговых тестов/демо и старт `docs/compatibility.md`

**Files:**
- Create: `testdata/scripts/load_tape.scr` (общий скрипт набора `LOAD ""` + Enter)
- Create (локально, gitignored): `games/acceptance/minfo.tap`, `games/acceptance/timing48k-sane.tap`, `games/acceptance/ulatest3.tap`, `games/acceptance/aura-tunnel.sna`, `games/acceptance/anotherworld.tap`
- Create: `docs/compatibility.md`
- Modify (при обнаружении дефектов): `crates/zx-core/*`/`crates/zx-cli/*` с синтетическими регрессиями; `docs/compatibility.md` фиксирует результаты.

**Interfaces:**
- Consumes: `zx-cli`, `testdata/scripts/load_tape.scr`, реальный ROM `roms/48.rom`; публичные TAP/SNA из «Приёмочных материалов».
- Produces: `testdata/scripts/load_tape.scr` (только события набора, без z80memptr-хвоста); `docs/compatibility.md` с заголовком/методикой/таблицей тайминговых тестов и демо (позже Task 7 дописывает игры); исправления ядра (если нужны) + тесты.

- [ ] **Step 1: Создать `testdata/scripts/load_tape.scr`**

Точное содержимое (0-based кадры; реальный 48K ROM: `J` вставляет `LOAD`, кавычки — SymbolShift+P два раза; без Space во время загрузки; лента стартует на кадре 380):
```
# Cold boot 300 frames, then type LOAD "" + Enter on real 48K BASIC (J = LOAD keyword).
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
Не менять `testdata/scripts/load.scr` (он с хвостом для z80test). Проверить, что `zx-cli` принимает `load_tape.scr`.

- [ ] **Step 2: Скачать тайминговые тесты/демо в `games/acceptance/`**

```bash
mkdir -p games/acceptance
curl -fsSL 'https://zxe.io/depot/software/ZX%20Spectrum/Minfo%20%282011-08-20%29%28Bobrowski%2C%20Jan%29%5B%21%5D.tap' -o games/acceptance/minfo.tap
curl -fsSL 'https://zxe.io/depot/software/ZX%20Spectrum/ZX%20Spectrum%20Timing%20Tests%20-%2048K%20v1.0%20%282025-05-05%29%28Woodmass%2C%20Mark%29%28Sane%20Loader%29%5B%21%5D.tap' -o games/acceptance/timing48k-sane.tap
curl -fsSL 'https://zxe.io/depot/software/ZX%20Spectrum/ULA%20Test%203%20%282011-08-24%29%28Bobrowski%2C%20Jan%29%5B%21%5D.tap' -o games/acceptance/ulatest3.tap
curl -fsSL 'https://github.com/danamini/aura-tunnel/releases/latest/download/aura-tunnel.sna' -o games/acceptance/aura-tunnel.sna
curl -fsSL 'https://raw.githubusercontent.com/antirez/anotherworld-zx-spectrum-48k/master/anotherworld.tap' -o games/acceptance/anotherworld.tap
wc -c games/acceptance/*
```
Ожидается: `aura-tunnel.sna` == 49 179; остальные ненулевые; SHA-256 посчитать и записать в `docs/compatibility.md`. `games/` не коммитить.

- [ ] **Step 3: Прогнать TAP-тесты через CLI и проверить экраны**

Для каждого TAP выполнить (время/кадры подобрать по факту; начинать с `--frames 12000` и при необходимости увеличить):
```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape games/acceptance/<test>.tap --keys testdata/scripts/load_tape.scr \
  --tape-play-frame 380 --frames 12000 --screenshot target/<test>.ppm
```
Ожидается: exit 0, PPM 419 343 байта; открыть/декодировать скриншот (`sips -s format png` + просмотр) и убедиться, что тест реально выполнил проверки (например, `Minfo` выводит машинную информацию; `Timing Tests` — итоговый результат прохождения; `ULA Test 3` — экран/результат теста). Если тест печатает больше экрана и ждёт `scroll?`, добавить локальный `games/acceptance/<test>.scr` с Enter-тапами (по аналогии с `testdata/scripts/load.scr`), не меняя общий `load_tape.scr`. Если тест сообщает о провале тайминга/контеншна/floating bus — разобрать причину в `zx-core`, исправить и добавить **синтетический** регрессионный тест (не коммитя TAP); записать в отчёт.
Прогнать SNA-демо и Another World TAP:
```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --snapshot games/acceptance/aura-tunnel.sna --frames 300 --screenshot target/aura-sna.ppm
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape games/acceptance/anotherworld.tap --keys testdata/scripts/load_tape.scr \
  --tape-play-frame 380 --frames 12000 --screenshot target/anotherworld.ppm
```
Ожидается: exit 0, осмысленные не пустые скриншоты (демо/интро меняется со временем; для Aura проверить 100 и 300 кадров).

- [ ] **Step 4: Создать `docs/compatibility.md` (секция таймингов/демо)**

Структура файла (русский):
```markdown
# Совместимость ZX Spectrum 48K

## Как проверялось
ROM `roms/48.rom` 16384 Б (локально, не в репозитории); запуск через `zx-cli`/`zx-spectrum`; команды, клавиши/скрипты, кадры и скриншоты; `z80test` 1.2a — 6/6 (`cargo test --release -p zx-core --test z80test -- --ignored`).

## Тайминги, контеншн, ULA, floating bus
| Тест/демо | Версия/автор | Источник | Файл/размер/SHA-256 | Команда/кадры | Результат | Примечания |
...
## Демо
...
## Игры
(заполняется в Task 7)
## Известные ограничения
128K/+2/+3, AY, 0x15 direct recording, запись/снапшоты, клоны, и т. п.
```
Заполнить таблицы фактическими URL/размерами/SHA-256/командами/результатами; проставить честный статус (pass/known issue). Если в Step 3 нашлись/исправлены дефекты — описать их и тесты.

- [ ] **Step 5: Проверки и коммит**

Run: `cargo test --workspace`, `cargo test --release -p zx-core --test z80test -- --ignored`, clippy, fmt; `git status --short` (в `games/`/`target/` ничего не коммитится).
```bash
git add docs/compatibility.md testdata/scripts/load_tape.scr crates
git commit -m "docs: compatibility matrix for timing tests/demos; add generic tape load script"
```
(Если изменений в `crates` нет — коммитить docs+script; если нет и их? они есть.)

---

### Task 7: Приёмка подборки игр `.tap/.tzx/.sna/.z80` и дополнение `docs/compatibility.md`

**Files:**
- Create (локально, gitignored): `games/acceptance/berzerk.tap`, `minesweeper48.tap`, `snaked3.tap`, `cherilofthebosque.tzx`, `sirababol.tzx`, один `.sna` и один `.z80` 48K-игры из публичного источника; при необходимости `games/acceptance/<game>.scr` (скрипты нажатий для старта игры).
- Modify: `docs/compatibility.md` (секция «Игры»)
- Modify (при дефектах): `crates/zx-core/*`, синтетические регрессии.

**Interfaces:**
- Consumes: `zx-cli`, `testdata/scripts/load_tape.scr`, реальный ROM, `docs/compatibility.md` из Task 6.
- Produces: проверенная подборка 48K-игр (минимум 2 TAP, 2 TZX, 1 SNA, 1 Z80; все запускаются и как минимум стартуют в игровой процесс), обновлённый `docs/compatibility.md` с источниками/версиями/хешами/командами/скриншотами; фиксы/тесты при найденных дефектах.

- [ ] **Step 1: Скачать игры**

```bash
curl -fsSL https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/berzerk.tap -o games/acceptance/berzerk.tap
curl -fsSL https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/minesweeper48.tap -o games/acceptance/minesweeper48.tap
curl -fsSL https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/snaked3.tap -o games/acceptance/snaked3.tap
curl -fsSL https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/cherilofthebosque.tzx -o games/acceptance/cherilofthebosque.tzx
curl -fsSL https://raw.githubusercontent.com/retrobrews/zxspectrum-games/master/sirababol.tzx -o games/acceptance/sirababol.tzx
```
Дополнительно найти и скачать из публичного архива/репозитория:
- 48K `.sna` игру (SP/PC/RAM валидные, `id` не 128K; проверить, что заголовок SNA 49 179 Б);
- 48K `.z80` игру (v1/v2/v3 с `hardware mode == 0` / PC!=0 для v1; проверить, что не 128K).
Записать URL, имя/версию, размер и SHA-256. Снапшоты брать из публичного 48K-архива (World of Spectrum / Spectrum Computing / публичные репозитории). Если отдельного публичного `.z80`-снапшота нет, допустимо локально сконвертировать скачанный публичный 48K `.sna` в несжатый Z80 v1 (как в плане 3) и явно пометить это в `docs/compatibility.md`; обратная ситуация аналогично. Не коммитить файлы.

- [ ] **Step 2: Прогнать TAP/TZX через ROM и добиться старта игры**

Для каждой TAP/TZX-игры:
```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape games/acceptance/<game> --keys testdata/scripts/load_tape.scr \
  --tape-play-frame 380 --frames 20000 --screenshot target/<game>-title.ppm
```
Проверить скриншот (конвертировать в PNG, просмотреть): загрузился титульный/меню экран. Для старта игры добавить локальный `games/acceptance/<game>.scr` (клавиша старта: например, Berzerk — `Space`/fire; Cheril — выбор `1` и т.п.; кадры подобрать по скриншотам) и повторить:
```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --tape games/acceptance/<game> --keys games/acceptance/<game>.scr \
  --tape-play-frame 380 --frames 26000 --screenshot target/<game>-play.ppm
```
Ожидается: exit 0, на `-play.ppm` виден игровой процесс (не только титул/меню), нет зависания/мусора. Для SNA/Z80-игр:
```bash
cargo run -p zx-cli --release -- run --rom roms/48.rom \
  --snapshot games/acceptance/<game>.sna --frames 1000 --screenshot target/<game>.ppm
```
(и для `.z80`), проверить осмысленный игровой экран. Если обнаружены баги загрузки/таймингов/ввода — исправить в `zx-core` с синтетическим регрессионным тестом (без copyrighted данных), повторить прогон.

- [ ] **Step 3: Дополнить `docs/compatibility.md`**

В таблицу «Игры» добавить столбцы: игра/версия/автор, источник, формат/размер/SHA-256, команда/скрипт/кадры, результат (титул/игра), примечания. Указать, что файлы лежат локально в `games/` и не входят в репозиторий; перечислить использованные клавиши старта; для снапшотов — версию формата/режим. Обновить «Известные ограничения», если что-то встретилось.

- [ ] **Step 4: Проверки и коммит**

Run: `cargo test --workspace`, `cargo test --release -p zx-core --test z80test -- --ignored`, clippy, fmt; `git status --short` (без игр/скриншотов).
```bash
git add docs/compatibility.md crates
git commit -m "docs: game compatibility matrix; fix defects found by real games"
```
(Если кода нет — `git add docs/compatibility.md` и commit с сообщением docs.)

---

### Task 8: `README.md` и финальная ручная проверка GUI

**Files:**
- Create: `README.md`
- Modify: `docs/compatibility.md` (если ручная проверка выявила уточнения)
- Modify (при дефектах GUI/ядра): `crates/zx-app/*`, `crates/zx-core/*` + тесты.

**Interfaces:**
- Consumes: все крейты/бинарники `zx-core`, `zx-cli`, `zx-spectrum`; `docs/compatibility.md`; `testdata/scripts/{load.scr,load_tape.scr}`.
- Produces: README с полной инструкцией; отчёт о финальной проверке GUI (и фиксы, если нужны).

- [ ] **Step 1: Написать `README.md` (русский)**

Обязательные разделы:
- **Что это:** эмулятор ZX Spectrum 48K на Rust (Z80 с недокументированными инструкциями/флагами/MEMPTR, ULA 48K с контеншном/floating bus/точным видео/бипером, лента TAP/TZX, снапшоты SNA/Z80, фронтенд `zx-spectrum`, headless `zx-cli`).
- **Требования и сборка:** Rust stable (edition 2024; для `rfd 0.18` нужен rustc ≥ 1.92), macOS/Linux/Windows-совместимые крейты; `cargo build --release`; бинарники `target/release/zx-spectrum` и `target/release/zx-cli`. ROM в репозиторий не входит — нужен свой `48.rom` (16384 байта).
- **Быстрый старт GUI:** `cargo run --release -p zx-app -- --rom roms/48.rom [файл]` или `target/release/zx-spectrum [--rom <rom>] [файл]`; ROM по умолчанию `roms/48.rom`; опциональный файл `.tap/.tzx/.sna/.z80`; drag-and-drop и Cmd+O.
- **Управление:** таблица клавиш из Global Constraints (включая основные символы, стрелки+Kempston, Backspace/Escape, Tab-турбо, Cmd+O/R/P/Left, Cmd+Ctrl+F/F11); примечание, что `Cmd` = Super/⌘ на macOS, прочие Cmd-сочетания остаются системе.
- **Лента:** вставка `.tap/.tzx` — rewinds+paused; в BASIC набрать `LOAD ""` (кавычки — клавиша `"` или Right Shift+P) и Cmd+P; заголовок `[■]/[▶]`; Cmd+Left — rewind; Cmd+P — play/stop; снапшоты вынимают ленту; `LOAD ""` не трогает ROM.
- **Форматы и ограничения:** `.tap`, `.tzx` (поддерживаемые блоки 0x10–0x14, 0x20–0x25, 0x2A, метаданные; 0x15/0x18/0x19/0x2B и др. — явная ошибка), `.sna` 48K, `.z80` v1/v2/v3 48K; 128K/+2/+3, AY, клоны, запись, сохранение снапшотов/save states, Kempston mouse, настройки/меню — вне объёма. Ошибки загрузки — в заголовке/консоли.
- **Турбо:** удержание Tab — эмуляция без ожидания, звук отключён; после отпускания обычный темп.
- **`zx-cli`:** команда `run --rom ... [--tape ... [--tape-play-frame N] | --snapshot ...] [--frames N] [--screenshot out.ppm] [--keys file]`; формат key-скрипта `<frame> <KeyName> <down|up>`, ссылки на `testdata/scripts/load_tape.scr`/`load.scr`; PPM 448×312; пример запуска.
- **Тесты и приёмка:** `cargo test --workspace`; `cargo test --release -p zx-core --test z80test -- --ignored` (6 тестов, 1.2a, MIT); ссылки на `testdata/z80test/SOURCE.md`, `docs/compatibility.md`; ROM/игры не коммитятся.
- **Структура:** кратко `crates/zx-core`, `crates/zx-cli`, `crates/zx-app`, `testdata`, `docs`.

- [ ] **Step 2: Финальная ручная проверка GUI**

Запустить `cargo run --release -p zx-app -- --rom roms/48.rom` (при наличии дисплейной сессии; если окно не создаётся в среде — зафиксировать это и проверить всё, что доступно без дисплея). Проверить и записать в отчёт:
1. Окно открывается, заголовок `ZX Spectrum 48K`, кадр BASIC/ROM виден, масштабирование целочисленное (изменить размер окна/полный экран F11 и Cmd+Ctrl+F).
2. Ввод: набрать `LOAD ""` с PC-клавиш (включая `"`), проверить CapsShift/SymbolShift/стрелки/Backspace/Escape/Space.
3. Загрузка: drag-and-drop `.tap` и `.tzx` (например, `games/acceptance/berzerk.tap`, `cherilofthebosque.tzx`) и `.sna`/`.z80`; заголовок с именем и `[■]/[▶]`; Cmd+P стартует/останавливает; Cmd+Left перематывает; Cmd+R сбрасывает; Cmd+O открывает rfd-диалог.
4. Звук/темп: при наличии аудиоустройства слышен бипер/игра без треска и сбоев темпа; при отключённом/недоступном устройстве — предупреждение и работа по таймеру; Tab-турбо ускоряет без звука, отпускание возвращает темп.
5. Турбо-загрузка реальной игры (Tab) и длительная игра (несколько минут) без падений/утечек; при возможности оценить загрузку CPU в release (цель — несколько процентов одного ядра); ошибки загрузки показываются в заголовке/консоли.
Если GUI-сессия/звук недоступны в среде исполнителя, честно указать, какие пункты проверены автоматически/логически, а какие остаются ручными; не выдумывать проверку. Все найденные дефекты исправить с тестами.

- [ ] **Step 3: Финальные проверки и коммит**

Run:
```bash
cargo test --workspace
cargo test --release -p zx-core --test z80test -- --ignored
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
cargo run -p zx-app -- --help
```
Expected: всё зелёное; `git status` не содержит ROM/игры/скриншоты.
```bash
git add README.md docs/compatibility.md crates
git commit -m "docs: add README and finalize GUI acceptance notes"
```
(Если дефектов нет и docs не менялись — минимум README commit.)

---

## Execution Handoff

После сохранения и self-review плана: показать путь `docs/superpowers/plans/2026-12-22-zx-app-frontend-acceptance.md`, дождаться подтверждения и выбора способа исполнения:
- **Subagent-driven** (рекомендуется): свежий исполнитель и ревьюер на каждую из 8 задач, затем общее ревью ветки; основной риск — интеграция winit/softbuffer/cpal и ручная приёмка, лучше ловить по задачам.
- **Native**: выполнять задачи подряд в этой сессии, затем одно свежее ревью ветки.
