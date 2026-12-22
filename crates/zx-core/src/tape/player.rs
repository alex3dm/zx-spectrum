//! Плеер программы ленты: ленивое продвижение по абсолютному времени машины.

use super::{TapeBlock, TapeProgram};

/// Тактов на миллисекунду при частоте 3,5 МГц.
const TSTATES_PER_MS: u64 = 3500;
/// Запас сверх числа блоков для защиты от zero-time цепочек управления.
const CONTROL_SLACK: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Граница блока: нужно обработать управляющие блоки или начать событие.
    Boundary,
    /// Внутри импульса `index` блока `pc`, осталось `remaining` тактов.
    Pulse { index: usize, remaining: u64 },
    /// Внутри паузы, осталось `remaining` тактов.
    Pause { remaining: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LoopFrame {
    /// Индекс `LoopStart`.
    start: usize,
    /// Сколько ещё полных проходов тела осталось после текущего.
    remaining: u16,
}

struct Budget {
    remaining: usize,
    max: usize,
}

impl Budget {
    fn new(max: usize) -> Self {
        Self {
            remaining: max,
            max,
        }
    }

    fn charge(&mut self) -> bool {
        if self.remaining == 0 {
            false
        } else {
            self.remaining -= 1;
            true
        }
    }

    fn refill(&mut self) {
        self.remaining = self.max;
    }
}

pub(crate) struct TapePlayer {
    program: TapeProgram,
    pc: usize,
    phase: Phase,
    level: bool,
    playing: bool,
    at_end: bool,
    last_now: u64,
    loop_frame: Option<LoopFrame>,
}

impl TapePlayer {
    pub(crate) fn new(program: TapeProgram) -> Self {
        Self {
            program,
            pc: 0,
            phase: Phase::Boundary,
            level: false,
            playing: false,
            at_end: false,
            last_now: 0,
            loop_frame: None,
        }
    }

    pub(crate) fn play(&mut self, now: u64) {
        if self.playing || self.at_end {
            return;
        }
        self.playing = true;
        self.last_now = now;
        let mut dt = 0;
        self.settle(&mut dt);
    }

    pub(crate) fn stop(&mut self, now: u64) {
        self.advance_to(now);
        self.playing = false;
    }

    pub(crate) fn rewind(&mut self) {
        self.pc = 0;
        self.phase = Phase::Boundary;
        self.level = false;
        self.playing = false;
        self.at_end = false;
        self.last_now = 0;
        self.loop_frame = None;
    }

    pub(crate) fn advance_to(&mut self, now: u64) {
        if !self.playing || now <= self.last_now {
            return;
        }
        let mut dt = now - self.last_now;
        self.last_now = now;
        self.settle(&mut dt);
    }

    pub(crate) fn level_at(&mut self, now: u64) -> bool {
        self.advance_to(now);
        self.level
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing
    }

    /// Потребляет `dt` тактов и доводит состояние до активного импульса/паузы
    /// (или до остановки), обрабатывая старт событий на точных границах.
    fn settle(&mut self, dt: &mut u64) {
        let mut budget = Budget::new(self.program.blocks.len() + CONTROL_SLACK);
        loop {
            if !self.playing {
                return;
            }
            match self.phase {
                Phase::Boundary => {
                    if !budget.charge() {
                        self.playing = false;
                        return;
                    }
                    self.step_boundary();
                }
                Phase::Pulse { index, remaining } => {
                    if remaining == 0 {
                        if !budget.charge() {
                            self.playing = false;
                            return;
                        }
                        self.finish_pulse(index);
                        continue;
                    }
                    if *dt < remaining {
                        if *dt > 0 {
                            budget.refill();
                        }
                        self.phase = Phase::Pulse {
                            index,
                            remaining: remaining - *dt,
                        };
                        *dt = 0;
                        return;
                    }
                    *dt -= remaining;
                    budget.refill();
                    self.finish_pulse(index);
                }
                Phase::Pause { remaining } => {
                    if remaining == 0 {
                        if !budget.charge() {
                            self.playing = false;
                            return;
                        }
                        self.finish_pause();
                        continue;
                    }
                    if *dt < remaining {
                        if *dt > 0 {
                            budget.refill();
                        }
                        self.phase = Phase::Pause {
                            remaining: remaining - *dt,
                        };
                        *dt = 0;
                        return;
                    }
                    *dt -= remaining;
                    budget.refill();
                    self.finish_pause();
                }
            }
        }
    }

    /// Обрабатывает один блок на границе (управляющий или старт события).
    fn step_boundary(&mut self) {
        let Some(block) = self.program.blocks.get(self.pc) else {
            self.at_end = true;
            self.playing = false;
            return;
        };
        let pc = self.pc;
        match block {
            TapeBlock::Nop => {
                self.pc = pc + 1;
            }
            TapeBlock::Stop => {
                // Stop потребляется: следующий явный play продолжит со следующего блока.
                self.pc = pc + 1;
                self.playing = false;
            }
            TapeBlock::Jump { target } => {
                if *target < self.program.blocks.len() {
                    self.pc = *target;
                } else {
                    self.playing = false;
                }
            }
            TapeBlock::LoopStart { count } => {
                self.loop_frame = Some(LoopFrame {
                    start: pc,
                    remaining: count.saturating_sub(1),
                });
                self.pc = pc + 1;
            }
            TapeBlock::LoopEnd { target } => {
                let target = *target;
                let mut jump_target = None;
                let mut pop_frame = false;
                if let Some(frame) = self.loop_frame.as_mut()
                    && frame.start == target
                {
                    if frame.remaining > 0 {
                        frame.remaining -= 1;
                        jump_target = Some(target + 1);
                    } else {
                        pop_frame = true;
                    }
                }
                if pop_frame {
                    self.loop_frame = None;
                }
                if let Some(target) = jump_target {
                    if target < self.program.blocks.len() {
                        self.pc = target;
                    } else {
                        self.playing = false;
                    }
                } else {
                    self.pc = pc + 1;
                }
            }
            TapeBlock::Pause { tstates } => {
                if *tstates == 0 {
                    self.pc = pc + 1;
                } else {
                    self.level = false;
                    self.phase = Phase::Pause {
                        remaining: *tstates,
                    };
                }
            }
            TapeBlock::Pulses { pulses, pause_ms } => {
                if let Some(&first) = pulses.first() {
                    self.level = !self.level;
                    self.phase = Phase::Pulse {
                        index: 0,
                        remaining: u64::from(first),
                    };
                } else if *pause_ms > 0 {
                    self.level = false;
                    self.phase = Phase::Pause {
                        remaining: u64::from(*pause_ms) * TSTATES_PER_MS,
                    };
                } else {
                    self.pc = pc + 1;
                }
            }
        }
    }

    fn finish_pulse(&mut self, index: usize) {
        let next_pulse = match self.program.blocks.get(self.pc) {
            Some(TapeBlock::Pulses { pulses, .. }) => {
                pulses.get(index + 1).map(|&duration| u64::from(duration))
            }
            _ => None,
        };
        if let Some(duration) = next_pulse {
            self.level = !self.level;
            self.phase = Phase::Pulse {
                index: index + 1,
                remaining: duration,
            };
            return;
        }
        let pause_ms = match self.program.blocks.get(self.pc) {
            Some(TapeBlock::Pulses { pause_ms, .. }) => *pause_ms,
            _ => 0,
        };
        if pause_ms > 0 {
            self.level = false;
            self.phase = Phase::Pause {
                remaining: u64::from(pause_ms) * TSTATES_PER_MS,
            };
        } else {
            self.pc += 1;
            self.phase = Phase::Boundary;
        }
    }

    fn finish_pause(&mut self) {
        self.pc += 1;
        self.phase = Phase::Boundary;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tape::{TapeBlock, TapeProgram};

    fn pulses(lengths: &[u64], pause_ms: u16) -> TapeBlock {
        TapeBlock::Pulses {
            pulses: lengths
                .iter()
                .map(|&len| u16::try_from(len).unwrap())
                .collect(),
            pause_ms,
        }
    }

    fn player(blocks: Vec<TapeBlock>) -> TapePlayer {
        TapePlayer::new(TapeProgram { blocks })
    }

    #[test]
    fn pulses_toggle_at_boundaries_and_stop_at_end() {
        let mut t = player(vec![pulses(&[100, 100, 100, 100], 0)]);
        assert!(!t.level_at(0));
        t.play(1000);
        assert!(t.level_at(1000)); // первый импульс high [1000,1100)
        assert!(t.level_at(1099));
        assert!(!t.level_at(1100));
        assert!(t.level_at(1200));
        assert!(!t.level_at(1300));
        assert!(!t.level_at(1399)); // четвёртый импульс low [1300,1400)
        assert!(!t.level_at(1400));
        assert!(!t.is_playing());

        // На конце ленты play — no-op, последний уровень держится.
        t.play(2000);
        assert!(!t.is_playing());
        t.play(1000);
        assert!(!t.is_playing());
    }

    #[test]
    fn stop_holds_remaining_and_resume_continues() {
        let mut t = player(vec![pulses(&[100, 100], 0)]);
        t.play(1000);
        assert!(t.level_at(1099));
        t.play(5000); // уже играет — no-op, таймлайн не сбрасывается
        assert!(!t.level_at(1100));
        t.stop(1050); // останавливает уже на 1100; проверим отдельный сценарий ниже
        assert!(!t.is_playing());

        let mut t = player(vec![pulses(&[100, 100], 0)]);
        t.play(1000);
        t.stop(1050);
        assert!(!t.is_playing());
        assert!(t.level_at(5000));

        t.play(5000);
        assert!(t.is_playing());
        assert!(t.level_at(5049));
        assert!(!t.level_at(5050));
        assert!(t.is_playing());
        assert!(!t.level_at(5149));
        assert!(t.is_playing());
        assert!(!t.level_at(5150));
        assert!(!t.is_playing());
    }

    #[test]
    fn pause_forces_low_and_zero_pause_is_ignored() {
        // Pause block между импульсами сразу ставит low.
        let mut t = player(vec![
            pulses(&[10], 0),
            TapeBlock::Pause { tstates: 100 },
            pulses(&[10], 0),
        ]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(9));
        assert!(!t.level_at(10));
        assert!(!t.level_at(109));
        assert!(t.level_at(110));
        assert!(t.level_at(119));
        // После окончания уровень последнего импульса (high) держится.
        assert!(t.level_at(120));
        assert!(!t.is_playing());

        // Два блока импульсов без паузы переключают уровень на границе.
        let mut t = player(vec![pulses(&[10], 0), pulses(&[10], 0)]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(9));
        assert!(!t.level_at(10));
        assert!(!t.level_at(19));
        assert!(t.is_playing());
        assert!(!t.level_at(20));
        assert!(!t.is_playing());

        // Pause { tstates: 0 } не создаёт события и не меняет уровень.
        let mut t = player(vec![
            pulses(&[10], 0),
            TapeBlock::Pause { tstates: 0 },
            pulses(&[10], 0),
        ]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(9));
        assert!(!t.level_at(10)); // второй импульс переключает high -> low
        assert!(!t.level_at(19));
        assert!(!t.level_at(20));
        assert!(!t.is_playing());
    }

    #[test]
    fn pulses_block_pause_forces_low_and_zero_pause_is_ignored() {
        // pause_ms > 0 у Pulses: пауза 2 мс = 7000 T, затем следующий блок.
        let mut t = player(vec![pulses(&[10], 2), pulses(&[10], 0)]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(9));
        assert!(!t.level_at(10)); // пауза сразу low
        assert!(!t.level_at(7009));
        assert!(t.level_at(7010)); // следующий импульс переключает low -> high
        assert!(t.level_at(7019));
        assert!(t.level_at(7020));
        assert!(!t.is_playing());
    }

    #[test]
    fn loop_runs_body_count_times_and_stop_halts() {
        let mut t = player(vec![
            TapeBlock::LoopStart { count: 2 },
            pulses(&[5], 0),
            TapeBlock::LoopEnd { target: 0 },
        ]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(4));
        assert!(!t.level_at(5)); // второй проход переключает high -> low
        assert!(t.is_playing());
        assert!(!t.level_at(9));
        assert!(t.is_playing());
        assert!(!t.level_at(10));
        assert!(!t.is_playing());

        // Stop останавливает транспорт до второго блока импульсов.
        let mut t = player(vec![pulses(&[10], 0), TapeBlock::Stop, pulses(&[10], 0)]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(9));
        assert!(t.is_playing());
        assert!(t.level_at(10)); // уровень остановившегося импульса держится
        assert!(!t.is_playing());
        assert!(t.level_at(100));
        assert!(!t.is_playing());
    }

    #[test]
    fn play_after_stop_resumes_next_block() {
        // Stop потребляется: пока транспорт стоит, второй блок не играет, но явный
        // play() продолжает со следующего блока.
        let mut t = player(vec![pulses(&[10], 0), TapeBlock::Stop, pulses(&[10], 0)]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(10)); // уровень остановившегося импульса держится
        assert!(!t.is_playing());
        assert!(t.level_at(100)); // после Stop второй блок всё ещё не играет
        assert!(!t.is_playing());

        t.play(200);
        assert!(!t.level_at(200)); // второй импульс переключает high -> low
        assert!(t.is_playing());
        assert!(!t.level_at(209));
        assert!(t.is_playing());
        assert!(!t.level_at(210)); // конец программы, уровень low держится
        assert!(!t.is_playing());
    }

    #[test]
    fn stop_as_last_block_then_play_reaches_end() {
        let mut t = player(vec![pulses(&[10], 0), TapeBlock::Stop]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(10)); // импульс закончился, Stop потреблён, уровень high
        assert!(!t.is_playing());

        // Stop был последним блоком: повторный play доходит до конца без зависания.
        t.play(100);
        assert!(!t.is_playing());
        assert!(t.level_at(200));
        assert!(!t.is_playing());
        t.play(300);
        assert!(!t.is_playing());
    }

    #[test]
    fn stop_inside_loop_resumes_at_loop_end() {
        let mut t = player(vec![
            TapeBlock::LoopStart { count: 2 },
            pulses(&[5], 0),
            TapeBlock::Stop,
            TapeBlock::LoopEnd { target: 0 },
        ]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(5)); // Stop после первого прохода, уровень high держится
        assert!(!t.is_playing());

        t.play(100);
        assert!(!t.level_at(100)); // LoopEnd продолжил второй проход, импульс low
        assert!(t.is_playing());
        assert!(!t.level_at(105)); // Stop второго прохода, уровень low держится
        assert!(!t.is_playing());

        t.play(200); // LoopEnd исчерпал цикл -> конец программы
        assert!(!t.is_playing());
        assert!(!t.level_at(300));
        assert!(!t.is_playing());
    }

    #[test]
    fn jump_cycle_without_time_stops_instead_of_hanging() {
        let mut t = player(vec![TapeBlock::Jump { target: 0 }]);
        t.play(0);
        assert!(!t.level_at(1));
        assert!(!t.is_playing());
    }

    #[test]
    fn jump_goes_to_absolute_target() {
        let mut t = player(vec![
            TapeBlock::Jump { target: 2 },
            pulses(&[999], 0),
            pulses(&[10], 0),
        ]);
        t.play(0);
        assert!(t.level_at(0));
        assert!(t.level_at(9));
        assert!(t.level_at(10));
        assert!(!t.is_playing());
    }

    #[test]
    fn rewind_resets_to_start_low_and_paused() {
        let mut t = player(vec![pulses(&[100, 100], 0)]);
        t.play(1000);
        assert!(t.level_at(1050));
        assert!(t.is_playing());

        t.rewind();
        assert!(!t.is_playing());
        assert!(!t.level_at(5000));

        t.play(6000);
        assert!(t.level_at(6000)); // первый импульс снова high
        assert!(t.level_at(6099));
        assert!(!t.level_at(6100));
        assert!(!t.level_at(6199));
        assert!(t.is_playing());
        assert!(!t.level_at(6200));
        assert!(!t.is_playing());
    }
}
