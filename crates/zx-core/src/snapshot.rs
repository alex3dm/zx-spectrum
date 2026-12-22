//! Разбор снапшотов ZX Spectrum 48K (SNA и Z80) в готовое состояние машины.

use std::fmt;

use crate::cpu::Cpu;
use crate::memory::{RAM_SIZE, ROM_SIZE};

const SNA_HEADER_LEN: usize = 27;
const SNA_LEN: usize = SNA_HEADER_LEN + RAM_SIZE;
const Z80_HEADER_LEN: usize = 30;
const Z80_EXT_HEADER_LEN: usize = Z80_HEADER_LEN + 2;
const Z80_PAGE_SIZE: usize = 0x4000;
const Z80_RAW_PAGE_LEN: u16 = 0xFFFF;
const Z80_V2_EXTENSION_LEN: u16 = 23;
const Z80_V3_EXTENSION_LEN: u16 = 54;
const Z80_V3_MGT_EXTENSION_LEN: u16 = 55;
/// Режим железа SamRam в формате Z80 (для v1 — бит 4 flags).
const HARDWARE_MODE_SAMRAM: u8 = 2;

/// Формат снапшота.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotFormat {
    /// SNA 48K.
    Sna,
    /// Z80 v1/v2/v3.
    Z80,
}

/// Ошибки разбора снапшота SNA/Z80.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SnapshotError {
    /// Файл SNA не имеет длины 49 179 байт.
    InvalidSnaLength {
        /// Фактическая длина файла в байтах.
        got: usize,
    },
    /// Данные снапшота обрываются.
    Truncated {
        /// Требуемая длина в байтах.
        needed: usize,
        /// Фактическая длина в байтах.
        got: usize,
    },
    /// Версия формата Z80 не поддерживается.
    UnsupportedZ80Version {
        /// Длина расширенного заголовка (поле `ext_len`).
        extension_length: u16,
    },
    /// Режим железа не поддерживается (поддерживается только 48K).
    UnsupportedHardware {
        /// Режим железа из заголовка.
        mode: u8,
    },
    /// Режим прерываний не поддерживается.
    UnsupportedInterruptMode {
        /// Режим прерываний (допустимы 0..=2).
        im: u8,
    },
    /// Повреждённые сжатые данные.
    InvalidCompression,
    /// Страница памяти повторяется.
    DuplicatePage {
        /// Номер повторяющейся страницы.
        page: u8,
    },
    /// Отсутствует обязательная страница памяти.
    MissingPage {
        /// Номер отсутствующей страницы.
        page: u8,
    },
    /// Страница памяти не поддерживается.
    UnsupportedPage {
        /// Номер неподдерживаемой страницы.
        page: u8,
    },
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SnapshotError::InvalidSnaLength { got } => {
                write!(
                    f,
                    "неверная длина SNA: ожидалось 49179 байт, получено {got}"
                )
            }
            SnapshotError::Truncated { needed, got } => {
                write!(
                    f,
                    "усечённые данные снапшота: нужно {needed} байт, получено {got}"
                )
            }
            SnapshotError::UnsupportedZ80Version { extension_length } => {
                write!(
                    f,
                    "неподдерживаемая версия Z80 (длина расширения {extension_length})"
                )
            }
            SnapshotError::UnsupportedHardware { mode } => {
                write!(f, "неподдерживаемый режим железа {mode}")
            }
            SnapshotError::UnsupportedInterruptMode { im } => {
                write!(f, "неподдерживаемый режим прерываний {im}")
            }
            SnapshotError::InvalidCompression => write!(f, "повреждённые сжатые данные"),
            SnapshotError::DuplicatePage { page } => {
                write!(f, "повторяющаяся страница памяти {page}")
            }
            SnapshotError::MissingPage { page } => {
                write!(f, "отсутствует страница памяти {page}")
            }
            SnapshotError::UnsupportedPage { page } => {
                write!(f, "неподдерживаемая страница памяти {page}")
            }
        }
    }
}

impl std::error::Error for SnapshotError {}

/// Разобранное состояние снапшота: процессор, ОЗУ и бордюр.
pub(crate) struct Snapshot {
    pub(crate) cpu: Cpu,
    pub(crate) ram: Box<[u8; RAM_SIZE]>,
    pub(crate) border: u8,
}

impl fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Snapshot")
            .field("pc", &self.cpu.pc)
            .field("sp", &self.cpu.sp)
            .field("border", &self.border)
            .finish_non_exhaustive()
    }
}

/// Разбирает снапшот в указанном формате (или определяет формат по длине).
pub(crate) fn parse_snapshot(
    data: &[u8],
    format: Option<SnapshotFormat>,
    rom: &[u8; ROM_SIZE],
) -> Result<Snapshot, SnapshotError> {
    let format = format.unwrap_or(if data.len() == SNA_LEN {
        SnapshotFormat::Sna
    } else {
        SnapshotFormat::Z80
    });
    match format {
        SnapshotFormat::Sna => parse_sna(data, rom),
        SnapshotFormat::Z80 => parse_z80(data),
    }
}

