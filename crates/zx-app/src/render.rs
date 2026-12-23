/// Ширина кадра ZX Spectrum в пикселях.
pub const FRAME_WIDTH: usize = 448;
/// Высота кадра ZX Spectrum в пикселях.
pub const FRAME_HEIGHT: usize = 312;
/// Число пикселей в кадре.
pub const FRAME_PIXELS: usize = FRAME_WIDTH * FRAME_HEIGHT;

/// Ошибка масштабирования кадра.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleError {
    /// Нулевой размер окна.
    ZeroSize,
    /// Неверная длина исходного кадра.
    BadSourceLength {
        /// Фактическая длина среза.
        got: usize,
    },
    /// Неверная длина буфера назначения.
    BadTargetLength {
        /// Ожидаемая длина буфера.
        expected: usize,
        /// Фактическая длина буфера.
        got: usize,
    },
}

impl std::fmt::Display for ScaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroSize => write!(f, "нулевой размер окна"),
            Self::BadSourceLength { got } => {
                write!(
                    f,
                    "некорректная длина исходного кадра: ожидается {FRAME_PIXELS}, получено {got}"
                )
            }
            Self::BadTargetLength { expected, got } => {
                write!(
                    f,
                    "некорректная длина буфера назначения: ожидается {expected}, получено {got}"
                )
            }
        }
    }
}

impl std::error::Error for ScaleError {}

/// Возвращает ближайший допустимый размер окна `448×312 × k`, если текущий
/// размер не является точным целым увеличением кадра.
///
/// Нужен для удержания пропорций окна в оконном режиме: при перетаскивании
/// границ окно подтягивается к ближайшему целому масштабу, поэтому бордюр
/// всегда заполняет окно без чёрных полей. `None` означает, что размер уже
/// корректен (либо равен нулю и трогать его не нужно).
pub fn proportional_window_size(width: u32, height: u32, min_scale: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let fw = FRAME_WIDTH as u64;
    let fh = FRAME_HEIGHT as u64;
    let den = 2 * fw * fh;
    let num = u64::from(width) * fh + u64::from(height) * fw;
    let scale = u32::try_from((num + den / 2) / den)
        .unwrap_or(u32::MAX)
        .max(min_scale.max(1));
    let target_w = (FRAME_WIDTH as u64 * u64::from(scale)).min(u64::from(u32::MAX)) as u32;
    let target_h = (FRAME_HEIGHT as u64 * u64::from(scale)).min(u64::from(u32::MAX)) as u32;
    if (u64::from(width), u64::from(height)) == (u64::from(target_w), u64::from(target_h)) {
        None
    } else {
        Some((target_w, target_h))
    }
}

