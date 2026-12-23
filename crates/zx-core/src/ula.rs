use crate::audio::Audio;
use crate::memory::Memory;
use crate::video::{
    FRAME_PIXELS, PALETTE, SCREEN_WIDTH, attribute_address, bitmap_address, pixel_color,
};

/// Длительность одной строки развёртки в тактах.
pub const TSTATES_PER_LINE: u64 = 224;
/// Число строк в одном кадре.
pub const LINES_PER_FRAME: u64 = 312;
/// Число тактов в одном кадре (312 × 224).
pub const TSTATES_PER_FRAME: u64 = 69_888;
/// Номер первой отображаемой строки кадра.
pub const FIRST_DISPLAY_LINE: u64 = 64;
/// Число отображаемых строк экрана.
pub const DISPLAY_LINES: u64 = 192;
/// Первый такт кадра, в котором начинается окно контеншена.
pub const FIRST_CONTENTION_TSTATE: u64 = 14_335;
/// Длительность активного сигнала INT в тактах.
pub const INT_LENGTH: u64 = 32;
/// Сдвиг строки при выводе в кадр 448×312: экран 256 px центрируется,
/// по 96 px бордюра слева и справа.
pub const HORIZONTAL_OFFSET_TSTATES: u64 = 44;
/// Задержка контеншена по позиции внутри 8-тактового цикла окна.
pub const CONTENTION_PATTERN: [u32; 8] = [6, 5, 4, 3, 2, 1, 0, 0];

/// Горизонтальная позиция (в пикселях кадра) для такта строки `rel`.
pub fn display_x(rel: u64) -> usize {
    2 * ((rel + HORIZONTAL_OFFSET_TSTATES) % TSTATES_PER_LINE) as usize
}

/// Позиция такта `t` внутри кадра.
pub fn frame_tstate(t: u64) -> u64 {
    t % TSTATES_PER_FRAME
}

/// Номер строки кадра для такта `t`.
pub fn line_of(t: u64) -> u64 {
    frame_tstate(t) / TSTATES_PER_LINE
}

/// Позиция такта `t` внутри его строки.
pub fn line_tstate(t: u64) -> u64 {
    frame_tstate(t) % TSTATES_PER_LINE
}

/// Задержка контеншена памяти для такта `t` в тактах (0 вне окна экрана).
pub fn contention_delay(t: u64) -> u32 {
    let ft = frame_tstate(t);
    if ft < FIRST_CONTENTION_TSTATE {
        return 0;
    }
    let off = ft - FIRST_CONTENTION_TSTATE;
    if off / TSTATES_PER_LINE >= DISPLAY_LINES {
        return 0;
    }
    let pos = off % TSTATES_PER_LINE;
    if pos >= 128 {
        return 0;
    }
    CONTENTION_PATTERN[(pos % 8) as usize]
}

/// Активен ли сигнал INT в такте `t`.
pub fn int_active(t: u64) -> bool {
    frame_tstate(t) < INT_LENGTH
}

/// Байт, который ULA выставляет на шину данных в такте `t` (floating bus).
///
/// Во время активной части строки экрана возвращает байт, читаемый ULA из
/// памяти (растр или атрибуты), в остальное время — `0xFF`.
pub fn floating_bus_byte(t: u64, memory: &Memory) -> u8 {
    let line = line_of(t);
    let rel = line_tstate(t);
    if !(FIRST_DISPLAY_LINE..FIRST_DISPLAY_LINE + DISPLAY_LINES).contains(&line) || rel >= 128 {
        return 0xFF;
    }
    let y = (line - FIRST_DISPLAY_LINE) as u8;
    let g = (rel / 8) as u8;
    match rel % 8 {
        2 => memory.read(bitmap_address(y, 2 * g)),
        3 => memory.read(attribute_address(y, 2 * g)),
        4 => memory.read(bitmap_address(y, 2 * g + 1)),
        5 => memory.read(attribute_address(y, 2 * g + 1)),
        _ => 0xFF,
    }
}

/// Состояние ULA: время, бордюр, кадровые буферы и бипер.
pub struct Ula {
    time: u64,
    frame_pos: u64,
    line: u64,
    rel: u64,
    border_pending: u8,
    border_latched: u8,
    last_port_fe: u8,
    beeper_high: bool,
    frame_current: Vec<u32>,
    frame_completed: Vec<u32>,
    completed_frames: u64,
    bitmap_latch: [u8; 2],
    attr_latch: [u8; 2],
}