fn parse_sna(data: &[u8], rom: &[u8; ROM_SIZE]) -> Result<Snapshot, SnapshotError> {
    if data.len() != SNA_LEN {
        return Err(SnapshotError::InvalidSnaLength { got: data.len() });
    }
    let hdr = &data[..SNA_HEADER_LEN];
    let im = hdr[25];
    if im > 2 {
        return Err(SnapshotError::UnsupportedInterruptMode { im });
    }
    let mut ram = Box::new([0u8; RAM_SIZE]);
    ram.copy_from_slice(&data[SNA_HEADER_LEN..]);
    let sp_raw = u16::from_le_bytes([hdr[23], hdr[24]]);
    let pc = read_word(rom, &ram, sp_raw);
    let iff2 = hdr[19] & 0x04 != 0;
    let cpu = Cpu {
        a: hdr[22],
        f: hdr[21],
        b: hdr[14],
        c: hdr[13],
        d: hdr[12],
        e: hdr[11],
        h: hdr[10],
        l: hdr[9],
        a_alt: hdr[8],
        f_alt: hdr[7],
        b_alt: hdr[6],
        c_alt: hdr[5],
        d_alt: hdr[4],
        e_alt: hdr[3],
        h_alt: hdr[2],
        l_alt: hdr[1],
        ix: u16::from_le_bytes([hdr[17], hdr[18]]),
        iy: u16::from_le_bytes([hdr[15], hdr[16]]),
        sp: sp_raw.wrapping_add(2),
        pc,
        i: hdr[0],
        r: hdr[20],
        iff1: iff2,
        iff2,
        im,
        wz: 0,
        halted: false,
        ei_delay: false,
        nmi_pending: false,
        q: false,
        tstates: 0,
    };
    Ok(Snapshot {
        cpu,
        ram,
        border: hdr[26] & 0x07,
    })
}

fn read_byte(rom: &[u8; ROM_SIZE], ram: &[u8; RAM_SIZE], addr: u16) -> u8 {
    if addr < 0x4000 {
        rom[addr as usize]
    } else {
        ram[addr as usize - 0x4000]
    }
}

fn read_word(rom: &[u8; ROM_SIZE], ram: &[u8; RAM_SIZE], addr: u16) -> u16 {
    let lo = read_byte(rom, ram, addr);
    let hi = read_byte(rom, ram, addr.wrapping_add(1));
    u16::from_le_bytes([lo, hi])
}

fn parse_z80(data: &[u8]) -> Result<Snapshot, SnapshotError> {
    if data.len() < Z80_HEADER_LEN {
        return Err(SnapshotError::Truncated {
            needed: Z80_HEADER_LEN,
            got: data.len(),
        });
    }
    let pc = u16::from_le_bytes([data[6], data[7]]);
    if pc == 0 {
        if data.len() < Z80_EXT_HEADER_LEN {
            return Err(SnapshotError::Truncated {
                needed: Z80_EXT_HEADER_LEN,
                got: data.len(),
            });
        }
        let extension_length = u16::from_le_bytes([data[Z80_HEADER_LEN], data[Z80_HEADER_LEN + 1]]);
        if !matches!(
            extension_length,
            Z80_V2_EXTENSION_LEN | Z80_V3_EXTENSION_LEN | Z80_V3_MGT_EXTENSION_LEN
        ) {
            return Err(SnapshotError::UnsupportedZ80Version { extension_length });
        }
        return parse_z80_v2_v3(data, extension_length);
    }
    parse_z80_v1(data)
}

fn normalize_z80_flags(flags: u8) -> u8 {
    if flags == 0xFF { 1 } else { flags }
}

fn z80_border_and_r(hdr: &[u8], flags: u8) -> (u8, u8) {
    let border = (flags >> 1) & 0x07;
    let r = (hdr[11] & 0x7F) | ((flags & 0x01) << 7);
    (border, r)
}

fn z80_interrupt_mode(hdr: &[u8]) -> Result<u8, SnapshotError> {
    let im = hdr[29] & 0x03;
    if im > 2 {
        Err(SnapshotError::UnsupportedInterruptMode { im })
    } else {
        Ok(im)
    }
}

fn z80_cpu(hdr: &[u8], pc: u16, im: u8, r: u8) -> Cpu {
    Cpu {
        a: hdr[0],
        f: hdr[1],
        b: hdr[3],
        c: hdr[2],
        d: hdr[14],
        e: hdr[13],
        h: hdr[5],
        l: hdr[4],
        a_alt: hdr[21],
        f_alt: hdr[22],
        b_alt: hdr[16],
        c_alt: hdr[15],
        d_alt: hdr[18],
        e_alt: hdr[17],
        h_alt: hdr[20],
        l_alt: hdr[19],
        ix: u16::from_le_bytes([hdr[25], hdr[26]]),
        iy: u16::from_le_bytes([hdr[23], hdr[24]]),
        sp: u16::from_le_bytes([hdr[8], hdr[9]]),
        pc,
        i: hdr[10],
        r,
        iff1: hdr[27] != 0,
        iff2: hdr[28] != 0,
        im,
        wz: 0,
        halted: false,
        ei_delay: false,
        nmi_pending: false,
        q: false,
        tstates: 0,
    }
}

fn parse_z80_v1(data: &[u8]) -> Result<Snapshot, SnapshotError> {
    let hdr = &data[..Z80_HEADER_LEN];
    let flags = normalize_z80_flags(hdr[12]);
    if flags & 0x10 != 0 {
        return Err(SnapshotError::UnsupportedHardware {
            mode: HARDWARE_MODE_SAMRAM,
        });
    }
    let im = z80_interrupt_mode(hdr)?;
    let compressed = flags & 0x20 != 0;
    let ram = if compressed {
        decompress_v1(data)?
    } else {
        let needed = Z80_HEADER_LEN + RAM_SIZE;
        if data.len() < needed {
            return Err(SnapshotError::Truncated {
                needed,
                got: data.len(),
            });
        }
        let mut ram = Box::new([0u8; RAM_SIZE]);
        ram.copy_from_slice(&data[Z80_HEADER_LEN..needed]);
        ram
    };
    let (border, r) = z80_border_and_r(hdr, flags);
    let pc = u16::from_le_bytes([hdr[6], hdr[7]]);
    let cpu = z80_cpu(hdr, pc, im, r);
    Ok(Snapshot { cpu, ram, border })
}

