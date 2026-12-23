use zx_core::{Config, Machine, input::SpectrumKey};

#[test]
fn run_frame_is_exactly_69888_tstates_with_nop_rom() {
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.run_frame();
    assert_eq!(m.tstates(), 69_888);
    // Во втором кадре PC уходит из ПЗУ в контеншенную ОЗУ (0x4000..=0x7FFF),
    // поэтому выборки опкодов NOP получают wait-такты; последний NOP кадра
    // начинается на 139_773 и пересекает границу кадра (139_776), завершаясь
    // на 139_777. run_frame останавливается после инструкции, завершившей кадр.
    m.run_frame();
    assert_eq!(m.tstates(), 139_777);
    // reset: время/состояние CPU сбрасываются, RAM сохраняется
    m.poke_mem(0x8000, 0x42);
    m.reset();
    assert_eq!(m.tstates(), 0);
    assert_eq!(m.cpu().pc, 0);
    assert_eq!(m.peek_mem(0x8000), 0x42);
}

#[test]
fn im1_frame_interrupts_increment_b_each_frame() {
    let mut rom = [0u8; 0x4000];
    rom[0x38..0x3C].copy_from_slice(&[0x04, 0xFB, 0xED, 0x4D]); // INC B; EI; RETI
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    let prog = [0xF3, 0xED, 0x56, 0x31, 0x00, 0x90, 0xFB, 0x76, 0x18, 0xFD]; // DI; IM 1; LD SP,9000; EI; HALT; JR -3
    for (i, b) in prog.iter().enumerate() {
        m.poke_mem(0x8000 + i as u16, *b);
    }
    m.cpu_mut().pc = 0x8000;
    m.run_frame();
    m.run_frame();
    m.run_frame();
    assert_eq!(m.cpu().b, 3);
    assert!(m.cpu().halted);
    assert_eq!(m.cpu().pc, 0x8008);
    assert_eq!(m.cpu().sp, 0x9000);
    assert!(m.cpu().iff1);
    assert_eq!(m.cpu().im, 1);
}

#[test]
fn floating_bus_in_a_ff_reads_bitmap_at_tick_14338() {
    let rom = [0u8; 0x4000];
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    // 3582 NOP (RAM уже нули = NOP) с 0x8000, затем IN A,(0xFF) на 0x8DFE
    m.poke_mem(0x8DFE, 0xDB);
    m.poke_mem(0x8DFF, 0xFF);
    m.poke_mem(0x4000, 0xAB);
    m.cpu_mut().pc = 0x8000;
    for _ in 0..3583 {
        m.step_instruction();
    }
    assert_eq!(m.cpu().a, 0xAB);
    assert_eq!(m.cpu().pc, 0x8E00);
    assert_eq!(m.tstates(), 14_339); // 3582*4 + 11
}

#[test]
fn keyboard_and_border_out_programs() {
    // LD A,0xFE; IN A,(0xFE) — строка 0, нажата Z -> A = 0xBD
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    m.poke_mem(0x8000, 0x3E);
    m.poke_mem(0x8001, 0xFE);
    m.poke_mem(0x8002, 0xDB);
    m.poke_mem(0x8003, 0xFE);
    m.set_key(SpectrumKey::Z, true);
    m.cpu_mut().pc = 0x8000;
    m.step_instruction();
    m.step_instruction();
    assert_eq!(m.cpu().a, 0xBD);
    // LD A,2; OUT (0xFE),A; JR $ -> бордюр красный с защёлки rel16 (x=120);
    // пиксели rel0..15 (x=88..119) ещё чёрные; rel180..223 (x=0..87) уже красные.
    let mut m = Machine::new(&[0u8; 0x4000], Config::default()).unwrap();
    let prog = [0x3E, 0x02, 0xD3, 0xFE, 0x18, 0xFE];
    for (i, b) in prog.iter().enumerate() {
        m.poke_mem(0x8000 + i as u16, *b);
    }
    m.cpu_mut().pc = 0x8000;
    m.run_frame();
    let fb = m.framebuffer();
    assert_eq!(fb[0], 0xD70000); // line 0, rel180 -> x=0 — уже после записи
    assert_eq!(fb[88], 0x000000); // rel0 -> x=88
    assert_eq!(fb[118], 0x000000); // rel15 -> x=118
    assert_eq!(fb[120], 0xD70000); // rel16 -> x=120 — новая защёлка
    assert_eq!(fb[300 * 448 + 200], 0xD70000); // нижний бордюр
}
