//! Разбор подмножества TZX v1.20.

use super::tap::{TSTATES_PER_MS, append_data_pulses, pilot_count, standard_pulses};
use super::{TapeBlock, TapeError, TapeProgram};

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn read_u8(&mut self) -> Result<u8, TapeError> {
        let bytes = self.read_bytes(1)?;
        Ok(bytes[0])
    }

    fn read_u16(&mut self) -> Result<u16, TapeError> {
        let bytes = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn read_i16(&mut self) -> Result<i16, TapeError> {
        let bytes = self.read_bytes(2)?;
        Ok(i16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn read_u24(&mut self) -> Result<u32, TapeError> {
        let bytes = self.read_bytes(3)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]))
    }

    fn read_u32(&mut self) -> Result<u32, TapeError> {
        let bytes = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], TapeError> {
        let Some(end) = self.pos.checked_add(n) else {
            return Err(TapeError::Truncated {
                offset: self.data.len(),
            });
        };
        if end > self.data.len() {
            return Err(TapeError::Truncated {
                offset: self.data.len(),
            });
        }
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }

    fn skip(&mut self, n: usize) -> Result<(), TapeError> {
        self.read_bytes(n).map(|_| ())
    }
}

fn read_duration(reader: &mut Reader<'_>) -> Result<u16, TapeError> {
    let offset = reader.pos;
    let value = reader.read_u16()?;
    if value == 0 {
        return Err(TapeError::Malformed {
            offset,
            message: "нулевая длительность импульса",
        });
    }
    Ok(value)
}

fn read_used_bits(reader: &mut Reader<'_>) -> Result<u8, TapeError> {
    let offset = reader.pos;
    let used_bits = reader.read_u8()?;
    if !(1..=8).contains(&used_bits) {
        return Err(TapeError::Malformed {
            offset,
            message: "недопустимое число используемых битов",
        });
    }
    Ok(used_bits)
}

fn read_data<'a>(reader: &mut Reader<'a>) -> Result<&'a [u8], TapeError> {
    let offset = reader.pos;
    let len = reader.read_u16()? as usize;
    let payload = read_payload(reader, len, offset)?;
    Ok(payload)
}

fn read_data_u24<'a>(reader: &mut Reader<'a>) -> Result<&'a [u8], TapeError> {
    let offset = reader.pos;
    let len = reader.read_u24()? as usize;
    let payload = read_payload(reader, len, offset)?;
    Ok(payload)
}

fn read_payload<'a>(
    reader: &mut Reader<'a>,
    len: usize,
    len_offset: usize,
) -> Result<&'a [u8], TapeError> {
    if len == 0 {
        return Err(TapeError::Malformed {
            offset: len_offset,
            message: "нулевая длина данных блока",
        });
    }
    reader.read_bytes(len)
}

