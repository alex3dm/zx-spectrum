use crate::audio::Audio;
use crate::bus::Bus;
use crate::cpu::Cpu;
use crate::input::{JoystickState, Keyboard, SpectrumKey, is_kempston_port};
use crate::memory::{Memory, ROM_SIZE};
use crate::snapshot::{Snapshot, SnapshotError, SnapshotFormat, parse_snapshot};
use crate::tape::{TapeError, TapePlayer, TapeProgram};
use crate::ula::{Ula, contention_delay, floating_bus_byte};

/// Настройки создания [`Machine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// Частота дискретизации звука в герцах.
    pub sample_rate: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            sample_rate: 44_100,
        }
    }
}

/// Ошибки создания [`Machine`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Размер ПЗУ не равен 16 384 байтам.
    InvalidRomSize {
        /// Фактически переданный размер в байтах.
        got: usize,
    },
    /// Частота дискретизации равна нулю.
    InvalidSampleRate,
    /// Ошибка разбора ленты TAP/TZX.
    Tape(TapeError),
    /// Ошибка разбора снапшота SNA/Z80.
    Snapshot(SnapshotError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::InvalidRomSize { got } => {
                write!(f, "размер ПЗУ должен быть 0x4000 байт, получено {got}")
            }
            Error::InvalidSampleRate => {
                write!(f, "частота дискретизации должна быть больше нуля")
            }
            Error::Tape(err) => write!(f, "ошибка ленты: {err}"),
            Error::Snapshot(err) => write!(f, "ошибка снапшота: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Tape(err) => Some(err),
            Error::Snapshot(err) => Some(err),
            _ => None,
        }
    }
}

/// Машина ZX Spectrum 48K: процессор, ULA, память, звук и устройства ввода.
pub struct Machine {
    cpu: Cpu,
    ula: Ula,
    audio: Audio,
    memory: Memory,
    keyboard: Keyboard,
    kempston: JoystickState,
    tape: Option<TapePlayer>,
    sample_rate: u32,
}

impl Machine {
    /// Создаёт машину с заданным ПЗУ (ровно 16 384 байта) и настройками.
    pub fn new(rom: &[u8], config: Config) -> Result<Self, Error> {
        if rom.len() != ROM_SIZE {
            return Err(Error::InvalidRomSize { got: rom.len() });
        }
        if config.sample_rate == 0 {
            return Err(Error::InvalidSampleRate);
        }
        let rom_arr: &[u8; ROM_SIZE] = rom.try_into().unwrap();
        Ok(Self {
            cpu: Cpu::new(),
            ula: Ula::new(),
            audio: Audio::new(config.sample_rate),
            memory: Memory::new(rom_arr),
            keyboard: Keyboard::new(),
            kempston: JoystickState::default(),
            tape: None,
            sample_rate: config.sample_rate,
        })
    }

    /// Сбрасывает процессор, ULA и звук; ОЗУ, клавиатура и джойстик
    /// сохраняются, лента (если вставлена) перематывается на паузу в начало.
    pub fn reset(&mut self) {
        self.cpu = Cpu::new();
        self.ula = Ula::new();
        self.audio = Audio::new(self.sample_rate);
        if let Some(tape) = self.tape.as_mut() {
            tape.rewind();
        }
    }

    /// Разбирает и вставляет ленту TAP/TZX; при ошибке существующая лента не
    /// меняется. Успешная вставка перематывает ленту и ставит её на паузу.
    pub fn load_tape(&mut self, data: &[u8]) -> Result<(), Error> {
        let program = TapeProgram::parse(data).map_err(Error::Tape)?;
        self.tape = Some(TapePlayer::new(program));
        Ok(())
    }

    /// Загружает снапшот SNA или Z80, определяя формат по длине данных:
    /// 49 179 байт — SNA, иначе Z80.
    ///
    /// При ошибке разбора состояние машины не меняется. При успехе
    /// заменяются ОЗУ, процессор и ULA (с бордюром снапшота), время
    /// сбрасывается в ноль, звук пересоздаётся, лента вынимается;
    /// клавиатура и Kempston сохраняются.
    pub fn load_snapshot(&mut self, data: &[u8]) -> Result<(), Error> {
        let snap = parse_snapshot(data, None, self.memory.rom()).map_err(Error::Snapshot)?;
        self.apply_snapshot(snap);
        Ok(())
    }

