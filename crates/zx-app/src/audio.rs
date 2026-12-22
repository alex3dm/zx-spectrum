use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Целевая задержка аудиобуфера в миллисекундах.
pub const TARGET_BUFFER_MS: u32 = 90;
/// Максимальная задержка аудиобуфера в миллисекундах.
pub const MAX_BUFFER_MS: u32 = 200;

struct AudioRing {
    samples: VecDeque<f32>,
    capacity: usize,
}

/// Разделяемый кольцевой буфер моно-сэмплов с конверсией под каналы устройства.
#[derive(Clone)]
pub struct AudioBuffer {
    ring: Arc<Mutex<AudioRing>>,
    channels: u16,
    sample_rate: u32,
    capacity: usize,
}

impl AudioBuffer {
    /// Создаёт буфер ёмкостью `max(1, sample_rate * 200 / 1000)` моно-сэмплов.
    pub fn for_rate(sample_rate: u32, channels: u16) -> Self {
        let capacity = usize::try_from(u64::from(sample_rate) * u64::from(MAX_BUFFER_MS) / 1_000)
            .unwrap_or(usize::MAX)
            .max(1);
        Self::new(capacity, sample_rate, channels)
    }

    /// Создаёт буфер с заданной ёмкостью в моно-сэмплах.
    pub fn new(capacity_mono_samples: usize, sample_rate: u32, channels: u16) -> Self {
        let capacity = capacity_mono_samples.max(1);
        Self {
            ring: Arc::new(Mutex::new(AudioRing {
                samples: VecDeque::with_capacity(capacity),
                capacity,
            })),
            channels: channels.max(1),
            sample_rate,
            capacity,
        }
    }

    /// Число каналов устройства (не меньше одного).
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Частота дискретизации в герцах.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Ёмкость ring в моно-сэмплах.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Текущее число моно-сэмплов в буфере.
    pub fn len(&self) -> usize {
        self.lock_ring().samples.len()
    }

    /// Пуст ли буфер.
    pub fn is_empty(&self) -> bool {
        self.lock_ring().samples.is_empty()
    }

    /// Оценка задержки в миллисекундах; при нулевой частоте — 0.
    pub fn queued_ms(&self) -> u32 {
        if self.sample_rate == 0 {
            return 0;
        }
        let len = self.len() as u64;
        let ms = len * 1_000 / u64::from(self.sample_rate);
        u32::try_from(ms).unwrap_or(u32::MAX)
    }

    /// Добавляет моно-сэмплы, при переполнении выбрасывая самые старые.
    /// Возвращает суммарное число отброшенных сэмплов (старых и новых).
    pub fn push_mono(&self, samples: &[f32]) -> usize {
        let mut ring = self.lock_ring();
        let capacity = ring.capacity;
        let old_len = ring.samples.len();
        if samples.len() >= capacity {
            ring.samples.clear();
            let keep_from = samples.len() - capacity;
            ring.samples.extend(samples[keep_from..].iter().copied());
            old_len + keep_from
        } else {
            let overflow = (old_len + samples.len()).saturating_sub(capacity);
            for _ in 0..overflow {
                ring.samples.pop_front();
            }
            ring.samples.extend(samples.iter().copied());
            overflow
        }
    }

    /// Очищает буфер.
    pub fn clear(&self) {
        self.lock_ring().samples.clear();
    }

    /// Заполняет `out` по кадрам (chunks по числу каналов), дублируя моно-сэмпл
    /// во все каналы кадра и зажимая значения в `[-1, 1]`; при нехватке — тишина.
    pub fn fill_f32(&self, out: &mut [f32]) {
        self.fill_with(out, |sample| sample.clamp(-1.0, 1.0));
    }

    /// Заполняет `out` i16-сэмплами: `(clamp(v,-1,1) * 32767).round()`.
    pub fn fill_i16(&self, out: &mut [i16]) {
        self.fill_with(out, |sample| {
            (sample.clamp(-1.0, 1.0) * 32_767.0).round() as i16
        });
    }

    /// Заполняет `out` u16-сэмплами:
    /// `(clamp((clamp(v,-1,1)+1)*0.5, 0, 1) * 65535).round()`.
    pub fn fill_u16(&self, out: &mut [u16]) {
        self.fill_with(out, |sample| {
            let clamped = sample.clamp(-1.0, 1.0);
            (((clamped + 1.0) * 0.5).clamp(0.0, 1.0) * 65_535.0).round() as u16
        });
    }

