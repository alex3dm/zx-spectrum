// Временно: функции модуля используются только тестами до подключения ULA
// (задача 5). Убрать после подключения.
#![allow(dead_code)]

/// Тактовая частота процессора Z80 в ZX Spectrum 48K (Гц).
pub const CPU_CLOCK_HZ: u64 = 3_500_000;
/// Коэффициент сглаживания DC-блокера.
pub const DC_BLOCK_R: f32 = 0.995;

/// Номер T-такта, с которого начинается сэмпл `n` при частоте дискретизации
/// `sample_rate`: `floor(n * CPU_CLOCK_HZ / sample_rate)`.
pub fn sample_start(n: u64, sample_rate: u32) -> u64 {
    ((n as u128 * CPU_CLOCK_HZ as u128) / sample_rate as u128) as u64
}

/// Интегратор бипера с DC-блокером.
///
/// Накапливает состояние бипера по одному T-такту и выдаёт сэмплы на выходе
/// с заданной частотой дискретизации.
pub struct Audio {
    sample_rate: u32,
    samples: Vec<f32>,
    sample_index: u64,
    ticks_in_sample: u32,
    high_ticks: u32,
    prev_avg: f32,
    prev_out: f32,
}

impl Audio {
    /// Создаёт интегратор для заданной частоты дискретизации (Гц).
    pub fn new(sample_rate: u32) -> Self {
        debug_assert!(sample_rate > 0);
        Self {
            sample_rate,
            samples: Vec::new(),
            sample_index: 0,
            ticks_in_sample: 0,
            high_ticks: 0,
            prev_avg: 0.0,
            prev_out: 0.0,
        }
    }

    /// Учитывает ровно один T-такт хронологически: `beeper_high` — уровень
    /// бипера на этом такте.
    pub fn tick(&mut self, beeper_high: bool) {
        self.high_ticks += u32::from(beeper_high);
        self.ticks_in_sample += 1;
        let sample_len = sample_start(self.sample_index + 1, self.sample_rate)
            - sample_start(self.sample_index, self.sample_rate);
        if u64::from(self.ticks_in_sample) == sample_len {
            let avg = self.high_ticks as f32 / self.ticks_in_sample as f32;
            let y = (avg - self.prev_avg) + DC_BLOCK_R * self.prev_out;
            self.samples.push(y);
            self.prev_avg = avg;
            self.prev_out = y;
            self.sample_index += 1;
            self.ticks_in_sample = 0;
            self.high_ticks = 0;
        }
    }

    /// Дописывает накопленные сэмплы в `out` и очищает внутренний буфер.
    pub fn take(&mut self, out: &mut Vec<f32>) {
        out.append(&mut self.samples);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for _ in 0..1000 {
            a.tick(false);
        }
        let mut out = Vec::new();
        a.take(&mut out);
        // start(13)=1031 > 1000, start(12)=952 <= 1000 -> 12 сэмплов
        assert_eq!(out.len(), 12);
        assert!(out.iter().all(|&v| v == 0.0));
        let mut a = Audio::new(44_100);
        for _ in 0..317 {
            a.tick(true);
        } // start(4)=317 -> 4 сэмпла
        let mut out = Vec::new();
        a.take(&mut out);
        assert_eq!(out.len(), 4);
        let expect = [1.0f32, 0.995, 0.995 * 0.995, 0.995f32.powi(3)];
        for (o, e) in out.iter().zip(expect) {
            assert!((o - e).abs() < 1e-5, "{o} vs {e}");
        }
    }

    #[test]
    fn toggle_at_79_and_partial_interval() {
        let mut a = Audio::new(44_100);
        for _ in 0..79 {
            a.tick(false);
        } // сэмпл 0: [0,79) — 0.0
        for _ in 79..158 {
            a.tick(true);
        } // сэмпл 1: [79,158) — весь высокий
        let mut out = Vec::new();
        a.take(&mut out);
        assert_eq!(out.len(), 2);
        assert!(out[0].abs() < 1e-6);
        assert!((out[1] - 1.0).abs() < 1e-6);
        // частичный интервал: low 0..100, high 100..158 -> сэмпл 1 [79,158): 58 из 79 высоких
        let mut a = Audio::new(44_100);
        for _ in 0..100 {
            a.tick(false);
        }
        for _ in 100..158 {
            a.tick(true);
        }
        let mut out = Vec::new();
        a.take(&mut out);
        assert_eq!(out.len(), 2);
        let avg = 58.0f32 / 79.0;
        assert!((out[1] - avg).abs() < 1e-5, "{} vs {avg}", out[1]);
        // take очищает буфер
        let mut again = Vec::new();
        a.take(&mut again);
        assert!(again.is_empty());
    }
}
