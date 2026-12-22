// Временно: функции модуля используются только тестами до подключения ULA
// (задачи 5–7). Убрать после подключения.
#![allow(dead_code)]

use crate::memory::Memory;
use crate::video::{attribute_address, bitmap_address};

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
/// Задержка контеншена по позиции внутри 8-тактового цикла окна.
pub const CONTENTION_PATTERN: [u32; 8] = [6, 5, 4, 3, 2, 1, 0, 0];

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{Memory, ROM_SIZE};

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
}