    fn fill_with<T: Copy>(&self, out: &mut [T], convert: impl Fn(f32) -> T) {
        let channels = usize::from(self.channels);
        let mut ring = self.lock_ring();
        for frame in out.chunks_mut(channels) {
            let sample = ring.samples.pop_front().unwrap_or(0.0);
            let value = convert(sample);
            for slot in frame {
                *slot = value;
            }
        }
    }

    fn lock_ring(&self) -> MutexGuard<'_, AudioRing> {
        self.ring
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Активный аудиовыход cpal, читающий данные из [`AudioBuffer`].
pub struct AudioOutput {
    buffer: AudioBuffer,
    _stream: cpal::Stream,
    sample_rate: u32,
}

impl AudioOutput {
    /// Открывает аудиоустройство по умолчанию и запускает поток.
    pub fn start() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "не найдено устройство вывода звука".to_string())?;
        let supported = device
            .default_output_config()
            .map_err(|err| format!("не удалось получить конфигурацию аудиовывода: {err}"))?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let sample_format = supported.sample_format();
        let config = supported.config();
        let buffer = AudioBuffer::for_rate(sample_rate, channels);

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let buffer = buffer.clone();
                device.build_output_stream::<f32, _, _>(
                    config,
                    move |data, _| buffer.fill_f32(data),
                    move |err| eprintln!("ошибка аудиопотока: {err}"),
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let buffer = buffer.clone();
                device.build_output_stream::<i16, _, _>(
                    config,
                    move |data, _| buffer.fill_i16(data),
                    move |err| eprintln!("ошибка аудиопотока: {err}"),
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let buffer = buffer.clone();
                device.build_output_stream::<u16, _, _>(
                    config,
                    move |data, _| buffer.fill_u16(data),
                    move |err| eprintln!("ошибка аудиопотока: {err}"),
                    None,
                )
            }
            other => {
                return Err(format!("неподдерживаемый формат аудиовывода: {other:?}"));
            }
        }
        .map_err(|err| format!("не удалось открыть аудиопоток: {err}"))?;

        stream
            .play()
            .map_err(|err| format!("не удалось запустить аудиопоток: {err}"))?;