    /// Загружает снапшот в принудительно указанном формате.
    ///
    /// Ошибка разбора не меняет состояние машины; при успехе выполняется
    /// то же применение, что и в [`Machine::load_snapshot`].
    pub fn load_snapshot_as(&mut self, data: &[u8], format: SnapshotFormat) -> Result<(), Error> {
        let snap =
            parse_snapshot(data, Some(format), self.memory.rom()).map_err(Error::Snapshot)?;
        self.apply_snapshot(snap);
        Ok(())
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        self.memory.load_ram(&snap.ram);
        self.cpu = snap.cpu;
        self.ula = Ula::with_border(snap.border);
        self.audio = Audio::new(self.sample_rate);
        self.tape = None;
    }

    /// Запускает воспроизведение ленты с текущей позиции.
    pub fn tape_play(&mut self) {
        let now = self.cpu.tstates;
        if let Some(tape) = self.tape.as_mut() {
            tape.play(now);
        }
    }

    /// Останавливает ленту в текущей позиции, сохраняя остаток события.
    pub fn tape_stop(&mut self) {
        let now = self.cpu.tstates;
        if let Some(tape) = self.tape.as_mut() {
            tape.stop(now);
        }
    }

    /// Перематывает ленту в начало и ставит на паузу.
    pub fn tape_rewind(&mut self) {
        if let Some(tape) = self.tape.as_mut() {
            tape.rewind();
        }
    }

    /// Вставлена ли лента.
    pub fn has_tape(&self) -> bool {
        self.tape.is_some()
    }

    /// Идёт ли воспроизведение ленты.
    pub fn tape_playing(&self) -> bool {
        self.tape.as_ref().is_some_and(TapePlayer::is_playing)
    }

    /// Выполняет инструкции до завершения текущего кадра.
    pub fn run_frame(&mut self) {
        let target = self.ula.completed_frames() + 1;
        while self.ula.completed_frames() < target {
            self.step_instruction();
        }
    }

    /// Выполняет одну инструкцию процессора и продвигает ULA до нового времени.
    pub fn step_instruction(&mut self) {
        let Self {
            cpu,
            ula,
            audio,
            memory,
            keyboard,
            kempston,
            tape,
            ..
        } = self;
        {
            let mut bus = MachineBus {
                ula,
                memory,
                audio,
                keyboard: &*keyboard,
                kempston: *kempston,
                tape: &mut *tape,
            };
            cpu.step(&mut bus);
        }
        ula.advance_to(cpu.tstates, memory, audio);
        if let Some(tape) = tape.as_mut() {
            tape.advance_to(cpu.tstates);
        }
    }

    /// Последний завершённый кадр (448×312 пикселей в формате `0x00RRGGBB`).
    pub fn framebuffer(&self) -> &[u32] {
        self.ula.framebuffer()
    }

    /// Переносит накопленные сэмплы звука в `out`, очищая внутренний буфер.
    pub fn take_audio(&mut self, out: &mut Vec<f32>) {
        self.audio.take(out);
    }

    /// Устанавливает состояние клавиши матрицы.
    pub fn set_key(&mut self, key: SpectrumKey, pressed: bool) {
        self.keyboard.set_key(key, pressed);
    }

    /// Устанавливает состояние Kempston-джойстика.
    pub fn set_kempston(&mut self, joy: JoystickState) {
        self.kempston = joy;
    }

    /// Число прошедших T-тактов процессора.
    pub fn tstates(&self) -> u64 {
        self.cpu.tstates
    }

    /// Читает байт памяти (ПЗУ или ОЗУ) без побочных эффектов.
    pub fn peek_mem(&self, addr: u16) -> u8 {
        self.memory.read(addr)
    }

    /// Записывает байт в ОЗУ; запись в ПЗУ игнорируется.
    pub fn poke_mem(&mut self, addr: u16, val: u8) {
        self.memory.write(addr, val);
    }

    /// Доступ к процессору только для чтения.
    pub fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    /// Изменяемый доступ к процессору.
    pub fn cpu_mut(&mut self) -> &mut Cpu {
        &mut self.cpu
    }
}

/// Шина машины для процессора: контеншн, порты, floating bus и продвижение ULA.
struct MachineBus<'a> {
    ula: &'a mut Ula,
    memory: &'a mut Memory,
    audio: &'a mut Audio,
    keyboard: &'a Keyboard,
    kempston: JoystickState,
    tape: &'a mut Option<TapePlayer>,
}