/// Разбирает TZX v1.x в программу блоков.
pub(crate) fn parse(data: &[u8]) -> Result<TapeProgram, TapeError> {
    if data.len() < 10 {
        return Err(TapeError::Truncated { offset: data.len() });
    }
    let mut reader = Reader::new(data);
    let magic = reader.read_bytes(8)?;
    if magic != b"ZXTape!\x1A" {
        return Err(TapeError::Malformed {
            offset: 0,
            message: "неверная сигнатура TZX",
        });
    }
    let major = reader.read_u8()?;
    let minor = reader.read_u8()?;
    if major != 1 {
        return Err(TapeError::InvalidTzxVersion { major, minor });
    }

    let mut blocks = Vec::new();
    let mut jumps: Vec<(usize, i16, usize)> = Vec::new();
    let mut loop_start: Option<(usize, usize)> = None;

    while !reader.is_empty() {
        let block_offset = reader.pos;
        let id = reader.read_u8()?;
        match id {
            0x10 => {
                let pause_ms = reader.read_u16()?;
                let payload = read_data(&mut reader)?;
                let pulses = standard_pulses(payload, pilot_count(payload[0]));
                blocks.push(TapeBlock::Pulses { pulses, pause_ms });
            }
            0x11 => {
                let pilot = read_duration(&mut reader)?;
                let sync1 = read_duration(&mut reader)?;
                let sync2 = read_duration(&mut reader)?;
                let zero = read_duration(&mut reader)?;
                let one = read_duration(&mut reader)?;
                let pilot_count = reader.read_u16()?;
                let used_bits = read_used_bits(&mut reader)?;
                let pause_ms = reader.read_u16()?;
                let payload = read_data_u24(&mut reader)?;
                let pilot_count = usize::from(pilot_count);
                let mut pulses = Vec::with_capacity(
                    pilot_count
                        .saturating_add(2)
                        .saturating_add(payload.len().saturating_mul(16)),
                );
                pulses.resize(pilot_count, pilot);
                pulses.push(sync1);
                pulses.push(sync2);
                append_data_pulses(&mut pulses, payload, zero, one, used_bits);
                blocks.push(TapeBlock::Pulses { pulses, pause_ms });
            }
            0x12 => {
                let pulse_len = read_duration(&mut reader)?;
                let count = reader.read_u16()?;
                let pulses = vec![pulse_len; usize::from(count)];
                blocks.push(TapeBlock::Pulses {
                    pulses,
                    pause_ms: 0,
                });
            }
            0x13 => {
                let count = usize::from(reader.read_u8()?);
                let mut pulses = Vec::with_capacity(count);
                for _ in 0..count {
                    pulses.push(read_duration(&mut reader)?);
                }
                blocks.push(TapeBlock::Pulses {
                    pulses,
                    pause_ms: 0,
                });
            }
            0x14 => {
                let zero = read_duration(&mut reader)?;
                let one = read_duration(&mut reader)?;
                let used_bits = read_used_bits(&mut reader)?;
                let pause_ms = reader.read_u16()?;
                let payload = read_data_u24(&mut reader)?;
                let mut pulses = Vec::with_capacity(payload.len().saturating_mul(16));
                append_data_pulses(&mut pulses, payload, zero, one, used_bits);
                blocks.push(TapeBlock::Pulses { pulses, pause_ms });
            }
            0x20 => {
                let pause_ms = reader.read_u16()?;
                if pause_ms == 0 {
                    blocks.push(TapeBlock::Stop);
                } else {
                    blocks.push(TapeBlock::Pause {
                        tstates: u64::from(pause_ms) * TSTATES_PER_MS,
                    });
                }
            }
            0x21 => {
                let len = usize::from(reader.read_u8()?);
                reader.skip(len)?;
                blocks.push(TapeBlock::Nop);
            }
            0x22 => blocks.push(TapeBlock::Nop),
            0x23 => {
                let rel = reader.read_i16()?;
                let index = blocks.len();
                blocks.push(TapeBlock::Jump { target: 0 });
                jumps.push((index, rel, block_offset));
            }
            0x24 => {
                if loop_start.is_some() {
                    return Err(TapeError::InvalidControlFlow {
                        offset: block_offset,
                    });
                }
                let count = reader.read_u16()?;
                if count == 0 {
                    return Err(TapeError::InvalidControlFlow {
                        offset: block_offset,
                    });
                }
                loop_start = Some((blocks.len(), block_offset));
                blocks.push(TapeBlock::LoopStart { count });
            }
            0x25 => {
                let Some((start, _)) = loop_start.take() else {
                    return Err(TapeError::InvalidControlFlow {
                        offset: block_offset,
                    });
                };
                blocks.push(TapeBlock::LoopEnd { target: start });
            }
            0x2A => {
                let len = reader.read_u32()? as usize;
                reader.skip(len)?;
                blocks.push(TapeBlock::Stop);
            }
            0x30 => {
                let len = usize::from(reader.read_u8()?);
                reader.skip(len)?;
                blocks.push(TapeBlock::Nop);
            }
            0x31 => {
                let _time = reader.read_u8()?;
                let len = usize::from(reader.read_u8()?);
                reader.skip(len)?;
                blocks.push(TapeBlock::Nop);
            }
            0x32 => {
                let len = usize::from(reader.read_u16()?);
                reader.skip(len)?;
                blocks.push(TapeBlock::Nop);
            }
            0x33 => {
                let count = usize::from(reader.read_u8()?);
                reader.skip(count * 3)?;
                blocks.push(TapeBlock::Nop);
            }
            0x35 => {
                reader.skip(10)?;
                let len = reader.read_u32()? as usize;
                reader.skip(len)?;
                blocks.push(TapeBlock::Nop);
            }
            0x5A => {
                reader.skip(9)?;
                blocks.push(TapeBlock::Nop);
            }
            _ => {
                return Err(TapeError::UnsupportedBlock {
                    id,
                    offset: block_offset,
                });
            }
        }
    }

    if let Some((_, offset)) = loop_start {
        return Err(TapeError::InvalidControlFlow { offset });
    }

    for (index, rel, offset) in jumps {
        let target = if rel == 0 {
            None
        } else {
            index.checked_add_signed(isize::from(rel))
        };
        let Some(target) = target else {
            return Err(TapeError::InvalidControlFlow { offset });
        };
        if target >= blocks.len() {
            return Err(TapeError::InvalidControlFlow { offset });
        }
        blocks[index] = TapeBlock::Jump { target };
    }

    Ok(TapeProgram { blocks })
}

