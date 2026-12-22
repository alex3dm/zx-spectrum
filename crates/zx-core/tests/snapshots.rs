use zx_core::input::{JoystickState, SpectrumKey};
use zx_core::{Config, Error, Machine, SnapshotError, SnapshotFormat};

const SNA_LEN: usize = 27 + 0xC000;

fn sna_with(ram: &[u8; 0xC000], pc: u16, sp: u16, border: u8) -> Vec<u8> {
    let mut data = vec![0u8; SNA_LEN];
    data[23..25].copy_from_slice(&sp.to_le_bytes());
    data[25] = 2; // IM 2
    data[26] = border;
    data[27..].copy_from_slice(ram);
    let stack = 27 + (sp as usize - 0x4000);
    data[stack..stack + 2].copy_from_slice(&pc.to_le_bytes());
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

fn z80_v1_compressed(ram: &[u8; 0xC000]) -> Vec<u8> {
    let mut header = [0u8; 30];
    header[6..8].copy_from_slice(&0x8000u16.to_le_bytes()); // PC
    header[8..10].copy_from_slice(&0x9000u16.to_le_bytes()); // SP
    header[12] = 0x20 | (1 << 1) | 0x01; // сжатие, border=1, Rbit7
    header[29] = 1; // IM 1
    let mut data = header.to_vec();
    data.extend_from_slice(&compress_v1(ram));
    data
}

const Z80_PAGE_SIZE: usize = 0x4000;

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

fn z80_v2_v3_snapshot(
    ext_len: u16,
    real_pc: u16,
    border: u8,
    compressed: bool,
    pages: &[(u8, Vec<u8>)],
) -> Vec<u8> {
    let mut data = vec![0u8; 30];
    data[6..8].copy_from_slice(&0u16.to_le_bytes()); // PC=0 => v2/v3
    data[8..10].copy_from_slice(&0x9000u16.to_le_bytes()); // SP
    data[12] = (border << 1) | 0x01; // border, R bit7
    data[27] = 0; // IFF1 выключен, чтобы INT на такте 0 не прервал программу
    data[28] = 0; // IFF2
    data[29] = 1; // IM 1
    data.extend_from_slice(&ext_len.to_le_bytes());
    data.extend_from_slice(&real_pc.to_le_bytes());
    data.push(0); // hardware = 48K
    data.push(0); // if1
    data.push(0); // flags36
    data.push(0); // byte37
    data.resize(32 + usize::from(ext_len), 0);
    for (page, ram) in pages {
        assert_eq!(ram.len(), Z80_PAGE_SIZE);
        if compressed {
            let packed = compress_page(ram);
            data.extend_from_slice(&(packed.len() as u16).to_le_bytes());
            data.push(*page);
            data.extend_from_slice(&packed);
        } else {
            data.extend_from_slice(&0xFFFFu16.to_le_bytes());
            data.push(*page);
            data.extend_from_slice(ram);
        }
    }
    data
}

fn tzx_tone(pulse_len: u16, count: u16) -> Vec<u8> {
    let mut tzx = b"ZXTape!\x1A".to_vec();
    tzx.extend_from_slice(&[1, 20]);
    tzx.push(0x12);
    tzx.extend_from_slice(&pulse_len.to_le_bytes());
    tzx.extend_from_slice(&count.to_le_bytes());
    tzx
}

#[test]
fn load_sna_runs_program_and_sets_border() {
    let mut ram = [0u8; 0xC000];
    ram[0x4000..0x4003].copy_from_slice(&[0x04, 0x18, 0xFE]); // INC B; JR $
    let sna = sna_with(&ram, 0x8000, 0x9000, 2); // PC=0x8000 на стеке, border=2
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_snapshot(&sna).unwrap();
    assert_eq!(m.tstates(), 0);
    assert_eq!(m.cpu().pc, 0x8000);
    assert_eq!(m.cpu().sp, 0x9002);
    m.run_frame();
    assert_eq!(m.cpu().b, 1);
    let fb = m.framebuffer();
    assert_eq!(fb[0], 0xD70000);
    assert_eq!(fb[fb.len() - 1], 0xD70000);
}

#[test]
fn load_z80_v1_compressed_and_auto_detection() {
    let mut ram = [0u8; 0xC000];
    ram[0x4000..0x4003].copy_from_slice(&[0x04, 0x18, 0xFE]); // INC B; JR $
    let z80 = z80_v1_compressed(&ram);
    assert_ne!(z80.len(), SNA_LEN);
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_snapshot(&z80).unwrap();
    assert_eq!(m.tstates(), 0);
    assert_eq!(m.cpu().pc, 0x8000);
    assert_eq!(m.cpu().sp, 0x9000);
    let before_b = m.cpu().b;
    m.run_frame();
    assert!(m.cpu().b > before_b);

    let pc = m.cpu().pc;
    let b = m.cpu().b;
    let tstates = m.tstates();
    let ram_before = m.peek_mem(0x8000);
    let tape_before = m.has_tape();
    let err = m.load_snapshot_as(&z80, SnapshotFormat::Sna).unwrap_err();
    assert_eq!(
        err,
        Error::Snapshot(SnapshotError::InvalidSnaLength { got: z80.len() })
    );
    assert_eq!((m.cpu().pc, m.cpu().b, m.tstates()), (pc, b, tstates));
    assert_eq!(m.peek_mem(0x8000), ram_before);
    assert_eq!(m.has_tape(), tape_before);
}

#[test]
fn snapshot_load_is_atomic_and_ejects_tape() {
    let tzx = tzx_tone(100, 1000);
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_tape(&tzx).unwrap();
    m.tape_play();
    m.poke_mem(0x8000, 0x5A);
    m.set_key(SpectrumKey::Z, true);
    m.set_kempston(JoystickState {
        right: true,
        fire: true,
        ..Default::default()
    });
    m.cpu_mut().pc = 0x9000;
    m.run_frame();
    assert!(m.has_tape() && m.tape_playing());
    let before = (
        m.cpu().pc,
        m.tstates(),
        m.peek_mem(0x8000),
        m.peek_mem(0x9000),
    );
    let err = m.load_snapshot(&[0u8; 10]).unwrap_err();
    assert_eq!(
        err,
        Error::Snapshot(SnapshotError::Truncated {
            needed: 30,
            got: 10
        })
    );
    assert!(err.to_string().contains("снапшот"));
    assert!(std::error::Error::source(&err).is_some());
    assert_eq!(
        (
            m.cpu().pc,
            m.tstates(),
            m.peek_mem(0x8000),
            m.peek_mem(0x9000)
        ),
        before
    );
    assert!(m.has_tape() && m.tape_playing());

    let mut ram = [0u8; 0xC000];
    // IN A,(FE); XOR A; IN A,(1F); JR $
    ram[0x4000..0x4007].copy_from_slice(&[0xDB, 0xFE, 0xAF, 0xDB, 0x1F, 0x18, 0xFE]);
    let sna = sna_with(&ram, 0x8000, 0x9000, 2);
    m.load_snapshot(&sna).unwrap();
    assert!(!m.has_tape());
    assert!(!m.tape_playing());
    assert_eq!(
        (m.tstates(), m.cpu().pc, m.cpu().sp, m.cpu().im),
        (0, 0x8000, 0x9002, 2)
    );
    assert_eq!(m.peek_mem(0x8000), 0xDB);
    assert_eq!(m.peek_mem(0x8006), 0xFE);
    // Клавиатура и Kempston сохраняются после загрузки снапшота.
    m.step_instruction(); // IN A,(FE): Z нажата
    assert_eq!(m.cpu().a, 0xBD);
    m.step_instruction(); // XOR A
    assert_eq!(m.cpu().a, 0);
    m.step_instruction(); // IN A,(1F): right+fire
    assert_eq!(m.cpu().a, 0x11);
}

#[test]
fn reset_after_snapshot_restores_defaults_and_keeps_ram() {
    let mut ram = [0u8; 0xC000];
    ram[0x4000] = 0x04; // INC B
    let sna = sna_with(&ram, 0x8000, 0x9000, 2);
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_snapshot(&sna).unwrap();
    m.step_instruction();
    assert_eq!(m.cpu().b, 1);
    m.reset();
    assert_eq!(m.tstates(), 0);
    assert_eq!(m.cpu().pc, 0);
    assert_eq!(m.cpu().b, 0);
    assert_eq!(m.cpu().sp, 0xFFFF);
    assert_eq!(m.peek_mem(0x8000), 0x04);
    m.run_frame();
    assert_eq!(m.framebuffer()[0], 0x000000);
}

#[test]
fn load_z80_v2_uncompressed_runs_program() {
    let mut page4 = vec![0u8; Z80_PAGE_SIZE];
    page4[..3].copy_from_slice(&[0x04, 0x18, 0xFE]); // INC B; JR $
    let mut page5 = vec![0u8; Z80_PAGE_SIZE];
    page5[0] = 0xA5;
    let mut page8 = vec![0u8; Z80_PAGE_SIZE];
    page8[0] = 0x5A;

    let z80 = z80_v2_v3_snapshot(23, 0x8000, 3, false, &[(4, page4), (5, page5), (8, page8)]);
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_snapshot(&z80).unwrap();
    assert_eq!(m.tstates(), 0);
    assert_eq!(m.cpu().pc, 0x8000);
    assert_eq!(m.cpu().sp, 0x9000);
    assert_eq!(m.cpu().im, 1);
    assert!(!m.cpu().iff1);
    assert!(!m.cpu().iff2);
    assert_eq!(m.peek_mem(0x4000), 0x5A); // page 8 -> 0x4000
    assert_eq!(m.peek_mem(0x8000), 0x04); // page 4 -> 0x8000
    assert_eq!(m.peek_mem(0xC000), 0xA5); // page 5 -> 0xC000
    let before_b = m.cpu().b;
    m.run_frame();
    assert_eq!(m.cpu().b, before_b.wrapping_add(1));
    let fb = m.framebuffer();
    assert_eq!(fb[0], 0xD700D7); // border 3
    assert_eq!(fb[fb.len() - 1], 0xD700D7);
}

#[test]
fn load_z80_v3_compressed_runs_program_and_is_atomic() {
    let mut page4 = vec![0u8; Z80_PAGE_SIZE];
    page4[..3].copy_from_slice(&[0x04, 0x18, 0xFE]); // INC B; JR $
    let mut page5 = vec![0u8; Z80_PAGE_SIZE];
    page5[0] = 0xA5;
    page5[Z80_PAGE_SIZE - 1] = 0x5A;
    let mut page8 = vec![0u8; Z80_PAGE_SIZE];
    page8[0] = 0x5A;
    page8[Z80_PAGE_SIZE - 1] = 0xA5;

    for ext_len in [54u16, 55] {
        let z80 = z80_v2_v3_snapshot(
            ext_len,
            0x8000,
            2,
            true,
            &[(8, page8.clone()), (4, page4.clone()), (5, page5.clone())],
        );
        let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
        m.load_snapshot_as(&z80, SnapshotFormat::Z80).unwrap();
        assert_eq!(m.tstates(), 0);
        assert_eq!(m.cpu().pc, 0x8000);
        assert_eq!(m.cpu().sp, 0x9000);
        assert_eq!(m.cpu().im, 1);
        assert_eq!(m.peek_mem(0x4000), 0x5A);
        assert_eq!(m.peek_mem(0x7FFF), 0xA5);
        assert_eq!(m.peek_mem(0x8000), 0x04);
        assert_eq!(m.peek_mem(0xC000), 0xA5);
        assert_eq!(m.peek_mem(0xFFFF), 0x5A);
        let before_b = m.cpu().b;
        m.run_frame();
        assert_eq!(m.cpu().b, before_b.wrapping_add(1));
        let fb = m.framebuffer();
        assert_eq!(fb[0], 0xD70000); // border 2
        assert_eq!(fb[fb.len() - 1], 0xD70000);
    }

    // Ошибка разбора v2/v3 не меняет машину.
    let z80 = z80_v2_v3_snapshot(
        55,
        0x8000,
        2,
        true,
        &[
            (8, vec![0u8; Z80_PAGE_SIZE]),
            (4, page4),
            (5, vec![0u8; Z80_PAGE_SIZE]),
        ],
    );
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_snapshot(&z80).unwrap();
    m.run_frame();
    let before = (
        m.cpu().pc,
        m.cpu().b,
        m.tstates(),
        m.peek_mem(0x8000),
        m.peek_mem(0x4000),
    );
    let err = m.load_snapshot(&z80[..z80.len() - 1]).unwrap_err();
    assert!(matches!(
        err,
        Error::Snapshot(SnapshotError::Truncated { .. })
    ));
    assert_eq!(
        (
            m.cpu().pc,
            m.cpu().b,
            m.tstates(),
            m.peek_mem(0x8000),
            m.peek_mem(0x4000)
        ),
        before
    );
}