impl Ula {
    /// Создаёт ULA в начале кадра с чёрным бордюром и пустыми буферами.
    pub fn new() -> Self {
        Self {
            time: 0,
            frame_pos: 0,
            line: 0,
            rel: 0,
            border_pending: 0,
            border_latched: 0,
            last_port_fe: 0,
            beeper_high: false,
            frame_current: vec![0u32; FRAME_PIXELS],
            frame_completed: vec![0u32; FRAME_PIXELS],
            completed_frames: 0,
            bitmap_latch: [0; 2],
            attr_latch: [0; 2],
        }
    }

    /// Создаёт ULA в начале кадра с заданным бордюром (младшие 3 бита)
    /// и пустыми буферами.
    pub(crate) fn with_border(border: u8) -> Self {
        let mut ula = Self::new();
        let border = border & 0x07;
        ula.border_pending = border;
        ula.border_latched = border;
        ula
    }

    /// Текущее время ULA в T-тактах.
    #[cfg(test)]
    pub fn time(&self) -> u64 {
        self.time
    }

    /// Число завершённых кадров.
    pub fn completed_frames(&self) -> u64 {
        self.completed_frames
    }

    /// Последний завершённый кадр (448×312 пикселей в формате `0x00RRGGBB`).
    pub fn framebuffer(&self) -> &[u32] {
        &self.frame_completed
    }

    /// Текущий (ещё не завершённый) кадр — для юнит-тестов.
    #[cfg(test)]
    pub fn current_frame(&self) -> &[u32] {
        &self.frame_current
    }

    /// Защёлкнутый цвет бордюра (0..=7) — для юнит-тестов.
    #[cfg(test)]
    pub fn border_color(&self) -> u8 {
        self.border_latched
    }

    /// Уровень бипера на последнем записанном такте порта 0xFE.
    pub fn beeper_high(&self) -> bool {
        self.beeper_high
    }

    /// Продвигает ULA до такта `t`, попутно рисуя кадр и тикая звук.
    ///
    /// В строках экрана читает растровые байты и атрибуты из `memory` по
    /// расписанию выборки, а в активном окне выводит пиксели из защёлок;
    /// вне окна рисует защёлкнутый цвет бордюра.
    pub fn advance_to(&mut self, t: u64, memory: &Memory, audio: &mut Audio) {
        while self.time < t {
            if self.rel.is_multiple_of(4) {
                self.border_latched = self.border_pending;
            }
            let on_display_line =
                (FIRST_DISPLAY_LINE..FIRST_DISPLAY_LINE + DISPLAY_LINES).contains(&self.line);
            if on_display_line && self.rel < 128 {
                let y = (self.line - FIRST_DISPLAY_LINE) as u8;
                let g = (self.rel / 8) as u8;
                match self.rel % 8 {
                    2 => self.bitmap_latch[0] = memory.read(bitmap_address(y, 2 * g)),
                    3 => self.attr_latch[0] = memory.read(attribute_address(y, 2 * g)),
                    4 => self.bitmap_latch[1] = memory.read(bitmap_address(y, 2 * g + 1)),
                    5 => self.attr_latch[1] = memory.read(attribute_address(y, 2 * g + 1)),
                    _ => {}
                }
            }
            let x = display_x(self.rel);
            if on_display_line && (4..132).contains(&self.rel) {
                let c = (self.rel - 4) / 4;
                let slot = (c & 1) as usize;
                let phase = ((self.rel - 4) % 4) as u8;
                let flash_on = ((self.completed_frames >> 4) & 1) == 1;
                let pixel = self.line as usize * SCREEN_WIDTH + x;
                self.frame_current[pixel] = pixel_color(
                    self.bitmap_latch[slot],
                    self.attr_latch[slot],
                    phase * 2,
                    flash_on,
                );
                self.frame_current[pixel + 1] = pixel_color(
                    self.bitmap_latch[slot],
                    self.attr_latch[slot],
                    phase * 2 + 1,
                    flash_on,
                );
            } else {
                let color = PALETTE[self.border_latched as usize];
                let base = self.line as usize * SCREEN_WIDTH + x;
                self.frame_current[base] = color;
                self.frame_current[base + 1] = color;
            }
            audio.tick(self.beeper_high);
            self.time += 1;
            self.frame_pos += 1;
            self.rel += 1;
            if self.rel == TSTATES_PER_LINE {
                self.rel = 0;
                self.line += 1;
            }
            if self.line == LINES_PER_FRAME {
                self.line = 0;
                self.frame_pos = 0;
                core::mem::swap(&mut self.frame_current, &mut self.frame_completed);
                self.frame_current.fill(0);
                self.completed_frames += 1;
            }
        }
    }