#[cfg(test)]
mod tests {
    use crate::tape::{TapeBlock, TapeError, TapeProgram};

    fn u16le(v: u16) -> [u8; 2] {
        v.to_le_bytes()
    }

    fn u24le(v: u32) -> [u8; 3] {
        let b = v.to_le_bytes();
        [b[0], b[1], b[2]]
    }

    fn u32le(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn i16le(v: i16) -> [u8; 2] {
        v.to_le_bytes()
    }

    fn tzx_header(major: u8, minor: u8) -> Vec<u8> {
        let mut out = b"ZXTape!\x1A".to_vec();
        out.push(major);
        out.push(minor);
        out
    }

    fn tzx_with_blocks(blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = tzx_header(1, 20);
        for block in blocks {
            out.extend_from_slice(block);
        }
        out
    }

    fn block_10(pause_ms: u16, data: &[u8]) -> Vec<u8> {
        let mut b = vec![0x10];
        b.extend(u16le(pause_ms));
        b.extend(u16le(u16::try_from(data.len()).unwrap()));
        b.extend_from_slice(data);
        b
    }

    fn turbo_block(header: [u16; 6], used_bits: u8, pause_ms: u16, data: &[u8]) -> Vec<u8> {
        let [pilot, sync1, sync2, zero, one, pilot_count] = header;
        let mut b = vec![0x11];
        b.extend(u16le(pilot));
        b.extend(u16le(sync1));
        b.extend(u16le(sync2));
        b.extend(u16le(zero));
        b.extend(u16le(one));
        b.extend(u16le(pilot_count));
        b.push(used_bits);
        b.extend(u16le(pause_ms));
        b.extend(u24le(u32::try_from(data.len()).unwrap()));
        b.extend_from_slice(data);
        b
    }

    fn pure_data_block(zero: u16, one: u16, used_bits: u8, pause_ms: u16, data: &[u8]) -> Vec<u8> {
        let mut b = vec![0x14];
        b.extend(u16le(zero));
        b.extend(u16le(one));
        b.push(used_bits);
        b.extend(u16le(pause_ms));
        b.extend(u24le(u32::try_from(data.len()).unwrap()));
        b.extend_from_slice(data);
        b
    }

    fn jump_block(rel: i16) -> Vec<u8> {
        let mut b = vec![0x23];
        b.extend(i16le(rel));
        b
    }

    fn loop_start_block(count: u16) -> Vec<u8> {
        let mut b = vec![0x24];
        b.extend(u16le(count));
        b
    }

    fn assert_truncated(tzx: &[u8]) {
        assert_eq!(
            TapeProgram::parse(tzx),
            Err(TapeError::Truncated { offset: tzx.len() }),
            "tzx len {}",
            tzx.len()
        );
    }

    #[test]
    fn tzx_standard_and_turbo_pulses_and_used_bits() {
        let std_block = block_10(1000, &[0xFF]);
        let turbo = turbo_block([100, 20, 30, 4, 8, 3], 3, 0, &[0b1010_0000]);

        let tzx = tzx_with_blocks(&[std_block, turbo]);
        let prog = TapeProgram::parse(&tzx).unwrap();
        assert_eq!(prog.blocks.len(), 2);

        let TapeBlock::Pulses { pulses, pause_ms } = &prog.blocks[0] else {
            panic!()
        };
        assert_eq!(*pause_ms, 1000);
        assert_eq!(pulses.len(), 3223 + 2 + 16);
        assert!(pulses[..3223].iter().all(|&p| p == 2168));
        assert_eq!((pulses[3223], pulses[3224]), (667, 735));
        assert!(pulses[3225..].iter().all(|&p| p == 1710));

        let TapeBlock::Pulses { pulses, pause_ms } = &prog.blocks[1] else {
            panic!()
        };
        assert_eq!(*pause_ms, 0);
        assert_eq!(
            pulses.as_slice(),
            &[100u16, 100, 100, 20, 30, 8, 8, 4, 4, 8, 8][..]
        );

        // 0x10 с заголовочным flag < 0x80 использует 8063 пилотных импульса.
        let header_tzx = tzx_with_blocks(&[block_10(0, &[0x00, 0x00])]);
        let prog = TapeProgram::parse(&header_tzx).unwrap();
        let TapeBlock::Pulses { pulses, pause_ms } = &prog.blocks[0] else {
            panic!()
        };
        assert_eq!(*pause_ms, 0);
        assert_eq!(pulses.len(), 8063 + 2 + 2 * 8 * 2);
        assert!(pulses[..8063].iter().all(|&p| p == 2168));
        assert_eq!((pulses[8063], pulses[8064]), (667, 735));
    }

    #[test]
    fn tzx_turbo_used_bits_applies_only_to_last_byte() {
        let turbo = turbo_block([100, 20, 30, 4, 8, 1], 3, 0, &[0x80, 0b1010_0000]);
        let tzx = tzx_with_blocks(&[turbo]);
        let prog = TapeProgram::parse(&tzx).unwrap();
        let TapeBlock::Pulses { pulses, .. } = &prog.blocks[0] else {
            panic!()
        };
        // 1 пилот + sync1 + sync2 + первый байт (8 бит) + последний байт (3 бита).
        assert_eq!(pulses.len(), 1 + 2 + 2 * 8 + 2 * 3);
        assert_eq!(&pulses[..3], &[100, 20, 30]);
        assert_eq!(&pulses[3..5], &[8, 8]); // бит 7 первого байта = 1
        assert!(pulses[5..19].iter().all(|&p| p == 4)); // остальные 7 нулей
        assert_eq!(&pulses[19..25], &[8, 8, 4, 4, 8, 8]); // 1,0,1 последнего байта
    }

    #[test]
    fn tzx_tone_sequence_pause_and_metadata_skip() {
        let tone = {
            let mut b = vec![0x12];
            b.extend(u16le(5));
            b.extend(u16le(4));
            b
        };
        let sequence = {
            let mut b = vec![0x13, 0x02];
            b.extend(u16le(7));
            b.extend(u16le(9));
            b
        };
        let pure_data = pure_data_block(2, 3, 8, 250, &[0x01]);
        let pause = {
            let mut b = vec![0x20];
            b.extend(u16le(10));
            b
        };
        let stop_pause = vec![0x20, 0x00, 0x00];
        let group_start = vec![0x21, 0x02, b'a', b'b'];
        let group_end = vec![0x22];
        let text = vec![0x30, 0x03, b'a', b'b', b'c'];
        let message = vec![0x31, 0x05, 0x04, b'm', b's', b'g', b'!'];
        let archive = {
            let mut b = vec![0x32];
            b.extend(u16le(3));
            b.extend_from_slice(b"arc");
            b
        };
        let hardware = vec![0x33, 0x02, 1, 2, 3, 4, 5, 6];
        let custom = {
            let mut b = vec![0x35];
            b.extend_from_slice(b"0123456789");
            b.extend(u32le(4));
            b.extend_from_slice(b"cust");
            b
        };
        let glue = vec![0x5A, 1, 2, 3, 4, 5, 6, 7, 8, 9];
        let stop_48k = {
            let mut b = vec![0x2A];
            b.extend(u32le(0));
            b
        };

        let tzx = tzx_with_blocks(&[
            tone,
            sequence,
            pure_data,
            pause,
            stop_pause,
            group_start,
            group_end,
            text,
            message,
            archive,
            hardware,
            custom,
            glue,
            stop_48k,
        ]);
        let prog = TapeProgram::parse(&tzx).unwrap();
        assert_eq!(prog.blocks.len(), 14);
        assert_eq!(
            prog.blocks[0],
            TapeBlock::Pulses {
                pulses: vec![5, 5, 5, 5],
                pause_ms: 0,
            }
        );
        assert_eq!(
            prog.blocks[1],
            TapeBlock::Pulses {
                pulses: vec![7, 9],
                pause_ms: 0,
            }
        );
        // data=0x01 MSB-first: 7 нулей (14 импульсов по 2) и 1 единица (2 по 3).
        let mut expected = vec![2u16; 14];
        expected.extend([3u16; 2]);
        assert_eq!(
            prog.blocks[2],
            TapeBlock::Pulses {
                pulses: expected,
                pause_ms: 250,
            }
        );
        assert_eq!(prog.blocks[3], TapeBlock::Pause { tstates: 35_000 });
        assert_eq!(prog.blocks[4], TapeBlock::Stop);
        for (offset, block) in prog.blocks[5..13].iter().enumerate() {
            assert_eq!(*block, TapeBlock::Nop, "block {}", 5 + offset);
        }
        assert_eq!(prog.blocks[13], TapeBlock::Stop);
    }

    #[test]
    fn tzx_stop_in_48k_skips_body() {
        let stop = {
            let mut b = vec![0x2A];
            b.extend(u32le(3));
            b.extend_from_slice(b"abc");
            b
        };
        let after = vec![0x22];
        let tzx = tzx_with_blocks(&[stop, after]);
        let prog = TapeProgram::parse(&tzx).unwrap();
        assert_eq!(prog.blocks, vec![TapeBlock::Stop, TapeBlock::Nop]);
    }

    #[test]
    fn tzx_jump_and_loop_targets_count_all_blocks() {
        let tzx = tzx_with_blocks(&[
            block_10(0, &[0x00]),
            vec![0x21, 0x02, b'a', b'b'],
            jump_block(-2),
            loop_start_block(3),
            {
                let mut b = vec![0x20];
                b.extend(u16le(5));
                b
            },
            vec![0x25],
            jump_block(1),
            vec![0x22],
        ]);
        let prog = TapeProgram::parse(&tzx).unwrap();
        assert_eq!(prog.blocks.len(), 8);
        assert!(matches!(prog.blocks[0], TapeBlock::Pulses { .. }));
        assert_eq!(prog.blocks[1], TapeBlock::Nop);
        assert_eq!(prog.blocks[2], TapeBlock::Jump { target: 0 });
        assert_eq!(prog.blocks[3], TapeBlock::LoopStart { count: 3 });
        assert_eq!(prog.blocks[4], TapeBlock::Pause { tstates: 17_500 });
        assert_eq!(prog.blocks[5], TapeBlock::LoopEnd { target: 3 });
        assert_eq!(prog.blocks[6], TapeBlock::Jump { target: 7 });
        assert_eq!(prog.blocks[7], TapeBlock::Nop);
    }

    #[test]
    fn tzx_errors_are_explicit() {
        // Плохая версия TZX.
        let bad_version = {
            let mut data = tzx_header(2, 5);
            data.push(0x22);
            data
        };
        assert_eq!(
            TapeProgram::parse(&bad_version),
            Err(TapeError::InvalidTzxVersion { major: 2, minor: 5 })
        );

        // Неизвестный и явно неподдерживаемые блоки.
        for id in [
            0x99u8, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x26, 0x27, 0x28, 0x2B, 0x40,
        ] {
            let data = tzx_with_blocks(&[vec![id]]);
            assert_eq!(
                TapeProgram::parse(&data),
                Err(TapeError::UnsupportedBlock { id, offset: 10 })
            );
        }

        // Обрезка в каждом разбираемом поле.
        let truncated_cases = [
            tzx_with_blocks(&[vec![0x10, 0x00]]),
            tzx_with_blocks(&[vec![0x10, 0x00, 0x00, 0x02, 0x00, 0xFF]]),
            tzx_with_blocks(&[vec![0x11, 0x01, 0x00]]),
            tzx_with_blocks(&[vec![
                0x11, 0x64, 0x00, 0x14, 0x00, 0x1E, 0x00, 0x04, 0x00, 0x08, 0x00, 0x01, 0x00, 0x08,
                0x00, 0x00, 0x01, 0x00, 0x00,
            ]]),
            tzx_with_blocks(&[vec![0x12, 0x05, 0x00, 0x02]]),
            tzx_with_blocks(&[vec![0x13, 0x02, 0x07, 0x00, 0x09]]),
            tzx_with_blocks(&[vec![
                0x14, 0x02, 0x00, 0x03, 0x00, 0x08, 0xFA, 0x00, 0x01, 0x00,
            ]]),
            tzx_with_blocks(&[vec![0x2A, 0x00, 0x01]]),
            tzx_with_blocks(&[vec![0x2A, 0x02, 0x00, 0x00, 0x00, b'a']]),
            tzx_with_blocks(&[vec![0x32, 0x03, 0x00, b'a']]),
            tzx_with_blocks(&[vec![0x35]]),
            tzx_with_blocks(&[vec![
                0x35, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0x02, 0x00, 0x00, 0x00, b'a',
            ]]),
            tzx_with_blocks(&[vec![0x5A, 1, 2, 3, 4, 5, 6, 7, 8]]),
            tzx_with_blocks(&[vec![0x30, 0x03, b'a']]),
            tzx_with_blocks(&[vec![0x31, 0x05, 0x03, b'a']]),
            tzx_with_blocks(&[vec![0x33, 0x02, 1, 2, 3, 4, 5]]),
        ];
        for case in &truncated_cases {
            assert_truncated(case);
        }

        // used_bits вне 1..=8.
        for used_bits in [0u8, 9] {
            let turbo =
                tzx_with_blocks(&[turbo_block([100, 20, 30, 4, 8, 3], used_bits, 0, &[0xFF])]);
            assert!(matches!(
                TapeProgram::parse(&turbo),
                Err(TapeError::Malformed { offset: 23, .. })
            ));
            let pure = tzx_with_blocks(&[pure_data_block(2, 3, used_bits, 0, &[0xFF])]);
            assert!(matches!(
                TapeProgram::parse(&pure),
                Err(TapeError::Malformed { offset: 15, .. })
            ));
        }

        // Нулевые длительности импульсов.
        for field in 0..5 {
            let mut header = [100u16, 20, 30, 4, 8, 3];
            header[field] = 0;
            let data = tzx_with_blocks(&[turbo_block(header, 8, 0, &[0xFF])]);
            let expected = 10 + 1 + field * 2;
            assert!(
                matches!(
                    TapeProgram::parse(&data),
                    Err(TapeError::Malformed { offset, .. }) if offset == expected
                ),
                "field {field}"
            );
        }
        let zero_tone = tzx_with_blocks(&[vec![0x12, 0x00, 0x00, 0x04, 0x00]]);
        assert!(matches!(
            TapeProgram::parse(&zero_tone),
            Err(TapeError::Malformed { offset: 11, .. })
        ));
        let zero_seq = tzx_with_blocks(&[vec![0x13, 0x02, 0x07, 0x00, 0x00, 0x00]]);
        assert!(matches!(
            TapeProgram::parse(&zero_seq),
            Err(TapeError::Malformed { offset: 14, .. })
        ));
        for (zero, one, offset) in [(0u16, 3u16, 11usize), (2, 0, 13)] {
            let data = tzx_with_blocks(&[pure_data_block(zero, one, 8, 0, &[0xFF])]);
            assert!(matches!(
                TapeProgram::parse(&data),
                Err(TapeError::Malformed { offset: got, .. }) if got == offset
            ));
        }

        // Нулевая длина данных.
        let zero_len_10 = tzx_with_blocks(&[block_10(0, &[])]);
        assert!(matches!(
            TapeProgram::parse(&zero_len_10),
            Err(TapeError::Malformed { offset: 13, .. })
        ));
        let zero_len_11 = tzx_with_blocks(&[turbo_block([100, 20, 30, 4, 8, 3], 8, 0, &[])]);
        assert!(matches!(
            TapeProgram::parse(&zero_len_11),
            Err(TapeError::Malformed { offset: 26, .. })
        ));
        let zero_len_14 = tzx_with_blocks(&[pure_data_block(2, 3, 8, 0, &[])]);
        assert!(matches!(
            TapeProgram::parse(&zero_len_14),
            Err(TapeError::Malformed { offset: 18, .. })
        ));

        // Jump: rel=0 и выход за границы.
        for invalid_jump in [jump_block(0), jump_block(1), jump_block(-1), jump_block(-2)] {
            let data = tzx_with_blocks(&[invalid_jump]);
            assert!(
                matches!(
                    TapeProgram::parse(&data),
                    Err(TapeError::InvalidControlFlow { offset: 10 })
                ),
                "jump must be rejected"
            );
        }
        let jump_past_end = tzx_with_blocks(&[jump_block(2), vec![0x22]]);
        assert!(matches!(
            TapeProgram::parse(&jump_past_end),
            Err(TapeError::InvalidControlFlow { offset: 10 })
        ));

        // Циклы: вложенные, непарные и count=0.
        let nested = tzx_with_blocks(&[
            loop_start_block(2),
            loop_start_block(2),
            vec![0x25],
            vec![0x25],
        ]);
        assert_eq!(
            TapeProgram::parse(&nested),
            Err(TapeError::InvalidControlFlow { offset: 13 })
        );
        let extra_end = tzx_with_blocks(&[vec![0x25]]);
        assert_eq!(
            TapeProgram::parse(&extra_end),
            Err(TapeError::InvalidControlFlow { offset: 10 })
        );
        let unclosed = tzx_with_blocks(&[loop_start_block(2)]);
        assert_eq!(
            TapeProgram::parse(&unclosed),
            Err(TapeError::InvalidControlFlow { offset: 10 })
        );
        let zero_count = tzx_with_blocks(&[loop_start_block(0)]);
        assert_eq!(
            TapeProgram::parse(&zero_count),
            Err(TapeError::InvalidControlFlow { offset: 10 })
        );
    }
}
