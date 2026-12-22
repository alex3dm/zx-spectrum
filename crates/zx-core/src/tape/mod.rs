//! Разбор ленты ZX Spectrum (TAP и TZX) в программу блоков и её воспроизведение.
//!
//! Crate-private модель `TapeProgram`/`TapeBlock` потребляется плеером ленты
//! и тестами.

mod player;
mod tap;
mod tzx;

pub(crate) use player::TapePlayer;

use std::fmt;

/// Ошибки разбора ленты TAP/TZX.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TapeError {
    /// Пустой TAP-файл.
    EmptyTap,
    /// Данные обрываются по абсолютному смещению.
    Truncated {
        /// Абсолютное смещение конца данных.
        offset: usize,
    },
    /// Версия TZX не поддерживается.
    InvalidTzxVersion {
        /// Старший номер версии.
        major: u8,
        /// Младший номер версии.
        minor: u8,
    },
    /// Блок TZX не поддерживается.
    UnsupportedBlock {
        /// Идентификатор блока.
        id: u8,
        /// Абсолютное смещение идентификатора блока.
        offset: usize,
    },
    /// Повреждённые данные.
    Malformed {
        /// Абсолютное смещение поля.
        offset: usize,
        /// Описание ошибки.
        message: &'static str,
    },
    /// Некорректные переходы или циклы TZX.
    InvalidControlFlow {
        /// Абсолютное смещение блока.
        offset: usize,
    },
}

impl fmt::Display for TapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TapeError::EmptyTap => write!(f, "пустой TAP-файл"),
            TapeError::Truncated { offset } => {
                write!(f, "усечённые данные по смещению {offset}")
            }
            TapeError::InvalidTzxVersion { major, minor } => {
                write!(f, "неподдерживаемая версия TZX {major}.{minor}")
            }
            TapeError::UnsupportedBlock { id, offset } => {
                write!(
                    f,
                    "неподдерживаемый блок TZX 0x{id:02X} по смещению {offset}"
                )
            }
            TapeError::Malformed { offset, message } => {
                write!(f, "повреждённые данные по смещению {offset}: {message}")
            }
            TapeError::InvalidControlFlow { offset } => {
                write!(
                    f,
                    "некорректное управление потоком TZX по смещению {offset}"
                )
            }
        }
    }
}

impl std::error::Error for TapeError {}

/// Разобранная программа ленты.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TapeProgram {
    pub(crate) blocks: Vec<TapeBlock>,
}

/// Один элемент программы ленты.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TapeBlock {
    /// Блок без действий (метаданные TZX).
    Nop,
    /// Пачка импульсов и пауза после неё.
    Pulses {
        /// Длительности импульсов в тактах.
        pulses: Vec<u16>,
        /// Длительность паузы после импульсов в миллисекундах; 0 — без паузы.
        pause_ms: u16,
    },
    /// Пауза на заданное число тактов.
    Pause {
        /// Длительность паузы в тактах.
        tstates: u64,
    },
    /// Остановка транспорта.
    Stop,
    /// Переход на абсолютный индекс блока.
    Jump {
        /// Индекс целевого блока.
        target: usize,
    },
    /// Начало цикла.
    LoopStart {
        /// Число повторений тела цикла.
        count: u16,
    },
    /// Конец цикла.
    LoopEnd {
        /// Индекс парного [`TapeBlock::LoopStart`].
        target: usize,
    },
}

impl TapeProgram {
    /// Разбирает ленту TAP или TZX, определяя формат по содержимому.
    pub(crate) fn parse(data: &[u8]) -> Result<Self, TapeError> {
        if data.is_empty() {
            return Err(TapeError::EmptyTap);
        }
        if data.starts_with(b"ZXTape!") {
            tzx::parse(data)
        } else {
            tap::parse(data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TapeBlock, TapeError, TapeProgram};

    fn tzx_with_pause() -> Vec<u8> {
        let mut data = b"ZXTape!\x1A".to_vec();
        data.extend_from_slice(&[1, 20]);
        data.extend_from_slice(&[0x20, 0x0A, 0x00]);
        data
    }

    #[test]
    fn parse_dispatches_by_content() {
        let tzx = tzx_with_pause();
        let prog = TapeProgram::parse(&tzx).unwrap();
        assert_eq!(prog.blocks, vec![TapeBlock::Pause { tstates: 35_000 }]);

        // Обрезанный заголовок после "ZXTape!" всё равно определяется как TZX.
        for truncated in [b"ZXTape!".as_slice(), b"ZXTape!\x1A\x01".as_slice()] {
            assert!(
                matches!(
                    TapeProgram::parse(truncated),
                    Err(TapeError::Truncated { offset }) if offset == truncated.len()
                ),
                "len {}",
                truncated.len()
            );
        }

        // Не TZX -> TAP: один блок [0xFF] (length=1).
        let tap = [0x01, 0x00, 0xFF];
        let prog = TapeProgram::parse(&tap).unwrap();
        assert_eq!(prog.blocks.len(), 1);
        assert!(matches!(prog.blocks[0], TapeBlock::Pulses { .. }));
    }

    #[test]
    fn parse_empty() {
        assert_eq!(TapeProgram::parse(&[]), Err(TapeError::EmptyTap));
    }

    #[test]
    fn errors_display_with_offsets_and_block_ids() {
        let unsupported = TapeError::UnsupportedBlock {
            id: 0x99,
            offset: 12,
        };
        let text = unsupported.to_string();
        assert!(text.contains("0x99"));
        assert!(text.contains("12"));
        assert!(TapeError::Truncated { offset: 7 }.to_string().contains('7'));
        assert!(
            TapeError::InvalidTzxVersion { major: 2, minor: 1 }
                .to_string()
                .contains("2.1")
        );
        fn assert_error<E: std::error::Error>() {}
        assert_error::<TapeError>();
    }
}