fn parse_z80_v2_v3(data: &[u8], extension_length: u16) -> Result<Snapshot, SnapshotError> {
    let header_len = Z80_EXT_HEADER_LEN + usize::from(extension_length);
    if data.len() < header_len {
        return Err(SnapshotError::Truncated {
            needed: header_len,
            got: data.len(),
        });
    }
    let hardware = data[34];
    if hardware != 0 || data[37] & 0x80 != 0 {
        return Err(SnapshotError::UnsupportedHardware { mode: hardware });
    }
    let hdr = &data[..Z80_HEADER_LEN];
    let flags = normalize_z80_flags(hdr[12]);
    let im = z80_interrupt_mode(hdr)?;
    let (border, r) = z80_border_and_r(hdr, flags);
    let pc = u16::from_le_bytes([data[32], data[33]]);
    let ram = parse_z80_v2_pages(data, header_len)?;
    Ok(Snapshot {
        cpu: z80_cpu(hdr, pc, im, r),
        ram,
        border,
    })
}

fn parse_z80_v2_pages(data: &[u8], mut pos: usize) -> Result<Box<[u8; RAM_SIZE]>, SnapshotError> {
    let mut ram = Box::new([0u8; RAM_SIZE]);
    let mut seen = [false; 3];
    while pos < data.len() {
        if data.len() - pos < 3 {
            return Err(SnapshotError::Truncated {
                needed: pos + 3,
                got: data.len(),
            });
        }
        let len = u16::from_le_bytes([data[pos], data[pos + 1]]);
        let page = data[pos + 2];
        pos += 3;
        let (slot, offset) = match page {
            8 => (0, 0),
            4 => (1, Z80_PAGE_SIZE),
            5 => (2, 2 * Z80_PAGE_SIZE),
            _ => return Err(SnapshotError::UnsupportedPage { page }),
        };
        if seen[slot] {
            return Err(SnapshotError::DuplicatePage { page });
        }
        seen[slot] = true;
        if len == Z80_RAW_PAGE_LEN {
            let needed = pos + Z80_PAGE_SIZE;
            if data.len() < needed {
                return Err(SnapshotError::Truncated {
                    needed,
                    got: data.len(),
                });
            }
            ram[offset..offset + Z80_PAGE_SIZE].copy_from_slice(&data[pos..needed]);
            pos = needed;
        } else {
            let needed = pos + usize::from(len);
            if data.len() < needed {
                return Err(SnapshotError::Truncated {
                    needed,
                    got: data.len(),
                });
            }
            let page_ram = decompress_page(&data[pos..needed], Z80_PAGE_SIZE)?;
            ram[offset..offset + Z80_PAGE_SIZE].copy_from_slice(&page_ram);
            pos = needed;
        }
    }
    for (slot, page) in [8u8, 4, 5].into_iter().enumerate() {
        if !seen[slot] {
            return Err(SnapshotError::MissingPage { page });
        }
    }
    Ok(ram)
}

/// Распаковывает сжатую страницу Z80 v2/v3 (RLE без завершающего маркера)
/// ровно в `expected` байт.
fn decompress_page(data: &[u8], expected: usize) -> Result<Vec<u8>, SnapshotError> {
    let mut out = Vec::with_capacity(expected);
    let mut pos = 0usize;
    while pos < data.len() {
        if data[pos] == 0xED && data.get(pos + 1) == Some(&0xED) {
            if data.len() - pos < 4 {
                return Err(SnapshotError::InvalidCompression);
            }
            let count = usize::from(data[pos + 2]);
            let value = data[pos + 3];
            if count == 0 || out.len() + count > expected {
                return Err(SnapshotError::InvalidCompression);
            }
            out.resize(out.len() + count, value);
            pos += 4;
        } else {
            if out.len() >= expected {
                return Err(SnapshotError::InvalidCompression);
            }
            out.push(data[pos]);
            pos += 1;
        }
    }
    if out.len() != expected {
        return Err(SnapshotError::InvalidCompression);
    }
    Ok(out)
}

