//! Разбор формата TAP и общие тайминги стандартного блока.

use super::{TapeBlock, TapeError, TapeProgram};

/// Длительность пилотного импульса в тактах.
pub(crate) const PILOT_PULSE: u16 = 2168;
/// Число пилотных импульсов в заголовочном блоке.
pub(crate) const PILOT_HEADER: u16 = 8063;
/// Число пилотных импульсов в блоке данных.
pub(crate) const PILOT_DATA: u16 = 3223;
/// Длительность первого синхроимпульса в тактах.
pub(crate) const SYNC1: u16 = 667;
/// Длительность второго синхроимпульса в тактах.
pub(crate) const SYNC2: u16 = 735;
/// Длительность импульса нулевого бита в тактах.
pub(crate) const BIT0: u16 = 855;
/// Длительность импульса единичного бита в тактах.
pub(crate) const BIT1: u16 = 1710;
/// Число тактов в миллисекунде при частоте 3,5 МГц.
pub(crate) const TSTATES_PER_MS: u64 = 3500;
/// Пауза после стандартного блока TAP в миллисекундах.
pub(crate) const TAP_PAUSE_MS: u16 = 1000;

/// Число пилотных импульсов стандартного блока по его первому байту (flag).
pub(crate) fn pilot_count(flag: u8) -> u16 {
    if flag < 0x80 {
        PILOT_HEADER
    } else {
        PILOT_DATA
    }
}

/// Собирает импульсы стандартного блока TAP/TZX без паузы.
pub(crate) fn standard_pulses(data: &[u8], pilot_count: u16) -> Vec<u16> {
    let pilot_count = usize::from(pilot_count);
    let mut pulses = Vec::with_capacity(
        pilot_count
            .saturating_add(2)
            .saturating_add(data.len().saturating_mul(16)),
    );
    pulses.resize(pilot_count, PILOT_PULSE);
    pulses.push(SYNC1);
    pulses.push(SYNC2);
    append_data_pulses(&mut pulses, data, BIT0, BIT1, 8);
    pulses
}

/// Добавляет импульсы данных MSB-first.
///
/// В последнем байте передаются только старшие `used_bits` бит; в предыдущих —
/// все 8 бит. Каждый бит кодируется двумя импульсами длины `zero` или `one`.
pub(crate) fn append_data_pulses(
    out: &mut Vec<u16>,
    data: &[u8],
    zero: u16,
    one: u16,
    used_bits: u8,
) {
    let Some((&last, rest)) = data.split_last() else {
        return;
    };
    for &byte in rest {
        append_byte_pulses(out, byte, 8, zero, one);
    }
    append_byte_pulses(out, last, used_bits, zero, one);
}

fn append_byte_pulses(out: &mut Vec<u16>, byte: u8, used_bits: u8, zero: u16, one: u16) {
    let used_bits = used_bits.min(8);
    let first_bit = 8 - used_bits;
    for bit in (first_bit..8).rev() {
        let pulse = if byte & (1u8 << bit) != 0 { one } else { zero };
        out.push(pulse);
        out.push(pulse);
    }
}

/// Разбирает TAP: последовательность блоков `u16 length` + `length` байт.
pub(crate) fn parse(data: &[u8]) -> Result<TapeProgram, TapeError> {
    if data.is_empty() {
        return Err(TapeError::EmptyTap);
    }

    let mut blocks = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let block_offset = pos;
        if data.len() - pos < 2 {
            return Err(TapeError::Truncated { offset: data.len() });
        }
        let len = usize::from(u16::from_le_bytes([data[pos], data[pos + 1]]));
        pos += 2;
        if len == 0 {
            return Err(TapeError::Malformed {
                offset: block_offset,
                message: "нулевая длина блока TAP",
            });
        }
        if data.len() - pos < len {
            return Err(TapeError::Truncated { offset: data.len() });
        }
        let block = &data[pos..pos + len];
        pos += len;

        let pulses = standard_pulses(block, pilot_count(block[0]));
        blocks.push(TapeBlock::Pulses {
            pulses,
            pause_ms: TAP_PAUSE_MS,
        });
    }

    Ok(TapeProgram { blocks })
}

#[cfg(test)]
mod tests {
    use crate::tape::{TapeBlock, TapeError, TapeProgram};

    fn tap_blocks(blocks: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        for block in blocks {
            let len = u16::try_from(block.len()).expect("TAP block too long");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(block);
        }
        out
    }

    #[test]
    fn tap_block_standard_header_and_data_pulses() {
        // TAP: блок [0x00, 0x00] (header flag 0) и блок [0xFF, 0x00] (data flag 0xFF)
        let data = tap_blocks(&[&[0x00, 0x00], &[0xFF, 0x00]]);
        let prog = TapeProgram::parse(&data).unwrap();
        assert_eq!(prog.blocks.len(), 2);
        let TapeBlock::Pulses { pulses, pause_ms } = &prog.blocks[0] else {
            panic!()
        };
        assert_eq!(*pause_ms, 1000);
        assert_eq!(pulses.len(), 8063 + 2 + 2 * 8 * 2);
        assert_eq!(pulses[0], 2168);
        assert_eq!(pulses[8062], 2168);
        assert_eq!((pulses[8063], pulses[8064]), (667, 735));
        assert_eq!(
            &pulses[8065..8073],
            &[855, 855, 855, 855, 855, 855, 855, 855]
        ); // flag 0x00: 8 нулей
        let TapeBlock::Pulses { pulses, .. } = &prog.blocks[1] else {
            panic!()
        };
        assert_eq!(pulses.len(), 3223 + 2 + 2 * 8 * 2); // data flag 0xFF -> 3223
        assert_eq!(
            &pulses[3225..3233],
            &[1710, 1710, 1710, 1710, 1710, 1710, 1710, 1710]
        );
    }

    #[test]
    fn tap_empty_or_zero_block_errors() {
        assert_eq!(TapeProgram::parse(&[]), Err(TapeError::EmptyTap));
        assert!(matches!(
            TapeProgram::parse(&[0x00, 0x00]),
            Err(TapeError::Malformed { offset: 0, .. })
        ));

        // Нулевой блок после корректного: смещение абсолютное.
        let mut data = tap_blocks(&[&[0xFF]]);
        let zero_at = data.len();
        data.extend_from_slice(&[0x00, 0x00]);
        assert!(matches!(
            TapeProgram::parse(&data),
            Err(TapeError::Malformed { offset, .. }) if offset == zero_at
        ));
    }

    #[test]
    fn tap_truncated_header_or_body() {
        assert!(matches!(
            TapeProgram::parse(&[0x01]),
            Err(TapeError::Truncated { offset: 1 })
        ));

        let data = [0x05, 0x00, 0xFF, 0x00, 0x00];
        let end = data.len();
        assert!(matches!(
            TapeProgram::parse(&data),
            Err(TapeError::Truncated { offset }) if offset == end
        ));
    }

    #[test]
    fn tap_bits_are_msb_first() {
        // Блок [0x80]: flag >= 0x80 -> 3223 пилотных импульса; биты 1000_0000.
        let data = tap_blocks(&[&[0x80]]);
        let prog = TapeProgram::parse(&data).unwrap();
        let TapeBlock::Pulses { pulses, .. } = &prog.blocks[0] else {
            panic!()
        };
        assert_eq!(pulses.len(), 3223 + 2 + 16);
        assert_eq!(&pulses[3225..3227], &[1710, 1710]);
        assert!(pulses[3227..3241].iter().all(|&p| p == 855));
    }
}