/// Рассчитывает ожидания I/O-цикла 48K и такт записи `write_t`.
///
/// Возвращает `(wait, write_t)`: суммарное ожидание контеншена и момент
/// побочного эффекта записи (после T1, до поздней фазы). Такт выборки при
/// чтении равен `t + 3 + wait`.
fn io_cycle(t: u64, port: u16) -> (u32, u64) {
    let contended = (0x4000..=0x7FFF).contains(&port);
    let ula_port = port.is_multiple_of(2);
    let mut cur = t;
    let mut wait: u32 = 0;
    // Ранняя фаза: задержка до T1, если адрес порта в области контеншена.
    if contended {
        let d = contention_delay(cur);
        cur += u64::from(d);
        wait += d;
    }
    cur += 1;
    let write_t = cur;
    // Поздняя фаза: T2..T4.
    if ula_port {
        let d = contention_delay(cur);
        wait += d;
    } else if contended {
        for step in 0..3 {
            let d = contention_delay(cur);
            wait += d;
            if step < 2 {
                cur += u64::from(d) + 1;
            }
        }
    }
    (wait, write_t)
}

impl Bus for MachineBus<'_> {
    fn read_opcode(&mut self, t: u64, addr: u16) -> (u8, u32) {
        let wait = if (0x4000..=0x7FFF).contains(&addr) {
            contention_delay(t)
        } else {
            0
        };
        (self.memory.read(addr), wait)
    }

    fn read_mem(&mut self, t: u64, addr: u16) -> (u8, u32) {
        let wait = if (0x4000..=0x7FFF).contains(&addr) {
            contention_delay(t)
        } else {
            0
        };
        (self.memory.read(addr), wait)
    }

    fn write_mem(&mut self, t: u64, addr: u16, val: u8) -> u32 {
        let wait = if (0x4000..=0x7FFF).contains(&addr) {
            contention_delay(t)
        } else {
            0
        };
        let tw = t + u64::from(wait) + 1;
        self.ula.advance_to(tw, self.memory, self.audio);
        self.memory.write(addr, val);
        wait
    }

    fn io_read(&mut self, t: u64, port: u16) -> (u8, u32) {
        let (wait, _write_t) = io_cycle(t, port);
        let sample_t = t + 3 + u64::from(wait);
        self.ula.advance_to(sample_t, self.memory, self.audio);
        let ear = self
            .tape
            .as_mut()
            .is_some_and(|tape| tape.level_at(sample_t));
        let value = if port.is_multiple_of(2) {
            0xA0 | self.keyboard.read((port >> 8) as u8)
                | if ear || self.ula.beeper_high() {
                    0x40
                } else {
                    0
                }
        } else if is_kempston_port(port) {
            self.kempston.kempston_bits()
        } else {
            floating_bus_byte(sample_t, self.memory)
        };
        (value, wait)
    }

    fn io_write(&mut self, t: u64, port: u16, val: u8) -> u32 {
        let (wait, write_t) = io_cycle(t, port);
        if port.is_multiple_of(2) {
            self.ula.port_write(write_t, val, self.memory, self.audio);
        }
        wait
    }

    fn int_ack(&mut self, t: u64) -> (u8, u32) {
        self.ula.advance_to(t, self.memory, self.audio);
        (0xFF, 0)
    }

    fn int_active(&mut self, t: u64) -> bool {
        self.ula.advance_to(t, self.memory, self.audio);
        crate::ula::int_active(t)
    }

    fn contend_internal(&mut self, t: u64, addr: u16, cycles: u32) -> u32 {
        if !(0x4000..=0x7FFF).contains(&addr) {
            return 0;
        }
        let mut cur = t;
        let mut wait = 0u32;
        for _ in 0..cycles {
            let d = contention_delay(cur);
            wait += d;
            cur += u64::from(d) + 1;
        }
        wait
    }
}