/// Распаковывает сжатую ОЗУ Z80 v1 (после 30-байтного заголовка `data`).
///
/// Формат: `ED ED xx yy` — байт `yy` повторён `xx` раз (1..=255);
/// одиночный `ED` без следующего `ED` — литерал; маркер `00 ED ED 00`
/// на границе кодов завершает блок. После маркера данные игнорируются.
fn decompress_v1(data: &[u8]) -> Result<Box<[u8; RAM_SIZE]>, SnapshotError> {
    let mut ram = Box::new([0u8; RAM_SIZE]);
    let mut filled = 0usize;
    let mut pos = Z80_HEADER_LEN;
    loop {
        if pos >= data.len() {
            return Err(SnapshotError::InvalidCompression);
        }
        if data[pos] == 0x00
            && data.len() - pos >= 4
            && data[pos + 1] == 0xED
            && data[pos + 2] == 0xED
            && data[pos + 3] == 0x00
        {
            if filled != RAM_SIZE {
                return Err(SnapshotError::InvalidCompression);
            }
            return Ok(ram);
        }
        if data[pos] == 0xED && data.get(pos + 1) == Some(&0xED) {
            if data.len() - pos < 4 {
                return Err(SnapshotError::Truncated {
                    needed: pos + 4,
                    got: data.len(),
                });
            }
            let count = usize::from(data[pos + 2]);
            if count == 0 || filled + count > RAM_SIZE {
                return Err(SnapshotError::InvalidCompression);
            }
            ram[filled..filled + count].fill(data[pos + 3]);
            filled += count;
            pos += 4;
        } else {
            if filled >= RAM_SIZE {
                return Err(SnapshotError::InvalidCompression);
            }
            ram[filled] = data[pos];
            filled += 1;
            pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNA_LEN: usize = 27 + 0xC000;

    fn sna_bytes() -> Vec<u8> {
        let mut data = vec![0u8; SNA_LEN];
        data[0] = 0x42; // I
        data[1] = 0x11; // L'
        data[2] = 0xF0; // H'
        data[3] = 0xEE; // E'
        data[4] = 0xDD; // D'
        data[5] = 0xCC; // C'
        data[6] = 0xBB; // B'
        data[7] = 0xAA; // F'
        data[8] = 0x99; // A'
        data[9] = 0x66; // L
        data[10] = 0x55; // H
        data[11] = 0x88; // E
        data[12] = 0x77; // D
        data[13] = 0x44; // C
        data[14] = 0x33; // B
        data[15..17].copy_from_slice(&0x5678u16.to_le_bytes()); // IY
        data[17..19].copy_from_slice(&0x1234u16.to_le_bytes()); // IX
        data[19] = 0x04; // IFF2 = 1
        data[20] = 0x5A; // R
        data[21] = 0x22; // F
        data[22] = 0x11; // A
        data[23..25].copy_from_slice(&0x9000u16.to_le_bytes()); // SP
        data[25] = 2; // IM 2
        data[26] = 5; // border 5
        data[27] = 0xCD; // первый байт ОЗУ (0x4000)
        let stack = 27 + (0x9000 - 0x4000);
        data[stack..stack + 2].copy_from_slice(&0x8000u16.to_le_bytes());
        data
    }

    fn z80_header(pc: u16, flags: u8) -> [u8; 30] {
        let mut h = [0u8; 30];
        h[0] = 0x11; // A
        h[1] = 0x22; // F
        h[2] = 0x33; // C
        h[3] = 0x44; // B
        h[4] = 0x55; // L
        h[5] = 0x66; // H
        h[6..8].copy_from_slice(&pc.to_le_bytes());
        h[8..10].copy_from_slice(&0x9010u16.to_le_bytes());
        h[10] = 0x42; // I
        h[11] = 0x15; // младшие 7 бит R
        h[12] = flags;
        h[13] = 0x77; // E
        h[14] = 0x88; // D
        h[15] = 0x99; // C'
        h[16] = 0xAA; // B'
        h[17] = 0xBB; // E'
        h[18] = 0xCC; // D'
        h[19] = 0xDD; // L'
        h[20] = 0xEE; // H'
        h[21] = 0x12; // A'
        h[22] = 0x34; // F'
        h[23..25].copy_from_slice(&0x5678u16.to_le_bytes()); // IY
        h[25..27].copy_from_slice(&0x1234u16.to_le_bytes()); // IX
        h[27] = 1; // IFF1
        h[28] = 0; // IFF2
        h[29] = 2; // IM 2
        h
    }

    fn z80_v1(header: &[u8; 30], ram: &[u8; 0xC000]) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(ram);
        data
    }

    fn compress_v1(ram: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < ram.len() {
            let byte = ram[i];
            let mut run = 1usize;
            while run < 255 && i + run < ram.len() && ram[i + run] == byte {
                run += 1;
            }
            if run >= 2 || byte == 0xED {
                out.extend_from_slice(&[0xED, 0xED, run as u8, byte]);
            } else {
                out.push(byte);
            }
            i += run;
        }
        out.extend_from_slice(&[0x00, 0xED, 0xED, 0x00]);
        out
    }

    fn z80_v1_compressed(header: &[u8; 30], ram: &[u8]) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(&compress_v1(ram));
        data
    }

    fn z80_with_payload(header: &[u8; 30], payload: &[u8]) -> Vec<u8> {
        let mut data = header.to_vec();
        data.extend_from_slice(payload);
        data
    }

    const Z80_PAGE_SIZE: usize = 0x4000;
    const Z80_EXT_LEN_V2: u16 = 23;
    const Z80_EXT_LEN_V3: u16 = 54;
    const Z80_EXT_LEN_V3_MGT: u16 = 55;

    fn compress_page(ram: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < ram.len() {
            let byte = ram[i];
            let mut run = 1usize;
            while run < 255 && i + run < ram.len() && ram[i + run] == byte {
                run += 1;
            }
            if run >= 2 || byte == 0xED {
                out.extend_from_slice(&[0xED, 0xED, run as u8, byte]);
            } else {
                out.push(byte);
            }
            i += run;
        }
        out
    }

    fn zero_page_compressed() -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..64 {
            out.extend_from_slice(&[0xED, 0xED, 0xFF, 0x00]);
        }
        out.extend_from_slice(&[0xED, 0xED, 0x40, 0x00]);
        out
    }

    fn z80_ext_header(ext_len: u16, pc: u16, hardware: u8, byte37: u8, flags: u8) -> Vec<u8> {
        let mut header = z80_header(0, flags).to_vec();
        header.extend_from_slice(&ext_len.to_le_bytes());
        header.extend_from_slice(&pc.to_le_bytes());
        header.push(hardware);
        header.push(0); // if1
        header.push(0); // flags36
        header.push(byte37);
        header.resize(Z80_EXT_HEADER_LEN + usize::from(ext_len), 0);
        header
    }

    fn raw_page_block(page: u8, data: &[u8]) -> Vec<u8> {
        assert_eq!(data.len(), Z80_PAGE_SIZE);
        let mut block = Vec::with_capacity(3 + Z80_PAGE_SIZE);
        block.extend_from_slice(&0xFFFFu16.to_le_bytes());
        block.push(page);
        block.extend_from_slice(data);
        block
    }

    fn compressed_page_block(page: u8, compressed: &[u8]) -> Vec<u8> {
        let mut block = Vec::with_capacity(3 + compressed.len());
        block.extend_from_slice(&(compressed.len() as u16).to_le_bytes());
        block.push(page);
        block.extend_from_slice(compressed);
        block
    }

    fn z80_ext_snapshot(
        ext_len: u16,
        pc: u16,
        hardware: u8,
        byte37: u8,
        flags: u8,
        blocks: &[Vec<u8>],
    ) -> Vec<u8> {
        let mut data = z80_ext_header(ext_len, pc, hardware, byte37, flags);
        for block in blocks {
            data.extend_from_slice(block);
        }
        data
    }

    fn assert_z80_header_fields_pc_im(s: &Snapshot, border: u8, r_high: bool, pc: u16, im: u8) {
        assert_eq!(
            (
                s.cpu.a, s.cpu.f, s.cpu.b, s.cpu.c, s.cpu.d, s.cpu.e, s.cpu.h, s.cpu.l
            ),
            (0x11, 0x22, 0x44, 0x33, 0x88, 0x77, 0x66, 0x55)
        );
        assert_eq!(
            (
                s.cpu.a_alt,
                s.cpu.f_alt,
                s.cpu.b_alt,
                s.cpu.c_alt,
                s.cpu.d_alt,
                s.cpu.e_alt,
                s.cpu.h_alt,
                s.cpu.l_alt
            ),
            (0x12, 0x34, 0xAA, 0x99, 0xCC, 0xBB, 0xEE, 0xDD)
        );
        assert_eq!(
            (s.cpu.ix, s.cpu.iy, s.cpu.sp, s.cpu.pc, s.cpu.i),
            (0x1234, 0x5678, 0x9010, pc, 0x42)
        );
        let expected_r = (0x15 & 0x7F) | if r_high { 0x80 } else { 0 };
        assert_eq!((s.cpu.r, s.border), (expected_r, border));
        assert!(s.cpu.iff1 && !s.cpu.iff2);
        assert_eq!((s.cpu.im, s.cpu.tstates), (im, 0));
        assert!(!s.cpu.halted && !s.cpu.ei_delay && !s.cpu.nmi_pending && !s.cpu.q);
        assert_eq!(s.cpu.wz, 0);
    }

    fn assert_z80_header_fields(s: &Snapshot, border: u8, r_high: bool) {
        assert_z80_header_fields_pc_im(s, border, r_high, 0x8000, 2);
    }

    #[test]
    fn sna_restores_registers_stack_pc_and_border() {
        let sna = sna_bytes();
        let rom = [0u8; 0x4000];
        let s = parse_snapshot(&sna, Some(SnapshotFormat::Sna), &rom).unwrap();
        assert_eq!(
            (
                s.cpu.a, s.cpu.f, s.cpu.b, s.cpu.c, s.cpu.h, s.cpu.l, s.cpu.d, s.cpu.e
            ),
            (0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88)
        );
        assert_eq!(
            (
                s.cpu.a_alt,
                s.cpu.f_alt,
                s.cpu.b_alt,
                s.cpu.c_alt,
                s.cpu.d_alt,
                s.cpu.e_alt,
                s.cpu.h_alt,
                s.cpu.l_alt
            ),
            (0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xF0, 0x11)
        );
        assert_eq!(
            (s.cpu.ix, s.cpu.iy, s.cpu.i, s.cpu.r, s.cpu.im),
            (0x1234, 0x5678, 0x42, 0x5A, 2)
        );
        assert!(s.cpu.iff1 && s.cpu.iff2);
        assert_eq!((s.cpu.sp, s.cpu.pc, s.cpu.tstates), (0x9002, 0x8000, 0));
        assert_eq!((s.border, s.ram[0x9000 - 0x4000]), (5, 0x00));
        assert_eq!(s.ram[0], 0xCD);
        assert!(!s.cpu.halted && !s.cpu.ei_delay && !s.cpu.nmi_pending && !s.cpu.q);
        assert_eq!(s.cpu.wz, 0);
        // Автоопределение по длине 49 179 выбирает SNA.
        let auto = parse_snapshot(&sna, None, &rom).unwrap();
        assert_eq!((auto.cpu.sp, auto.cpu.pc, auto.border), (0x9002, 0x8000, 5));
    }

    #[test]
    fn sna_errors_invalid_length_im_and_reads_rom_stack() {
        let rom = [0u8; 0x4000];
        let sna = sna_bytes();
        assert_eq!(
            parse_snapshot(&sna[..SNA_LEN - 1], Some(SnapshotFormat::Sna), &rom).unwrap_err(),
            SnapshotError::InvalidSnaLength { got: SNA_LEN - 1 }
        );
        let mut longer = sna.clone();
        longer.push(0);
        assert_eq!(
            parse_snapshot(&longer, Some(SnapshotFormat::Sna), &rom).unwrap_err(),
            SnapshotError::InvalidSnaLength { got: SNA_LEN + 1 }
        );

        let mut bad_im = sna.clone();
        bad_im[25] = 3;
        assert_eq!(
            parse_snapshot(&bad_im, Some(SnapshotFormat::Sna), &rom).unwrap_err(),
            SnapshotError::UnsupportedInterruptMode { im: 3 }
        );

        let mut rom_stack = [0u8; 0x4000];
        rom_stack[0x3FFE] = 0x34;
        rom_stack[0x3FFF] = 0x12;
        let mut rom_sna = sna.clone();
        rom_sna[23..25].copy_from_slice(&0x3FFEu16.to_le_bytes());
        let s = parse_snapshot(&rom_sna, Some(SnapshotFormat::Sna), &rom_stack).unwrap();
        assert_eq!((s.cpu.pc, s.cpu.sp), (0x1234, 0x4000));
        assert_eq!(s.ram[0x9000 - 0x4000], 0x00);
    }

    #[test]
    fn z80_v1_uncompressed_and_compressed() {
        let rom = [0u8; 0x4000];
        let mut ram = [0u8; 0xC000];
        for (i, byte) in ram.iter_mut().enumerate() {
            *byte = ((i * 7 + 3) % 251) as u8;
        }
        // Повторы для RLE и литералы ED.
        ram[0..8].copy_from_slice(&[0xED, 0x00, 0xED, 0xED, 0x41, 0x41, 0x41, 0x41]);
        ram[0x4000..0x4003].copy_from_slice(&[0x04, 0x18, 0xFE]);

        let uncompressed_header = z80_header(0x8000, 0x07); // border=3, Rbit7, без сжатия
        let mut uncompressed = z80_v1(&uncompressed_header, &ram);
        uncompressed.extend_from_slice(&[0xAA, 0xBB]); // лишние байты игнорируются
        let s = parse_snapshot(&uncompressed, Some(SnapshotFormat::Z80), &rom).unwrap();
        assert_z80_header_fields(&s, 3, true);
        assert_eq!(&*s.ram, &ram);

        let compressed_header = z80_header(0x8000, 0x25); // border=2, Rbit7, сжатие
        let compressed = z80_v1_compressed(&compressed_header, &ram);
        let s = parse_snapshot(&compressed, Some(SnapshotFormat::Z80), &rom).unwrap();
        assert_z80_header_fields(&s, 2, true);
        assert_eq!(&*s.ram, &ram);
        // Автоопределение: длина не 49 179 => Z80.
        let auto = parse_snapshot(&compressed, None, &rom).unwrap();
        assert_eq!((auto.cpu.pc, auto.border), (0x8000, 2));
    }

    #[test]
    fn z80_v1_compression_edge_cases_and_errors() {
        let rom = [0u8; 0x4000];
        let header = z80_header(0x8000, 0x20);
        // ED ED 03 41 -> "AAA"; ED 00 -> [ED,00]; ED ED 02 ED -> два ED.
        let mut payload = vec![0xED, 0xED, 0x03, 0x41, 0xED, 0x00, 0xED, 0xED, 0x02, 0xED];
        let mut left = 0xC000 - 7;
        while left > 0 {
            let count = left.min(255);
            payload.extend_from_slice(&[0xED, 0xED, count as u8, 0x00]);
            left -= count;
        }
        payload.extend_from_slice(&[0x00, 0xED, 0xED, 0x00]);
        payload.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]); // мусор после маркера
        let data = z80_with_payload(&header, &payload);
        let s = parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap();
        assert_eq!(&s.ram[..7], &[0x41, 0x41, 0x41, 0xED, 0x00, 0xED, 0xED][..]);
        assert!(s.ram[7..].iter().all(|&b| b == 0));
        assert_eq!((s.cpu.pc, s.cpu.tstates), (0x8000, 0));

        // Обрезка заголовка.
        assert_eq!(
            parse_snapshot(&header[..29], Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 30,
                got: 29
            }
        );
        // Обрезка RLE: ED ED 03 без значения.
        let truncated_rle = z80_with_payload(&header, &[0xED, 0xED, 0x03]);
        assert_eq!(
            parse_snapshot(&truncated_rle, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 34,
                got: 33
            }
        );
        // xx == 0.
        let zero_count = z80_with_payload(&header, &[0xED, 0xED, 0x00, 0x41]);
        assert_eq!(
            parse_snapshot(&zero_count, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::InvalidCompression
        );
        // Переполнение > 0xC000.
        let mut overflow_payload = Vec::new();
        for _ in 0..=192u16 {
            overflow_payload.extend_from_slice(&[0xED, 0xED, 0xFF, 0x00]);
        }
        overflow_payload.extend_from_slice(&[0x00, 0xED, 0xED, 0x00]);
        let overflow = z80_with_payload(&header, &overflow_payload);
        assert_eq!(
            parse_snapshot(&overflow, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::InvalidCompression
        );
        // Недобор: маркер раньше 0xC000 байт.
        let underflow = z80_with_payload(&header, &[0x41, 0x00, 0xED, 0xED, 0x00]);
        assert_eq!(
            parse_snapshot(&underflow, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::InvalidCompression
        );
        // Нет маркера: ровно 0xC000 байт, но без завершающего маркера.
        let mut no_marker_payload = Vec::new();
        let mut left = 0xC000usize;
        while left > 0 {
            let count = left.min(255);
            no_marker_payload.extend_from_slice(&[0xED, 0xED, count as u8, 0x00]);
            left -= count;
        }
        let no_marker = z80_with_payload(&header, &no_marker_payload);
        assert_eq!(
            parse_snapshot(&no_marker, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::InvalidCompression
        );

        // flags bit4 SamRam -> UnsupportedHardware.
        let samram_header = z80_header(0x8000, 0x10);
        let samram = z80_with_payload(&samram_header, &[]);
        assert_eq!(
            parse_snapshot(&samram, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::UnsupportedHardware { mode: 2 }
        );
        // flags == 0xFF трактуется как 1: несжатый, border=0, Rbit7.
        let mut ram = [0u8; 0xC000];
        ram[0x4000] = 0x04;
        let ff_header = z80_header(0x8000, 0xFF);
        let ff = z80_v1(&ff_header, &ram);
        let s = parse_snapshot(&ff, Some(SnapshotFormat::Z80), &rom).unwrap();
        assert_eq!((s.border, s.cpu.r), (0, 0x15 | 0x80));
        assert_eq!(s.ram[0x4000], 0x04);

        // IM=3 -> UnsupportedInterruptMode.
        let mut im3_header = z80_header(0x8000, 0x00);
        im3_header[29] = 3;
        let im3 = z80_v1(&im3_header, &ram);
        assert_eq!(
            parse_snapshot(&im3, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::UnsupportedInterruptMode { im: 3 }
        );
        // Короткий несжатый -> Truncated.
        let plain_header = z80_header(0x8000, 0x00);
        let mut short = plain_header.to_vec();
        short.resize(30 + 0xC000 - 1, 0);
        assert_eq!(
            parse_snapshot(&short, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 30 + 0xC000,
                got: 30 + 0xC000 - 1
            }
        );

        // PC == 0: extension_length читается с offset 30; заголовок v2/v3 обрезан.
        let mut v2 = z80_header(0, 0x00).to_vec();
        v2.extend_from_slice(&23u16.to_le_bytes());
        assert_eq!(
            parse_snapshot(&v2, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 55,
                got: 32
            }
        );
        assert_eq!(
            parse_snapshot(&v2[..31], Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 32,
                got: 31
            }
        );
        let mut v3 = z80_header(0, 0x00).to_vec();
        v3.extend_from_slice(&54u16.to_le_bytes());
        assert_eq!(
            parse_snapshot(&v3, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 86,
                got: 32
            }
        );
    }

    #[test]
    fn z80_v2_uncompressed_pages() {
        let rom = [0u8; 0x4000];
        let mut page8 = vec![0u8; Z80_PAGE_SIZE];
        page8[0] = 0x81;
        page8[Z80_PAGE_SIZE - 1] = 0x82;
        let mut page4 = vec![0u8; Z80_PAGE_SIZE];
        page4[..3].copy_from_slice(&[0x04, 0x18, 0xFE]); // INC B; JR $
        page4[Z80_PAGE_SIZE - 1] = 0x44;
        let mut page5 = vec![0u8; Z80_PAGE_SIZE];
        page5[0] = 0x51;
        page5[Z80_PAGE_SIZE - 1] = 0x52;

        let mut data = z80_ext_snapshot(
            Z80_EXT_LEN_V2,
            0x8000,
            0,
            0,
            0x07, // border=3, R bit7
            &[
                raw_page_block(4, &page4),
                raw_page_block(5, &page5),
                raw_page_block(8, &page8),
            ],
        );
        data[29] = 1; // IM 1

        let s = parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap();
        assert_z80_header_fields_pc_im(&s, 3, true, 0x8000, 1);
        assert_eq!(&s.ram[..Z80_PAGE_SIZE], &page8[..]);
        assert_eq!(&s.ram[Z80_PAGE_SIZE..2 * Z80_PAGE_SIZE], &page4[..]);
        assert_eq!(&s.ram[2 * Z80_PAGE_SIZE..], &page5[..]);
        // Автоопределение: длина не 49 179 => Z80.
        let auto = parse_snapshot(&data, None, &rom).unwrap();
        assert_eq!((auto.cpu.pc, auto.border), (0x8000, 3));
    }

    #[test]
    fn z80_v3_compressed_pages_without_marker() {
        let rom = [0u8; 0x4000];
        let zero_compressed = zero_page_compressed();
        assert_eq!(zero_compressed.len(), 260);

        let mut page8 = vec![0u8; Z80_PAGE_SIZE];
        page8[0] = 0x5A; // одиночный литерал
        page8[1] = 0xED; // одиночный ED через RLE с count=1
        page8[0x2000] = 0x33;
        page8[Z80_PAGE_SIZE - 1] = 0xA5;
        let page4 = vec![0u8; Z80_PAGE_SIZE];
        let mut page5 = vec![0x55u8; Z80_PAGE_SIZE];
        page5[0] = 0x12;
        page5[Z80_PAGE_SIZE - 1] = 0x34;

        let blocks = [
            compressed_page_block(8, &compress_page(&page8)),
            compressed_page_block(4, &zero_compressed),
            compressed_page_block(5, &compress_page(&page5)),
        ];
        for ext_len in [Z80_EXT_LEN_V3, Z80_EXT_LEN_V3_MGT] {
            let data = z80_ext_snapshot(
                ext_len, 0x9ABC, 0, 0, 0x03, // border=1, R bit7
                &blocks,
            );
            let s = parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap();
            assert_z80_header_fields_pc_im(&s, 1, true, 0x9ABC, 2);
            assert_eq!(&s.ram[..Z80_PAGE_SIZE], &page8[..]);
            assert_eq!(&s.ram[Z80_PAGE_SIZE..2 * Z80_PAGE_SIZE], &page4[..]);
            assert_eq!(&s.ram[2 * Z80_PAGE_SIZE..], &page5[..]);
        }
    }

    #[test]
    fn z80_v2_v3_ignores_v1_hardware_and_compression_flag_bits() {
        let rom = [0u8; 0x4000];
        let zero = vec![0u8; Z80_PAGE_SIZE];
        let blocks = [
            raw_page_block(8, &zero),
            raw_page_block(4, &zero),
            raw_page_block(5, &zero),
        ];
        for ext_len in [Z80_EXT_LEN_V2, Z80_EXT_LEN_V3] {
            let data = z80_ext_snapshot(
                ext_len, 0x8000, 0, 0,
                0x37, // border=3, R bit7, биты 4 (SamRam) и 5 (сжатие) v1
                &blocks,
            );
            let s = parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap();
            assert_z80_header_fields_pc_im(&s, 3, true, 0x8000, 2);

            let ff = z80_ext_snapshot(ext_len, 0x8000, 0, 0, 0xFF, &blocks);
            let s = parse_snapshot(&ff, Some(SnapshotFormat::Z80), &rom).unwrap();
            assert_z80_header_fields_pc_im(&s, 0, true, 0x8000, 2);
        }
    }

    #[test]
    fn z80_v2_v3_errors() {
        let rom = [0u8; 0x4000];
        let zero_compressed = zero_page_compressed();
        let valid_v2 = |ext_len: u16| {
            z80_ext_snapshot(
                ext_len,
                0x8000,
                0,
                0,
                0,
                &[
                    compressed_page_block(8, &zero_compressed),
                    compressed_page_block(4, &zero_compressed),
                    compressed_page_block(5, &zero_compressed),
                ],
            )
        };

        // ext_len 24/56 -> UnsupportedZ80Version.
        for ext_len in [24u16, 56] {
            let data = z80_ext_header(ext_len, 0x8000, 0, 0, 0);
            assert_eq!(
                parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::UnsupportedZ80Version {
                    extension_length: ext_len
                }
            );
        }

        // hardware mode 4/6/1 -> UnsupportedHardware.
        for mode in [4u8, 6, 1] {
            let data = z80_ext_snapshot(Z80_EXT_LEN_V2, 0x8000, mode, 0, 0, &[]);
            assert_eq!(
                parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::UnsupportedHardware { mode }
            );
        }
        // byte37 bit7 -> UnsupportedHardware.
        let bad_r37 = z80_ext_snapshot(Z80_EXT_LEN_V2, 0x8000, 0, 0x80, 0, &[]);
        assert_eq!(
            parse_snapshot(&bad_r37, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::UnsupportedHardware { mode: 0 }
        );

        // Страница 3/9 -> UnsupportedPage.
        for page in [3u8, 9] {
            let data = z80_ext_snapshot(
                Z80_EXT_LEN_V2,
                0x8000,
                0,
                0,
                0,
                &[compressed_page_block(page, &zero_compressed)],
            );
            assert_eq!(
                parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::UnsupportedPage { page }
            );
        }

        // Повтор страницы -> DuplicatePage.
        let duplicate = z80_ext_snapshot(
            Z80_EXT_LEN_V2,
            0x8000,
            0,
            0,
            0,
            &[
                compressed_page_block(8, &zero_compressed),
                compressed_page_block(4, &zero_compressed),
                compressed_page_block(4, &zero_compressed),
                compressed_page_block(5, &zero_compressed),
            ],
        );
        assert_eq!(
            parse_snapshot(&duplicate, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::DuplicatePage { page: 4 }
        );

        // Нет страниц 8/4/5 -> MissingPage.
        for (blocks, page) in [
            (vec![], 8u8),
            (
                vec![
                    compressed_page_block(4, &zero_compressed),
                    compressed_page_block(5, &zero_compressed),
                ],
                8,
            ),
            (
                vec![
                    compressed_page_block(8, &zero_compressed),
                    compressed_page_block(5, &zero_compressed),
                ],
                4,
            ),
            (
                vec![
                    compressed_page_block(8, &zero_compressed),
                    compressed_page_block(4, &zero_compressed),
                ],
                5,
            ),
        ] {
            let data = z80_ext_snapshot(Z80_EXT_LEN_V2, 0x8000, 0, 0, 0, &blocks);
            assert_eq!(
                parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::MissingPage { page }
            );
        }

        // Обрезка расширенного заголовка v2/v3.
        for (ext_len, cut) in [
            (Z80_EXT_LEN_V2, 54usize),
            (Z80_EXT_LEN_V3, 85),
            (Z80_EXT_LEN_V3_MGT, 86),
        ] {
            let header = z80_ext_header(ext_len, 0x8000, 0, 0, 0);
            assert_eq!(
                parse_snapshot(&header[..cut], Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::Truncated {
                    needed: Z80_EXT_HEADER_LEN + usize::from(ext_len),
                    got: cut
                }
            );
        }

        // Обрезка заголовка блока.
        let mut data = z80_ext_header(Z80_EXT_LEN_V2, 0x8000, 0, 0, 0);
        data.push(0x00);
        assert_eq!(
            parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 55 + 3,
                got: 56
            }
        );

        // Обрезка сырой страницы.
        let mut data = z80_ext_header(Z80_EXT_LEN_V2, 0x8000, 0, 0, 0);
        data.extend_from_slice(&[0xFF, 0xFF, 8]);
        data.extend_from_slice(&[0u8; 100]);
        assert_eq!(
            parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 55 + 3 + Z80_PAGE_SIZE,
                got: 55 + 3 + 100
            }
        );

        // Обрезка сжатой страницы.
        let mut data = z80_ext_header(Z80_EXT_LEN_V2, 0x8000, 0, 0, 0);
        data.extend_from_slice(&(zero_compressed.len() as u16).to_le_bytes());
        data.push(8);
        data.extend_from_slice(&zero_compressed[..zero_compressed.len() - 1]);
        assert_eq!(
            parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
            SnapshotError::Truncated {
                needed: 55 + 3 + zero_compressed.len(),
                got: 55 + 3 + zero_compressed.len() - 1
            }
        );

        // Лишние 1–2 байта после блоков -> Truncated.
        let base = valid_v2(Z80_EXT_LEN_V2);
        for extra in [1usize, 2] {
            let mut data = base.clone();
            data.resize(base.len() + extra, 0xAA);
            assert_eq!(
                parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::Truncated {
                    needed: base.len() + 3,
                    got: base.len() + extra
                }
            );
        }

        // Сжатая страница не 16384 -> InvalidCompression.
        let mut overflow = Vec::new();
        for _ in 0..65 {
            overflow.extend_from_slice(&[0xED, 0xED, 0xFF, 0x00]);
        }
        let mut beyond_size = zero_compressed.clone();
        beyond_size.extend_from_slice(&[0xED, 0xED, 0x01, 0x00]);
        for bad in [
            vec![0x00],
            vec![0xED, 0xED, 0x00, 0x00],
            vec![0xED, 0xED, 0x03],
            overflow,
            beyond_size,
        ] {
            let data = z80_ext_snapshot(
                Z80_EXT_LEN_V2,
                0x8000,
                0,
                0,
                0,
                &[compressed_page_block(8, &bad)],
            );
            assert_eq!(
                parse_snapshot(&data, Some(SnapshotFormat::Z80), &rom).unwrap_err(),
                SnapshotError::InvalidCompression
            );
        }
        // Валидный v2-снапшот для контроля.
        let s = parse_snapshot(&base, Some(SnapshotFormat::Z80), &rom).unwrap();
        assert_eq!(s.cpu.pc, 0x8000);
    }

    #[test]
    fn snapshot_errors_display_and_implement_error() {
        fn assert_error<E: std::error::Error>() {}
        assert_error::<SnapshotError>();
        assert!(
            SnapshotError::InvalidSnaLength { got: 7 }
                .to_string()
                .contains('7')
        );
        assert!(
            SnapshotError::Truncated {
                needed: 30,
                got: 10
            }
            .to_string()
            .contains("30")
        );
        assert!(
            SnapshotError::UnsupportedZ80Version {
                extension_length: 23
            }
            .to_string()
            .contains("23")
        );
        assert!(
            SnapshotError::UnsupportedHardware { mode: 2 }
                .to_string()
                .contains('2')
        );
        assert!(
            SnapshotError::UnsupportedInterruptMode { im: 3 }
                .to_string()
                .contains('3')
        );
        assert!(!SnapshotError::InvalidCompression.to_string().is_empty());
        assert!(
            SnapshotError::DuplicatePage { page: 4 }
                .to_string()
                .contains('4')
        );
        assert!(
            SnapshotError::MissingPage { page: 5 }
                .to_string()
                .contains('5')
        );
        assert!(
            SnapshotError::UnsupportedPage { page: 9 }
                .to_string()
                .contains('9')
        );
    }
}
