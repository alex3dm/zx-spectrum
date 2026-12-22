use zx_core::{Config, Machine};

fn tzx_tone(pulse_len: u16, count: u16) -> Vec<u8> {
    let mut tzx = b"ZXTape!\x1A".to_vec();
    tzx.extend_from_slice(&[1, 20]);
    tzx.push(0x12);
    tzx.extend_from_slice(&pulse_len.to_le_bytes());
    tzx.extend_from_slice(&count.to_le_bytes());
    tzx
}

#[test]
fn tape_ends_naturally_after_frames() {
    // 0x12 pulse_len=100, count=100 -> 10_000 T, меньше одного кадра (69_888 T).
    let tzx = tzx_tone(100, 100);
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.load_tape(&tzx).unwrap();
    assert!(m.has_tape());
    assert!(!m.tape_playing());
    m.tape_play();
    assert!(m.tape_playing());
    m.run_frame();
    assert!(!m.tape_playing());
    assert!(m.has_tape());

    // Перемотка возвращает ленту в начало, её можно запустить заново.
    m.tape_rewind();
    assert!(!m.tape_playing());
    m.tape_play();
    assert!(m.tape_playing());
}
