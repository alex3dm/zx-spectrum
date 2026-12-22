use crate::audio::Audio;
use crate::bus::Bus;
use crate::cpu::Cpu;
use crate::input::{JoystickState, Keyboard, SpectrumKey, is_kempston_port};
use crate::memory::{Memory, ROM_SIZE};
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
        }
    }
}

impl std::error::Error for Error {}

/// Машина ZX Spectrum 48K: процессор, ULA, память, звук и устройства ввода.
pub struct Machine {
    cpu: Cpu,
    ula: Ula,
    audio: Audio,
    memory: Memory,
    keyboard: Keyboard,
    kempston: JoystickState,
    ear_level: bool,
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
            ear_level: false,
            sample_rate: config.sample_rate,
        })
    }

    /// Сбрасывает процессор, ULA и звук; ОЗУ, клавиатура, джойстик и уровень
    /// ленты сохраняются.
    pub fn reset(&mut self) {
        self.cpu = Cpu::new();
        self.ula = Ula::new();
        self.audio = Audio::new(self.sample_rate);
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
            ear_level,
            ..
        } = self;
        let mut bus = MachineBus {
            ula,
            memory,
            audio,
            keyboard: &*keyboard,
            kempston: *kempston,
            ear_level: *ear_level,
        };
        cpu.step(&mut bus);
        ula.advance_to(cpu.tstates, memory, audio);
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
    ear_level: bool,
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
        let value = if port.is_multiple_of(2) {
            0xA0 | self.keyboard.read((port >> 8) as u8)
                | if self.ear_level || self.ula.beeper_high() {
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
            ear_level: self.ear_level,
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
            m.ula.current_frame()[64 * 448 + 8..64 * 448 + 16]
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
            m.ula.current_frame()[64 * 448 + 8..64 * 448 + 16]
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
        // защёлка бордюра на 14336 (rel 0) -> пиксель (line 64, rel 0, x=0) красный
        assert_eq!(m.ula.current_frame()[64 * 448], 0xD70000);
        // 0x40FE: early delay(14335)=6 -> write_t=14342; поздний delay(14342)=0 -> wait 6
        let mut m = Machine::new(&rom, Config::default()).unwrap();
        {
            let mut bus = m.bus();
            assert_eq!(bus.io_write(14_335, 0x40FE, 0x02), 6);
        }
    }
}
