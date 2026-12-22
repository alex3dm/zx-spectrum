//! Темп кадров: аудио-ориентированный режим и fallback-таймер 50.08 Гц.

use std::time::Duration;

/// Длительность кадра ZX Spectrum 48K: 69 888 T / 3.5 МГц.
pub const FALLBACK_FRAME_NANOS: u64 = 19_968_000;

/// Один шаг планировщика темпа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaceStep {
    /// Выполнить `frames` кадров; `audio` определяет, пушить ли звук в устройство.
    Run { frames: usize, audio: bool },
    /// Подождать указанное время до следующего шага.
    Wait(Duration),
}

/// Планировщик темпа: по заполненности аудиобуфера или по fallback-таймеру 50.08 Гц.
#[derive(Debug)]
pub struct Pacer {
    audio_enabled: bool,
    next_deadline_ns: u64,
}

impl Pacer {
    /// Создаёт планировщик с выбранным режимом аудио.
    pub fn new(audio_enabled: bool) -> Self {
        Self {
            audio_enabled,
            next_deadline_ns: 0,
        }
    }

    /// Включает или выключает аудиорежим; при выключении первый fallback-кадр
    /// запланирован на `now_ns`.
    pub fn set_audio_enabled(&mut self, enabled: bool, now_ns: u64) {
        self.audio_enabled = enabled;
        if !enabled {
            self.next_deadline_ns = now_ns;
        }
    }

    /// Возвращает следующий шаг темпа для текущего времени и заполненности буфера.
    pub fn step(
        &mut self,
        now_ns: u64,
        queued_samples: usize,
        sample_rate: u32,
        turbo: bool,
    ) -> PaceStep {
        if turbo {
            self.next_deadline_ns = now_ns.saturating_add(FALLBACK_FRAME_NANOS);
            return PaceStep::Run {
                frames: 1,
                audio: false,
            };
        }
        if self.audio_enabled {
            if sample_rate == 0 {
                return PaceStep::Wait(Duration::from_millis(1));
            }
            let rate = u64::from(sample_rate);
            let target = rate * 90 / 1_000;
            let frame_samples = (rate * 19_968 / 1_000_000).max(1);
            let queued = u64::try_from(queued_samples).unwrap_or(u64::MAX);
            if queued >= target {
                let queued_ms = queued.saturating_mul(1_000) / rate;
                let wait_ms = queued_ms.saturating_sub(70).max(1);
                return PaceStep::Wait(Duration::from_millis(wait_ms));
            }
            let remaining = target - queued;
            let frames = remaining.div_ceil(frame_samples).clamp(1, 8) as usize;
            return PaceStep::Run {
                frames,
                audio: true,
            };
        }
        if now_ns >= self.next_deadline_ns {
            self.next_deadline_ns = now_ns.saturating_add(FALLBACK_FRAME_NANOS);
            PaceStep::Run {
                frames: 1,
                audio: false,
            }
        } else {
            PaceStep::Wait(Duration::from_nanos(self.next_deadline_ns - now_ns))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn audio_pacing_fills_target_then_waits() {
        assert_eq!(FALLBACK_FRAME_NANOS, 19_968_000);
        let mut pacer = Pacer::new(true);

        assert_eq!(
            pacer.step(0, 0, 44_100, false),
            PaceStep::Run {
                frames: 5,
                audio: true
            }
        );
        assert_eq!(
            pacer.step(0, 3_969, 44_100, false),
            PaceStep::Wait(Duration::from_millis(20))
        );
        assert_eq!(
            pacer.step(0, 3_500, 44_100, false),
            PaceStep::Run {
                frames: 1,
                audio: true
            }
        );
        assert_eq!(
            pacer.step(0, 4_410, 44_100, false),
            PaceStep::Wait(Duration::from_millis(30))
        );
        assert_eq!(
            pacer.step(0, 0, 48_000, false),
            PaceStep::Run {
                frames: 5,
                audio: true
            }
        );
    }

    #[test]
    fn turbo_runs_one_frame_without_audio() {
        let mut pacer = Pacer::new(true);
        assert_eq!(
            pacer.step(1_000, 0, 44_100, true),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );

        let mut pacer = Pacer::new(false);
        assert_eq!(
            pacer.step(1_000, 0, 44_100, true),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
        // Турбо установил deadline = 1_000 + FALLBACK_FRAME_NANOS.
        assert_eq!(
            pacer.step(1_000, 0, 44_100, false),
            PaceStep::Wait(Duration::from_nanos(FALLBACK_FRAME_NANOS))
        );
        assert_eq!(
            pacer.step(1_000 + FALLBACK_FRAME_NANOS, 0, 44_100, false),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
    }

    #[test]
    fn fallback_timer_50_08_hz() {
        let mut pacer = Pacer::new(false);
        assert_eq!(
            pacer.step(0, 0, 44_100, false),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
        assert_eq!(
            pacer.step(0, 0, 44_100, false),
            PaceStep::Wait(Duration::from_nanos(FALLBACK_FRAME_NANOS))
        );
        assert_eq!(
            pacer.step(FALLBACK_FRAME_NANOS - 1, 0, 44_100, false),
            PaceStep::Wait(Duration::from_nanos(1))
        );
        assert_eq!(
            pacer.step(FALLBACK_FRAME_NANOS, 0, 44_100, false),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
        // Просрочка не копит пачку кадров: один кадр и новый deadline от now.
        assert_eq!(
            pacer.step(50_000_000, 0, 44_100, false),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
        assert_eq!(
            pacer.step(50_000_000, 0, 44_100, false),
            PaceStep::Wait(Duration::from_nanos(FALLBACK_FRAME_NANOS))
        );
    }

    #[test]
    fn enable_disable_audio_and_zero_rate_no_panic() {
        let mut pacer = Pacer::new(true);
        pacer.set_audio_enabled(false, 123);
        assert_eq!(
            pacer.step(123, 0, 44_100, false),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
        assert_eq!(
            pacer.step(123, 0, 44_100, false),
            PaceStep::Wait(Duration::from_nanos(FALLBACK_FRAME_NANOS))
        );

        pacer.set_audio_enabled(true, 123);
        assert_eq!(
            pacer.step(123, 0, 44_100, false),
            PaceStep::Run {
                frames: 5,
                audio: true
            }
        );

        // audio_enabled=true и sample_rate=0: ждём 1 мс без деления на ноль.
        assert_eq!(
            pacer.step(123, 0, 0, false),
            PaceStep::Wait(Duration::from_millis(1))
        );
        assert_eq!(
            pacer.step(123, 1_000, 0, false),
            PaceStep::Wait(Duration::from_millis(1))
        );

        let mut pacer = Pacer::new(true);
        assert_eq!(
            pacer.step(0, 0, 0, false),
            PaceStep::Wait(Duration::from_millis(1))
        );
        // Турбо имеет приоритет даже при нулевой частоте.
        assert_eq!(
            pacer.step(0, 0, 0, true),
            PaceStep::Run {
                frames: 1,
                audio: false
            }
        );
    }
}