        Ok(Self {
            buffer,
            _stream: stream,
            sample_rate,
        })
    }

    /// Клон разделяемого буфера, который заполняет callback потока.
    pub fn buffer(&self) -> AudioBuffer {
        self.buffer.clone()
    }

    /// Частота дискретизации открытого потока.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Число каналов открытого потока.
    pub fn channels(&self) -> u16 {
        self.buffer.channels()
    }

    /// Ставит поток на паузу или возобновляет воспроизведение.
    pub fn set_paused(&self, paused: bool) -> Result<(), String> {
        if paused {
            self._stream
                .pause()
                .map_err(|err| format!("не удалось приостановить аудиопоток: {err}"))
        } else {
            self._stream
                .play()
                .map_err(|err| format!("не удалось запустить аудиопоток: {err}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_capacity_and_overflow_keeps_newest() {
        let buffer = AudioBuffer::new(3, 44_100, 2);
        assert_eq!(buffer.len(), 0);
        assert_eq!(buffer.push_mono(&[0.1, 0.2, 0.3, 0.4, 0.5]), 2);
        assert_eq!(buffer.len(), 3);
        let mut out = [0.0_f32; 6];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [0.3, 0.3, 0.4, 0.4, 0.5, 0.5]);
        assert!(buffer.is_empty());

        let buffer = AudioBuffer::new(3, 44_100, 2);
        assert_eq!(buffer.push_mono(&[0.3, 0.4, 0.5]), 0);
        assert_eq!(buffer.push_mono(&[0.6]), 1);
        let mut out = [0.0_f32; 6];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [0.4, 0.4, 0.5, 0.5, 0.6, 0.6]);
    }

    #[test]
    fn underflow_fills_silence_and_clamps() {
        let buffer = AudioBuffer::new(8, 44_100, 2);
        let mut out = [9.0_f32; 4];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [0.0; 4]);

        assert_eq!(buffer.push_mono(&[2.0, -2.0, 0.5]), 0);
        let mut out = [0.0_f32; 6];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [1.0, 1.0, -1.0, -1.0, 0.5, 0.5]);

        // Неполный последний чанк: сэмпл дублируется в его оставшиеся элементы.
        assert_eq!(buffer.push_mono(&[0.5, -0.25]), 0);
        let mut out = [0.0_f32; 3];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [0.5, 0.5, -0.25]);

        // Неполный последний чанк при пустом ring: тишина, без паники.
        let mut out = [9.0_f32; 5];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [0.0; 5]);
    }

    #[test]
    fn i16_u16_duplication_and_rounding() {
        let buffer = AudioBuffer::new(8, 44_100, 3);
        assert_eq!(buffer.push_mono(&[0.5, -1.0, 1.0]), 0);
        let mut out = [0_i16; 9];
        buffer.fill_i16(&mut out);
        assert_eq!(
            out,
            [
                16_384, 16_384, 16_384, -32_767, -32_767, -32_767, 32_767, 32_767, 32_767,
            ]
        );

        assert_eq!(buffer.push_mono(&[0.5, -1.0, 1.0]), 0);
        let mut out = [0_u16; 9];
        buffer.fill_u16(&mut out);
        assert_eq!(
            out,
            [49_151, 49_151, 49_151, 0, 0, 0, 65_535, 65_535, 65_535]
        );

        // Тишина (и при 0.0 в ring, и при underflow) -> i16 0, u16 32768.
        assert_eq!(buffer.push_mono(&[0.0]), 0);
        let mut i16_out = [1_i16; 2];
        buffer.fill_i16(&mut i16_out);
        assert_eq!(i16_out, [0, 0]);
        let mut u16_out = [1_u16; 2];
        buffer.fill_u16(&mut u16_out);
        assert_eq!(u16_out, [32_768, 32_768]);

        let mut i16_out = [1_i16; 2];
        buffer.fill_i16(&mut i16_out);
        assert_eq!(i16_out, [0, 0]);
        let mut u16_out = [1_u16; 2];
        buffer.fill_u16(&mut u16_out);
        assert_eq!(u16_out, [32_768, 32_768]);
    }

    #[test]
    fn queued_ms_rate_edges_and_clear() {
        assert_eq!(TARGET_BUFFER_MS, 90);
        assert_eq!(MAX_BUFFER_MS, 200);

        let buffer = AudioBuffer::for_rate(44_100, 2);
        assert_eq!(buffer.channels(), 2);
        assert_eq!(buffer.sample_rate(), 44_100);
        assert_eq!(buffer.capacity(), 8_820);
        assert!(buffer.is_empty());
        assert_eq!(buffer.queued_ms(), 0);

        let samples = vec![0.0_f32; 4_410];
        assert_eq!(buffer.push_mono(&samples), 0);
        assert_eq!(buffer.len(), 4_410);
        assert_eq!(buffer.queued_ms(), 100);
        buffer.clear();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);
        assert_eq!(buffer.queued_ms(), 0);

        let overflow = vec![0.0_f32; 8_821];
        assert_eq!(buffer.push_mono(&overflow), 1);
        assert_eq!(buffer.len(), 8_820);
        assert_eq!(buffer.queued_ms(), 200);

        let zero_rate = AudioBuffer::for_rate(0, 2);
        assert_eq!(zero_rate.capacity(), 1);
        assert_eq!(zero_rate.queued_ms(), 0);
        assert_eq!(zero_rate.push_mono(&[1.0, 2.0]), 1);
        assert_eq!(zero_rate.len(), 1);
        assert_eq!(zero_rate.queued_ms(), 0);

        let no_channels = AudioBuffer::new(4, 44_100, 0);
        assert_eq!(no_channels.channels(), 1);
        let mut f32_out = [1.0_f32; 3];
        let mut i16_out = [1_i16; 3];
        let mut u16_out = [1_u16; 3];
        no_channels.fill_f32(&mut f32_out);
        no_channels.fill_i16(&mut i16_out);
        no_channels.fill_u16(&mut u16_out);
        assert_eq!(f32_out, [0.0; 3]);
        assert_eq!(i16_out, [0; 3]);
        assert_eq!(u16_out, [32_768; 3]);
    }

    #[test]
    fn poisoned_mutex_is_recovered() {
        let buffer = AudioBuffer::new(4, 44_100, 1);
        let shared = buffer.clone();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = shared.ring.lock().unwrap();
            panic!("poison ring mutex");
        }));

        assert_eq!(buffer.push_mono(&[0.25]), 0);
        let mut out = [0.0_f32; 1];
        buffer.fill_f32(&mut out);
        assert_eq!(out, [0.25]);
    }
}