/// Рисует кадр 448×312 из `src` в буфер `dst` размера `width`×`height`
/// целочисленным nearest-neighbor масштабом с центрированием и чёрным фоном.
pub fn scale_frame(
    src: &[u32],
    dst: &mut [u32],
    width: usize,
    height: usize,
) -> Result<(), ScaleError> {
    if width == 0 || height == 0 {
        return Err(ScaleError::ZeroSize);
    }
    if src.len() != FRAME_PIXELS {
        return Err(ScaleError::BadSourceLength { got: src.len() });
    }
    let expected = width
        .checked_mul(height)
        .ok_or(ScaleError::BadTargetLength {
            expected: usize::MAX,
            got: dst.len(),
        })?;
    if dst.len() != expected {
        return Err(ScaleError::BadTargetLength {
            expected,
            got: dst.len(),
        });
    }

    let scale = (width / FRAME_WIDTH).min(height / FRAME_HEIGHT).max(1);
    let scaled_width = FRAME_WIDTH * scale;
    let scaled_height = FRAME_HEIGHT * scale;
    let ox = width.saturating_sub(scaled_width) / 2;
    let oy = height.saturating_sub(scaled_height) / 2;

    // При полном покрытии кадра весь буфер всё равно перезаписывается ниже,
    // поэтому фон можно не очищать (типичный случай Retina 4x/896x624 без полей).
    let covers_target = ox == 0 && oy == 0 && scaled_width >= width && scaled_height >= height;
    if !covers_target {
        dst.fill(0);
    }

    // Горизонтальные спаны одинаковы для всех строк: считаем их один раз,
    // чтобы в цикле заполнять каждую строку срезами через fill().
    let mut spans = [(0usize, 0usize); FRAME_WIDTH];
    let mut span_count = 0;
    for (sx, span) in spans.iter_mut().enumerate() {
        let dx_start = ox + sx * scale;
        if dx_start >= width {
            break;
        }
        let dx_end = dx_start.saturating_add(scale).min(width);
        *span = (dx_start, dx_end);
        span_count += 1;
    }

    for sy in 0..FRAME_HEIGHT {
        let dy_start = oy + sy * scale;
        if dy_start >= height {
            break;
        }
        let dy_end = dy_start.saturating_add(scale).min(height);
        let src_row = &src[sy * FRAME_WIDTH..(sy + 1) * FRAME_WIDTH];
        for dy in dy_start..dy_end {
            let row = dy * width;
            let dst_row = &mut dst[row..row + width];
            for (sx, &(dx_start, dx_end)) in spans[..span_count].iter().enumerate() {
                dst_row[dx_start..dx_end].fill(src_row[sx]);
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src_pattern() -> Vec<u32> {
        (0..FRAME_PIXELS).map(|i| i as u32).collect()
    }

    fn dst_index(x: usize, y: usize, width: usize) -> usize {
        y * width + x
    }

    #[test]
    fn identity_scale_frame() {
        assert_eq!(FRAME_WIDTH, 448);
        assert_eq!(FRAME_HEIGHT, 312);
        assert_eq!(FRAME_PIXELS, 139_776);

        let src = src_pattern();
        let mut dst = vec![0xFFFF_FFFF; FRAME_PIXELS];

        assert_eq!(
            scale_frame(&src, &mut dst, FRAME_WIDTH, FRAME_HEIGHT),
            Ok(())
        );
        assert_eq!(dst, src);
    }

    #[test]
    fn double_scale_and_letterbox_even_odd_sizes() {
        let src = src_pattern();
        let last = src[FRAME_PIXELS - 1];

        // 896x624: ровно 2x, без полей.
        let mut dst = vec![0xFFFF_FFFF; 896 * 624];
        assert_eq!(scale_frame(&src, &mut dst, 896, 624), Ok(()));
        assert_eq!(dst[dst_index(0, 0, 896)], src[0]);
        assert_eq!(dst[dst_index(1, 1, 896)], src[0]);
        assert_eq!(dst[dst_index(2, 0, 896)], src[1]);
        assert_eq!(dst[dst_index(895, 623, 896)], last);

        // 1000x700: scale 2, поля ox=52, oy=38.
        let mut dst = vec![0xFFFF_FFFF; 1000 * 700];
        assert_eq!(scale_frame(&src, &mut dst, 1000, 700), Ok(()));
        assert_eq!(dst[dst_index(52, 38, 1000)], src[0]);
        assert_eq!(dst[dst_index(51, 37, 1000)], 0);
        assert_eq!(dst[dst_index(52 + 895, 38 + 623, 1000)], last);
        assert_eq!(dst[dst_index(52 + 896, 38, 1000)], 0);
        assert_eq!(dst[dst_index(52, 38 + 624, 1000)], 0);

        // 1366x768: scale 2, поля ox=235, oy=72.
        let mut dst = vec![0xFFFF_FFFF; 1366 * 768];
        assert_eq!(scale_frame(&src, &mut dst, 1366, 768), Ok(()));
        assert_eq!(dst[dst_index(235, 72, 1366)], src[0]);
        assert_eq!(dst[dst_index(234, 71, 1366)], 0);
        assert_eq!(dst[dst_index(235 + 895, 72 + 623, 1366)], last);
        assert_eq!(dst[dst_index(235 + 896, 72, 1366)], 0);
    }

    #[test]
    fn full_cover_overwrites_entire_buffer_without_clear() {
        let src = src_pattern();
        let (width, height) = (FRAME_WIDTH * 4, FRAME_HEIGHT * 4);
        let mut dst = vec![0xFFFF_FFFF; width * height];
        assert_eq!(scale_frame(&src, &mut dst, width, height), Ok(()));
        for sy in 0..FRAME_HEIGHT {
            for dy in sy * 4..(sy + 1) * 4 {
                let row = &dst[dy * width..(dy + 1) * width];
                for (sx, chunk) in row.as_chunks::<4>().0.iter().enumerate() {
                    let expected = src[sy * FRAME_WIDTH + sx];
                    assert!(
                        chunk.iter().all(|&pixel| pixel == expected),
                        "sy={sy} dy={dy} sx={sx}"
                    );
                }
            }
        }
    }

    #[test]
    fn letterbox_still_clears_borders() {
        let src = src_pattern();
        let (width, height) = (900, 626);
        let mut dst = vec![0xFFFF_FFFF; width * height];
        assert_eq!(scale_frame(&src, &mut dst, width, height), Ok(()));
        // scale=2, поля ox=2, oy=1: верхняя строка и боковые поля чёрные.
        assert!(dst[..width].iter().all(|&pixel| pixel == 0));
        for y in 1..1 + FRAME_HEIGHT * 2 {
            assert!(dst[y * width..y * width + 2].iter().all(|&p| p == 0));
            assert!(
                dst[y * width + 2 + FRAME_WIDTH * 2..(y + 1) * width]
                    .iter()
                    .all(|&p| p == 0)
            );
        }
        assert!(
            dst[height * width - width..]
                .iter()
                .all(|&pixel| pixel == 0)
        );
        assert_eq!(dst[dst_index(2, 1, width)], src[0]);
        assert_eq!(
            dst[dst_index(2 + FRAME_WIDTH * 2 - 1, 1 + FRAME_HEIGHT * 2 - 1, width)],
            src[FRAME_PIXELS - 1]
        );
    }

    #[test]
    fn tiny_window_crops_without_panic() {
        let src = src_pattern();
        let (width, height) = (300, 200);
        let mut dst = vec![0xFFFF_FFFF; width * height];

        assert_eq!(scale_frame(&src, &mut dst, width, height), Ok(()));
        for y in 0..height {
            for x in 0..width {
                assert_eq!(
                    dst[dst_index(x, y, width)],
                    src[dst_index(x, y, FRAME_WIDTH)]
                );
            }
        }

        // Совсем маленькое окно: виден только левый верхний пиксель.
        let mut tiny = vec![0xFFFF_FFFF; 1];
        assert_eq!(scale_frame(&src, &mut tiny, 1, 1), Ok(()));
        assert_eq!(tiny, vec![src[0]]);
    }

    #[test]
    fn errors_on_zero_or_wrong_lengths() {
        let src = src_pattern();
        let mut dst = vec![0; FRAME_PIXELS];
        let empty_src: [u32; 0] = [];
        let mut empty_dst: [u32; 0] = [];

        // Нулевой размер проверяется раньше длин (даже при пустых срезах).
        assert_eq!(
            scale_frame(&empty_src, &mut empty_dst, 0, 0x100),
            Err(ScaleError::ZeroSize)
        );
        assert_eq!(
            scale_frame(&empty_src, &mut empty_dst, 448, 0),
            Err(ScaleError::ZeroSize)
        );
        assert_eq!(
            scale_frame(&empty_src, &mut empty_dst, 0, 0),
            Err(ScaleError::ZeroSize)
        );

        // Неверная длина источника.
        assert_eq!(
            scale_frame(
                &src[..FRAME_PIXELS - 1],
                &mut dst,
                FRAME_WIDTH,
                FRAME_HEIGHT
            ),
            Err(ScaleError::BadSourceLength {
                got: FRAME_PIXELS - 1
            })
        );
        assert_eq!(
            scale_frame(&src[..100], &mut dst, FRAME_WIDTH, FRAME_HEIGHT),
            Err(ScaleError::BadSourceLength { got: 100 })
        );

        // Неверная длина буфера назначения.
        let mut small_dst = vec![0u32; 100];
        assert_eq!(
            scale_frame(&src, &mut small_dst, 896, 624),
            Err(ScaleError::BadTargetLength {
                expected: 896 * 624,
                got: 100
            })
        );
        assert_eq!(
            scale_frame(&src, &mut small_dst, 300, 200),
            Err(ScaleError::BadTargetLength {
                expected: 300 * 200,
                got: 100
            })
        );

        // Переполнение width * height.
        assert_eq!(
            scale_frame(&src, &mut empty_dst, usize::MAX, 2),
            Err(ScaleError::BadTargetLength {
                expected: usize::MAX,
                got: 0
            })
        );

        assert_eq!(ScaleError::ZeroSize.to_string(), "нулевой размер окна");
        assert!(
            ScaleError::BadSourceLength { got: 7 }
                .to_string()
                .contains("139776")
        );
        assert!(
            ScaleError::BadTargetLength {
                expected: 10,
                got: 3
            }
            .to_string()
            .contains("ожидается 10, получено 3")
        );

        // Цвет 0x00RRGGBB переносится без изменений.
        let solid = vec![0xD7D7D7; FRAME_PIXELS];
        let mut out = vec![0u32; FRAME_PIXELS];
        assert_eq!(
            scale_frame(&solid, &mut out, FRAME_WIDTH, FRAME_HEIGHT),
            Ok(())
        );
        assert!(out.iter().all(|&pixel| pixel == 0xD7D7D7));
    }

    #[test]
    fn proportional_window_size_accepts_and_snaps() {
        // Точные целые масштабы кадра 448×312.
        assert_eq!(proportional_window_size(448, 312, 1), None);
        assert_eq!(proportional_window_size(896, 624, 1), None);
        assert_eq!(proportional_window_size(1344, 936, 2), None);
        assert_eq!(proportional_window_size(1792, 1248, 2), None);

        // Непропорциональные/нецелые размеры подтягиваются к ближайшему масштабу.
        assert_eq!(proportional_window_size(901, 712, 1), Some((896, 624)));
        assert_eq!(proportional_window_size(1802, 1424, 2), Some((1792, 1248)));
        assert_eq!(proportional_window_size(1000, 700, 1), Some((896, 624)));
        assert_eq!(proportional_window_size(1366, 768, 1), Some((1344, 936)));
        assert_eq!(proportional_window_size(448, 936, 1), Some((896, 624)));

        // Минимальный масштаб не даёт уйти ниже допустимого размера окна.
        assert_eq!(proportional_window_size(448, 312, 2), Some((896, 624)));
        assert_eq!(proportional_window_size(1, 1, 1), Some((448, 312)));

        // Нулевой размер (свёрнутое окно) не трогаем.
        assert_eq!(proportional_window_size(0, 312, 1), None);
        assert_eq!(proportional_window_size(448, 0, 1), None);
        assert_eq!(proportional_window_size(0, 0, 1), None);
    }
}
