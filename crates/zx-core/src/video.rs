// Временно: функции модуля используются только тестами до подключения ULA
// (задачи 4–6). Убрать после подключения.
#![allow(dead_code)]

/// Ширина кадра ZX Spectrum 48K в пикселях (включая бордюр).
pub const SCREEN_WIDTH: usize = 448;
/// Высота кадра ZX Spectrum 48K в пикселях (включая бордюр).
pub const SCREEN_HEIGHT: usize = 312;
/// Число пикселей в одном кадре.
pub const FRAME_PIXELS: usize = SCREEN_WIDTH * SCREEN_HEIGHT; // 139_776

/// Палитра 48K в формате `0x00RRGGBB`.
///
/// Индексы 0..7 — обычные цвета, 8..15 — яркие (bright).
/// Порядок цветов соответствует атрибутам: black, blue, red, magenta,
/// green, cyan, yellow, white.
pub const PALETTE: [u32; 16] = [
    0x000000, 0x0000D7, 0xD70000, 0xD700D7, 0x00D700, 0x00D7D7, 0xD7D700, 0xD7D7D7, 0x000000,
    0x0000FF, 0xFF0000, 0xFF00FF, 0x00FF00, 0x00FFFF, 0xFFFF00, 0xFFFFFF,
];

/// Адрес байта растрового экрана для строки пикселей `y` (0..=191) и столбца
/// знакоместа `col` (0..=31).
pub fn bitmap_address(y: u8, col: u8) -> u16 {
    0x4000
        | (((y & 0xC0) as u16) << 5)
        | (((y & 0x07) as u16) << 8)
        | (((y & 0x38) as u16) << 2)
        | (col as u16 & 0x1F)
}

/// Адрес байта атрибутов для строки пикселей `y` (0..=191) и столбца
/// знакоместа `col` (0..=31).
pub fn attribute_address(y: u8, col: u8) -> u16 {
    0x5800 + ((y >> 3) as u16) * 32 + (col as u16 & 0x1F)
}

/// Декодирует байт атрибутов в индексы палитры `(ink, paper)` (0..=15).
///
/// Учитывает бит яркости, а при `flash_on` и установленном бите flash (7)
/// меняет местами ink и paper.
pub fn decode_attribute(attr: u8, flash_on: bool) -> (u8, u8) {
    let bright = (attr & 0x40) >> 3;
    let ink = (attr & 7) | bright;
    let paper = ((attr >> 3) & 7) | bright;
    if flash_on && (attr & 0x80) != 0 {
        (paper, ink)
    } else {
        (ink, paper)
    }
}

/// Возвращает цвет пикселя `pixel_in_cell` (0..=7, слева направо) из байта
/// растрового экрана `bitmap` с атрибутом `attr` в формате `0x00RRGGBB`.
pub fn pixel_color(bitmap: u8, attr: u8, pixel_in_cell: u8, flash_on: bool) -> u32 {
    let bit = 7 - (pixel_in_cell & 7);
    let (ink, paper) = decode_attribute(attr, flash_on);
    let index = if bitmap & (1 << bit) != 0 { ink } else { paper };
    PALETTE[index as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            (SCREEN_WIDTH, SCREEN_HEIGHT, FRAME_PIXELS),
            (448, 312, 139_776)
        );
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
        assert_eq!(decode_attribute(0x82, true), (0, 2)); // flash swaps ink/paper
        assert_eq!(decode_attribute(0x02, true), (2, 0)); // flash bit clear — не swap
        assert_eq!(pixel_color(0xFF, 0x07, 0, false), 0xD7D7D7); // ink bit -> white
        assert_eq!(pixel_color(0x00, 0x07, 0, false), 0x000000); // paper bit -> black
        assert_eq!(pixel_color(0b1000_0000, 0x47, 0, false), 0xFFFFFF); // bright ink 7
        assert_eq!(pixel_color(0xFF, 0xC7, 0, true), 0x000000); // flash: ink7->paper(black)
        assert_eq!(pixel_color(0x00, 0xC7, 0, true), 0xFFFFFF); // flash: paper->ink(white)
        assert_eq!(pixel_color(0x01, 0x02, 7, false), 0xD70000); // последний пиксель — бит 0
    }

    #[test]
    fn pixel_bits_left_to_right() {
        // 0xA5 = 1010_0101: ink 0 (чёрный), paper 7 (белый), без яркости.
        let expected = [
            0x000000, 0xD7D7D7, 0x000000, 0xD7D7D7, 0xD7D7D7, 0x000000, 0xD7D7D7, 0x000000,
        ];
        for (pixel, &color) in expected.iter().enumerate() {
            assert_eq!(pixel_color(0xA5, 0x38, pixel as u8, false), color);
        }
    }
}