    /// Запись в порт 0xFE: сначала продвигает ULA до такта `t`, затем
    /// фиксирует значение порта (бордюр — биты 0..=2, бипер — бит 4).
    pub fn port_write(&mut self, t: u64, val: u8, memory: &Memory, audio: &mut Audio) {
        self.advance_to(t, memory, audio);
        self.last_port_fe = val;
        self.border_pending = val & 0x07;
        self.beeper_high = val & 0x10 != 0;
    }
}

impl Default for Ula {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Audio;
    use crate::memory::{Memory, ROM_SIZE};
    use crate::video::FRAME_PIXELS;

    #[test]
    fn contention_pattern_and_windows() {
        assert_eq!(contention_delay(0), 0);
        assert_eq!(contention_delay(14_334), 0);
        let expected = [
            (14_335u64, 6u32),
            (14_336, 5),
            (14_337, 4),
            (14_338, 3),
            (14_339, 2),
            (14_340, 1),
            (14_341, 0),
            (14_342, 0),
            (14_343, 6),
        ];
        for (t, d) in expected {
            assert_eq!(contention_delay(t), d, "t={t}");
        }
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
        assert!(int_active(0));
        assert!(int_active(31));
        assert!(!int_active(32));
        assert!(int_active(69_888));
        assert!(int_active(69_919));
        assert!(!int_active(69_920));
        assert_eq!((line_of(0), line_tstate(0)), (0, 0));
        assert_eq!((line_of(14_336), line_tstate(14_336)), (64, 0));
        assert_eq!((line_of(69_887), line_tstate(69_887)), (311, 223));
        assert_eq!(frame_tstate(69_889), 1);
    }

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
        assert!(row[88..104].iter().all(|&p| p == 0x000000)); // тики 0..7 — старый цвет (x 88..103)
        assert!(row[104..112].iter().all(|&p| p == 0xD70000)); // тики 8..11 — красный (x 104..111)
        // запись ровно в границу 4 T: действует с этого же такта
        let mut ula = Ula::new();
        let mut audio = Audio::new(44_100);
        ula.port_write(8, 0x04, &mem, &mut audio);
        ula.advance_to(12, &mem, &mut audio);
        let row = &ula.current_frame()[0..448];
        assert!(row[88..104].iter().all(|&p| p == 0));
        assert!(row[104..112].iter().all(|&p| p == 0x00D700));
        assert_eq!(ula.border_color(), 4);
        // запись в такт 4 (граница): порт-запись сначала продвигает ULA до t -> тик 4 ещё не нарисован
        let mut ula = Ula::new();
        let mut audio = Audio::new(44_100);
        ula.port_write(4, 0x01, &mem, &mut audio);
        ula.advance_to(8, &mem, &mut audio);
        assert!(ula.current_frame()[88..96].iter().all(|&p| p == 0)); // тики 0..3 — чёрные (x 88..95)
        assert!(ula.current_frame()[96..104].iter().all(|&p| p == 0x0000D7)); // тики 4..7 — синие (x 96..103)
    }

    #[test]
    fn beeper_drives_audio_on_every_tick() {
        let mem = Memory::new(&[0u8; ROM_SIZE]);
        let mut audio = Audio::new(44_100);
        let mut ula = Ula::new();
        ula.port_write(0, 0x10, &mem, &mut audio); // beeper high с такта 0
        assert!(ula.beeper_high());
        ula.advance_to(158, &mem, &mut audio);
        let mut out = Vec::new();
        audio.take(&mut out);
        assert_eq!(out.len(), 2);
        assert!((out[0] - 1.0).abs() < 1e-5);
        assert!((out[1] - 0.995).abs() < 1e-5);
        ula.port_write(158, 0x00, &mem, &mut audio); // low начиная с такта 158
        assert!(!ula.beeper_high());
        ula.advance_to(238, &mem, &mut audio);
        let mut out = Vec::new();
        audio.take(&mut out);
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
        ula.port_write(20, 0x02, &mem, &mut audio); // advance_to(20), затем защёлка на 20 -> красный с тика 20
        ula.advance_to(69_888, &mem, &mut audio);
        assert_eq!((ula.time(), ula.completed_frames()), (69_888, 1));
        let fb = ula.framebuffer();
        assert_eq!(fb[88], 0x000000); // пиксель (line 0, rel 0 -> x 88) — ещё чёрный
        assert_eq!(fb[448 + 168], 0xD70000); // line 1, x=168 (тик 20+) — красный
        assert_eq!(fb[311 * 448 + 447], 0xD70000); // последний пиксель кадра
        let mut out = Vec::new();
        audio.take(&mut out);
        assert_eq!(out.len(), 880); // start(880)=69841 <= 69888 < start(881)=69920
        ula.advance_to(2 * 69_888, &mem, &mut audio);
        assert_eq!(ula.completed_frames(), 2);
        assert_eq!(ula.framebuffer()[448 + 88], 0xD70000); // во втором кадре бордюр уже красный с тика 0
    }

    #[test]
    fn floating_bus_fetch_schedule() {
        let mut mem = Memory::new(&[0u8; ROM_SIZE]);
        mem.write(0x4000, 0x11);
        mem.write(0x5800, 0x22);
        mem.write(0x4001, 0x33);
        mem.write(0x5801, 0x44);
        mem.write(0x4002, 0x55);
        mem.write(0x5802, 0x66);
        mem.write(0x4100, 0x77); // bitmap строка 1
        mem.write(0x57E0, 0x88); // bitmap строка 191 (y=191, col=0)
        let cases: &[(u64, u8)] = &[
            (14_336, 0xFF),
            (14_337, 0xFF),
            (14_338, 0x11),
            (14_339, 0x22),
            (14_340, 0x33),
            (14_341, 0x44),
            (14_342, 0xFF),
            (14_343, 0xFF),
            (14_344, 0xFF),
            (14_345, 0xFF),
            (14_346, 0x55),
            (14_347, 0x66),
            (14_464, 0xFF), // конец активной части строки 64 (rel 128) — бордюр
            (14_562, 0x77), // строка 65 (y=1), rel 2 -> bitmap(1,0)=0x4100
            (57_122, 0x88), // строка 255 (y=191), rel 2 -> bitmap(191,0)=0x57E0
            (57_120 + 6, 0xFF),
            (100, 0xFF),
        ];
        for &(t, v) in cases {
            assert_eq!(floating_bus_byte(t, &mem), v, "t={t}");
        }
    }

    #[test]
    fn screen_pixels_come_from_fetches_at_exact_ticks() {
        let mut mem = Memory::new(&[0u8; ROM_SIZE]);
        for c in 0..32u16 {
            mem.write(0x5800 + c, 0x07);
        } // ink white, paper black, normal
        mem.write(0x4000, 0xAA); // 1010_1010
        mem.write(0x4001, 0xCC); // 1100_1100
        let mut audio = Audio::new(44_100);
        let mut ula = Ula::new();
        ula.advance_to(14_340, &mem, &mut audio); // тики < 14340: пиксели экрана ещё не рисовались
        assert!(
            ula.current_frame()[64 * 448 + 96..64 * 448 + 104]
                .iter()
                .all(|&p| p == 0)
        );
        ula.advance_to(14_341, &mem, &mut audio); // тик 14340 = rel 4: первые 2 пикселя ячейки 0
        assert_eq!(
            &ula.current_frame()[64 * 448 + 96..64 * 448 + 98],
            &[0xD7D7D7, 0x000000]
        );
        ula.advance_to(14_344, &mem, &mut audio); // ячейка 0 дорисована (тики 14340..14343, rel 4..7)
        assert_eq!(
            &ula.current_frame()[64 * 448 + 96..64 * 448 + 104],
            &[
                0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000
            ]
        );
        assert!(
            ula.current_frame()[64 * 448 + 104..64 * 448 + 112]
                .iter()
                .all(|&p| p == 0)
        ); // ячейка 1 ещё не выведена
        ula.advance_to(14_348, &mem, &mut audio); // тик 14344 = rel 8: ячейка 1 (0xCC)
        assert_eq!(
            &ula.current_frame()[64 * 448 + 104..64 * 448 + 112],
            &[
                0xD7D7D7, 0xD7D7D7, 0x000000, 0x000000, 0xD7D7D7, 0xD7D7D7, 0x000000, 0x000000
            ]
        );
        // бордюр слева/справа от экрана: rel 0..3 -> x 88..95, rel 132 -> x 352
        assert_eq!(ula.current_frame()[64 * 448 + 88], 0x000000);
        ula.advance_to(14_469, &mem, &mut audio); // тик rel 132 (14468) — правый бордюр
        assert_eq!(ula.current_frame()[64 * 448 + 352], 0x000000);
    }

    #[test]
    fn screen_is_horizontally_centered_with_equal_borders() {
        let mem = Memory::new(&[0u8; ROM_SIZE]);
        let mut audio = Audio::new(44_100);
        let mut ula = Ula::new();
        ula.port_write(0, 0x02, &mem, &mut audio); // красный бордюр
        ula.advance_to(64 * 224 + 224, &mem, &mut audio); // вся первая строка экрана
        let row = &ula.current_frame()[64 * 448..65 * 448];

        assert_eq!(display_x(0), 88);
        assert_eq!(display_x(4), 96);
        assert_eq!(display_x(131), 350);
        assert_eq!(display_x(132), 352);

        // Экран 256 px по центру кадра 448 px: по 96 px бордюра с каждой стороны.
        assert!(row[..96].iter().all(|&p| p == 0xD70000));
        assert!(row[96..352].iter().all(|&p| p == 0x000000));
        assert!(row[352..].iter().all(|&p| p == 0xD70000));
    }

    #[test]
    fn bright_and_flash_attributes() {
        let mut mem = Memory::new(&[0u8; ROM_SIZE]);
        mem.write(0x5800, 0x4A); // bright, ink red(2), paper blue(1)
        mem.write(0x4000, 0xF0); // 1111_0000
        let mut audio = Audio::new(44_100);
        let mut ula = Ula::new();
        ula.advance_to(14_348, &mem, &mut audio); // кадр 0, ячейка 0
        let cell0 = |ula: &Ula| ula.current_frame()[64 * 448 + 96..64 * 448 + 104].to_vec();
        assert_eq!(&cell0(&ula)[0..2], &[0xFF0000, 0xFF0000]); // bright ink red
        assert_eq!(&cell0(&ula)[4..6], &[0x0000FF, 0x0000FF]); // bright paper blue
        // flash: attr 0x82 (flash, ink red 2, paper black 0), bitmap 0xFF -> кадр 0 ink red
        let mut mem = Memory::new(&[0u8; ROM_SIZE]);
        mem.write(0x5800, 0x82);
        mem.write(0x4000, 0xFF);
        let mut ula = Ula::new();
        let mut audio = Audio::new(44_100);
        ula.advance_to(14_348, &mem, &mut audio);
        assert_eq!(ula.current_frame()[64 * 448 + 96], 0xD70000);
        // кадр 16 (flash_on): ink/paper меняются -> пиксель-«1» становится paper (чёрный)
        ula.advance_to(16 * 69_888 + 14_348, &mem, &mut audio);
        assert_eq!(ula.current_frame()[64 * 448 + 96], 0x000000);
        // кадр 32: снова нормально
        ula.advance_to(32 * 69_888 + 14_348, &mem, &mut audio);
        assert_eq!(ula.current_frame()[64 * 448 + 96], 0xD70000);
    }

    #[test]
    fn mid_line_memory_changes_take_effect_at_next_fetch() {
        let mut mem = Memory::new(&[0u8; ROM_SIZE]);
        for c in 0..32u16 {
            mem.write(0x5800 + c, 0x07);
        } // ink white, paper black
        mem.write(0x4001, 0x00);
        mem.write(0x4002, 0x00);
        let mut audio = Audio::new(44_100);
        let mut ula = Ula::new();
        // к тику 14344 уже прошли выборки bitmap1 (rel 4 = тик 14340) и attr1 (rel 5 = тик 14341)
        ula.advance_to(14_344, &mem, &mut audio);
        mem.write(0x4001, 0xFF); // поздно для ячейки 1 текущего кадра
        // ячейка 2: bitmap2 выбирается на rel 10 = тик 14346; меняем до этого тика
        ula.advance_to(14_345, &mem, &mut audio);
        mem.write(0x4002, 0xFF);
        ula.advance_to(14_348, &mem, &mut audio);
        assert!(
            ula.current_frame()[64 * 448 + 104..64 * 448 + 112]
                .iter()
                .all(|&p| p == 0x000000)
        );
        // ячейка 3: bitmap3 (0x4003) выбирается на rel 12 = тик 14348, атрибут (0x5803) — на rel 13 = 14349;
        // меняем оба до этих выборок (до тика 14348), вывод ячейки 3 — тики rel 16..19 (14352..14355)
        mem.write(0x5803, 0x47); // bright ink white (вместо обычного белого 0x07)
        mem.write(0x4003, 0xFF); // все пиксели — ink
        ula.advance_to(14_356, &mem, &mut audio); // ячейка 2 выведена в тиках 14348..14351 (x 24..31)
        assert!(
            ula.current_frame()[64 * 448 + 112..64 * 448 + 120]
                .iter()
                .all(|&p| p == 0xD7D7D7)
        );
        assert!(
            ula.current_frame()[64 * 448 + 120..64 * 448 + 128]
                .iter()
                .all(|&p| p == 0xFFFFFF)
        );
    }
}