#[cfg(test)]
impl Machine {
    fn bus(&mut self) -> MachineBus<'_> {
        MachineBus {
            ula: &mut self.ula,
            memory: &mut self.memory,
            audio: &mut self.audio,
            keyboard: &self.keyboard,
            kempston: self.kempston,
            tape: &mut self.tape,
        }
    }

    fn ula_advance_for_tests(&mut self, t: u64) {
        self.ula.advance_to(t, &self.memory, &mut self.audio);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_validates_rom_and_sample_rate() {
        let rom = [0u8; 0x4000];
        assert_eq!(
            Machine::new(&[], Config::default()).err(),
            Some(Error::InvalidRomSize { got: 0 })
        );
        assert_eq!(
            Machine::new(&[0u8; 16_385], Config::default()).err(),
            Some(Error::InvalidRomSize { got: 16_385 })
        );
        assert_eq!(
            Machine::new(&rom, Config { sample_rate: 0 }).err(),
            Some(Error::InvalidSampleRate)
        );
        assert!(
            Machine::new(
                &rom,
                Config {
                    sample_rate: 44_100
                }
            )
            .is_ok()
        );
    }

    #[test]
    fn memory_contention_waits() {
        for (t, w) in [
            (14_334u64, 0u32),
            (14_335, 6),
            (14_336, 5),
            (14_337, 4),
            (14_338, 3),
            (14_339, 2),
            (14_340, 1),
            (14_341, 0),
            (14_342, 0),
            (14_343, 6),
            (57_344, 0),
        ] {
            let rom = [0u8; 0x4000];
            let mut m = Machine::new(&rom, Config::default()).unwrap();
            let mut bus = m.bus();
            assert_eq!(bus.read_mem(t, 0x4000).1, w, "read at {t}");
            assert_eq!(bus.read_mem(t, 0x8000).1, 0);
            assert_eq!(bus.read_mem(t, 0x3FFF).1, 0);
        }
    }

    #[test]
    fn contend_internal_recurrence_and_address_range() {
        let rom = [0u8; 0x4000];
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        let mut bus = m.bus();
        // 48K: только 0x4000..=0x7FFF контеншится.
        assert_eq!(bus.contend_internal(14_335, 0x3FFF, 1), 0);
        assert_eq!(bus.contend_internal(14_335, 0x8000, 1), 0);
        assert_eq!(bus.contend_internal(14_335, 0x0000, 1), 0);
        // 14335: задержка 6, затем 14342 (слот 7) — 0, затем 14343 — снова 6.
        assert_eq!(bus.contend_internal(14_335, 0x5B00, 1), 6);
        assert_eq!(bus.contend_internal(14_335, 0x5B00, 2), 6);
        assert_eq!(bus.contend_internal(14_335, 0x5B00, 3), 12);
        // 14338 (слот 3): задержка 3, затем 14342 — 0.
        assert_eq!(bus.contend_internal(14_338, 0x4000, 2), 3);
    }

    #[test]
    fn jr_in_contended_memory_contends_internal_cycles() {
        // JR -2 в контеншн-области: M1 4T+6, чтение e 3T+4, 5 внутренних тактов
        // с адресом байта смещения (0x5B01) дают 5+0+6+0+6 = 17 ожиданий.
        let rom = [0u8; 0x4000];
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x5B00, 0x18);
        m.poke_mem(0x5B01, 0xFE);
        m.cpu_mut().pc = 0x5B00;
        m.cpu_mut().tstates = 14_335;
        m.step_instruction();
        assert_eq!(m.cpu().pc, 0x5B00);
        assert_eq!(m.tstates(), 14_374);

        // То же в неконтеншн-области: 4 + 3 + 5 = 12 T без ожиданий.
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x9000, 0x18);
        m.poke_mem(0x9001, 0xFE);
        m.cpu_mut().pc = 0x9000;
        m.cpu_mut().tstates = 14_335;
        m.step_instruction();
        assert_eq!(m.cpu().pc, 0x9000);
        assert_eq!(m.tstates(), 14_347);
    }

    #[test]
    fn inc_hl_contends_internal_cycles_at_ir_address() {
        // INC HL (0x23) в контеншн-области: выборка M1 4T+6 -> t=14345,
        // R становится 0x01; 2 внутренних такта с адресом IR=0x5B01:
        // 14345 (слот 2, delay 4) + 14350 (слот 7, delay 0) = wait 4.
        // Итого 14335 + 4 + 6 + 2 + 4 = 14351.
        let rom = [0u8; 0x4000];
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x5B00, 0x23);
        m.cpu_mut().pc = 0x5B00;
        m.cpu_mut().i = 0x5B;
        m.cpu_mut().tstates = 14_335;
        m.step_instruction();
        assert_eq!(m.cpu().h, 0);
        assert_eq!(m.cpu().l, 1);
        assert_eq!(m.tstates(), 14_351);

        // Контроль вне контеншн-области (IR=0x9001): ровно 6 T без ожиданий.
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x9000, 0x23);
        m.cpu_mut().pc = 0x9000;
        m.cpu_mut().i = 0x90;
        m.cpu_mut().tstates = 14_335;
        m.step_instruction();
        assert_eq!(m.tstates(), 14_341);
    }

    #[test]
    fn ldi_contends_internal_cycles_at_de_address() {
        // LDI (ED A0): код с 0x8000 (не контеншн): fetch ED 4T -> 14339,
        // fetch A0 4T -> 14343; чтение (HL=0x9000) 3T -> 14346;
        // запись (DE=0x4000, t=14346, слот 3) wait 3 -> 14352;
        // 2 внутренних такта с адресом DE=0x4000: 14352 (слот 1, delay 5)
        // и 14358 (слот 7, delay 0) = wait 5 -> 14359.
        let rom = [0u8; 0x4000];
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x8000, 0xED);
        m.poke_mem(0x8001, 0xA0);
        m.poke_mem(0x9000, 0x42);
        m.cpu_mut().pc = 0x8000;
        m.cpu_mut().h = 0x90;
        m.cpu_mut().l = 0x00;
        m.cpu_mut().d = 0x40;
        m.cpu_mut().e = 0x00;
        m.cpu_mut().b = 0x00;
        m.cpu_mut().c = 0x01;
        m.cpu_mut().tstates = 14_335;
        m.step_instruction();
        assert_eq!(m.cpu().h, 0x90);
        assert_eq!(m.cpu().l, 0x01);
        assert_eq!(m.cpu().d, 0x40);
        assert_eq!(m.cpu().e, 0x01);
        assert_eq!(m.cpu().b, 0x00);
        assert_eq!(m.cpu().c, 0x00);
        assert_eq!(m.peek_mem(0x4000), 0x42);
        assert_eq!(m.tstates(), 14_359);
    }

    #[test]
    fn write_mem_effect_time_and_contended_write() {
        // t=14334: запись успевает к выборке bitmap 0x4000 на 14338 -> ячейка 0 белая
        let rom = [0u8; 0x4000];
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            bus.write_mem(10, 0x5800, 0x07);
            let w = bus.write_mem(14_334, 0x4000, 0xFF);
            assert_eq!(w, 0);
        }
        m.ula_advance_for_tests(14_348);
        assert!(
            m.ula.current_frame()[64 * 448 + 96..64 * 448 + 104]
                .iter()
                .all(|&p| p == 0xD7D7D7)
        );
        // t=14335: контеншн 6 -> запись в 14342, выборка 14338 видит старый 0 -> чёрные пиксели
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            bus.write_mem(10, 0x5800, 0x07);
            let w = bus.write_mem(14_335, 0x4000, 0xFF);
            assert_eq!(w, 6);
        }
        m.ula_advance_for_tests(14_348);
        assert!(
            m.ula.current_frame()[64 * 448 + 96..64 * 448 + 104]
                .iter()
                .all(|&p| p == 0)
        );
    }

    #[test]
    fn io_read_wait_vectors_and_ports() {
        let rom = [0u8; 0x4000];
        // нечётный неконтеншн-порт 0x00FF: wait 0, выборка в t+3
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x4000, 0x11);
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(14_335, 0x00FF), (0x11, 0));
        } // sample 14338
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.poke_mem(0x5800, 0x22);
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(14_336, 0x00FF), (0x22, 0));
        } // sample 14339
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(14_339, 0x00FF), (0xFF, 0));
        } // sample 14342 — idle
        // 0x40FF (нечётный, high byte 0x40 — контеншн): wait 12, выборка 14350 -> idle 0xFF
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(14_335, 0x40FF), (0xFF, 12));
        }
        // 0x00FE (чётный, high 0x00): wait = contention_delay(14336) = 5, выборка 14343;
        // клавиш нет, бипер/лента 0 -> 0xBF
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(14_335, 0x00FE), (0xBF, 5));
        }
        // 0x40FE (чётный и контеншн): early delay(14335)=6, late delay(14342)=0 -> wait 6
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(14_335, 0x40FE), (0xBF, 6));
        }
        // клавиатура: порт 0xFEFE выбирает строку 0 (A8=0); нажата Z -> 0x1D
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.set_key(SpectrumKey::Z, true);
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(200, 0xFEFE), (0xBD, 0));
        } // 0x1D | 0xA0
        // Kempston: right+fire -> 0x11, wait 0
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        m.set_kempston(JoystickState {
            right: true,
            fire: true,
            ..Default::default()
        });
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(300, 0x001F), (0x11, 0));
        }
        // бипер (бит 4) читается в бите 6 порта 0xFE
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_write(100, 0x00FE, 0x10), 0);
        }
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(200, 0x00FE), (0xFF, 0));
        } // 0x1F|0xA0|0x40
    }

    #[test]
    fn io_write_contention_and_write_tick() {
        let rom = [0u8; 0x4000];
        // 0x00FE: early delay 0, write_t=14336, поздний delay(14336)=5 -> wait 5
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_write(14_335, 0x00FE, 0x02), 5);
        }
        m.ula_advance_for_tests(14_348);
        // защёлка бордюра на 14336 (rel 0) -> пиксель (line 64, rel 0, x=88) красный
        assert_eq!(m.ula.current_frame()[64 * 448 + 88], 0xD70000);
        // 0x40FE: early delay(14335)=6 -> write_t=14342; поздний delay(14342)=0 -> wait 6
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_write(14_335, 0x40FE, 0x02), 6);
        }
    }

    fn tzx_tone(pulse_len: u16, count: u16) -> Vec<u8> {
        let mut tzx = b"ZXTape!\x1A".to_vec();
        tzx.extend_from_slice(&[1, 20]);
        tzx.push(0x12);
        tzx.extend_from_slice(&pulse_len.to_le_bytes());
        tzx.extend_from_slice(&count.to_le_bytes());
        tzx
    }

    #[test]
    fn ear_bit_uses_tape_level_at_sampled_tick() {
        // TZX 0x12: pulse_len=100, count=4 -> 4 импульса по 100 T.
        let tzx = tzx_tone(100, 4);
        let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
        m.load_tape(&tzx).unwrap();
        assert!(m.has_tape() && !m.tape_playing());
        // На t<14335 wait=0; io_read(t, 0x00FE) снимает значение в sample_t=t+3.
        m.tape_play(); // tstates == 0, первый импульс high [0,100)
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(0, 0x00FE).0 & 0x40, 0x40); // sample 3 -> high
            assert_eq!(bus.io_read(97, 0x00FE).0 & 0x40, 0x00); // sample 100 -> low
            assert_eq!(bus.io_read(197, 0x00FE).0 & 0x40, 0x40); // sample 200 -> high
            assert_eq!(bus.io_read(397, 0x00FE).0 & 0x40, 0x00); // sample 400 -> конец, low
        }
        assert!(!m.tape_playing());
    }

    #[test]
    fn load_tape_error_is_atomic_and_reset_rewinds_pause() {
        // 1000 импульсов по 100 T = 100_000 T > одного кадра.
        let tzx = tzx_tone(100, 1000);
        let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
        m.load_tape(&tzx).unwrap();
        m.tape_play();
        m.run_frame();
        assert!(m.tape_playing());

        let err = m.load_tape(&[0x01]).unwrap_err();
        assert_eq!(err, Error::Tape(crate::TapeError::Truncated { offset: 1 }));
        assert!(err.to_string().contains('1'));
        assert!(std::error::Error::source(&err).is_some());
        assert!(m.has_tape());
        assert!(m.tape_playing());

        m.reset();
        assert!(m.has_tape());
        assert!(!m.tape_playing());
        assert_eq!(m.tstates(), 0);
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(0, 0x00FE).0 & 0x40, 0x00);
        }
        // Лента перемотана: после play первый импульс снова high в выборке t=3.
        m.tape_play();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_read(0, 0x00FE).0 & 0x40, 0x40);
        }
    }

    #[test]
    fn transport_methods_without_tape_are_noops() {
        let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
        assert!(!m.has_tape());
        m.tape_play();
        m.tape_stop();
        m.tape_rewind();
        assert!(!m.has_tape());
        assert!(!m.tape_playing());
    }

    #[test]
    fn tape_stop_and_rewind_drive_transport() {
        let tzx = tzx_tone(100, 1000);
        let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
        m.load_tape(&tzx).unwrap();
        m.tape_play();
        m.step_instruction();
        assert!(m.tape_playing());
        m.tape_stop();
        assert!(!m.tape_playing());
        m.tape_play();
        assert!(m.tape_playing());
        m.tape_rewind();
        assert!(!m.tape_playing());
        assert!(m.has_tape());
    }
}
