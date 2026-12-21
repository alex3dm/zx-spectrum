use super::test_support::{Access, Kind, TestBus};
use super::*;

#[test]
fn nop_fetches_and_advances_pc() {
    let mut bus = TestBus::new();
    bus.mem[0x0000] = 0x00;
    let mut cpu = Cpu::new();
    cpu.r = 0xFF;
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x0001);
    assert_eq!(cpu.tstates, 4);
    assert_eq!(cpu.r, 0x80); // бит 7 сохранён, младшие 7 бит обернулись
    assert_eq!(bus.log, vec![Access { t: 0, kind: Kind::Fetch, addr: 0x0000, value: 0x00, wait: 0 }]);
}

#[test]
fn bus_wait_states_extend_m_cycle() {
    let mut bus = TestBus::new();
    bus.wait = 2;
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(cpu.tstates, 6);
    assert_eq!(bus.log[0].wait, 2);
}

#[test]
fn new_cpu_zeroes_registers_and_sets_sp() {
    let cpu = Cpu::new();
    assert_eq!((cpu.a, cpu.f, cpu.b, cpu.c, cpu.pc, cpu.tstates), (0, 0, 0, 0, 0, 0));
    assert_eq!(cpu.sp, 0xFFFF);
    assert!(!cpu.iff1 && !cpu.iff2 && !cpu.halted && !cpu.ei_delay && !cpu.nmi_pending && !cpu.q && cpu.im == 0);
}

#[test]
fn ld_r_r_and_ld_r_n() {
    let mut bus = TestBus::new();
    bus.mem[0x0100..0x0103].copy_from_slice(&[0x41, 0x06, 0x9A]); // LD B,C ; LD B,0x9A
    let mut cpu = Cpu::new(); cpu.pc = 0x0100; cpu.b = 0x12; cpu.c = 0x34;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (0x34, 0x0101, 4));
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (0x9A, 0x0103, 11)); // 4 + 7
    assert_eq!(bus.log.last().unwrap(), &Access { t: 8, kind: Kind::Read, addr: 0x0102, value: 0x9A, wait: 0 });
}

#[test]
fn ld_a_hl_and_ld_hl_n_timing_with_accesses() {
    let mut bus = TestBus::new();
    bus.mem[0x0200..0x0203].copy_from_slice(&[0x7E, 0x36, 0x9A]); // LD A,(HL) ; LD (HL),0x9A
    bus.mem[0x4000] = 0xAB;
    let mut cpu = Cpu::new(); cpu.pc = 0x0200; cpu.h = 0x40; cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates), (0xAB, 7));
    assert_eq!(&bus.log[0..2], &[
        Access { t: 0, kind: Kind::Fetch, addr: 0x0200, value: 0x7E, wait: 0 },
        Access { t: 4, kind: Kind::Read, addr: 0x4000, value: 0xAB, wait: 0 }]);
    bus.log.clear();
    cpu.step(&mut bus);
    assert_eq!(bus.mem[0x4000], 0x9A);
    assert_eq!(cpu.tstates, 17); // 7 + 10
    assert_eq!(&bus.log[0..3], &[
        Access { t: 7, kind: Kind::Fetch, addr: 0x0201, value: 0x36, wait: 0 },
        Access { t: 11, kind: Kind::Read, addr: 0x0202, value: 0x9A, wait: 0 },
        Access { t: 14, kind: Kind::Write, addr: 0x4000, value: 0x9A, wait: 0 }]);
}

#[test]
fn ld_a_nn_ld_nn_a_and_wz() {
    let mut bus = TestBus::new();
    bus.mem[0..3].copy_from_slice(&[0x3A, 0x34, 0x12]); // LD A,(0x1234)
    bus.mem[0x1234] = 0x77;
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.pc, cpu.tstates, cpu.wz), (0x77, 3, 13, 0x1235));
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0x32, 0x34, 0x12]); // LD (0x1234),A
    let mut cpu = Cpu::new(); cpu.a = 0x77;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x1234], cpu.tstates, cpu.wz), (0x77, 13, 0x7735)); // WZ=(A<<8)|((nn+1)&0xFF)
}

#[test]
fn push_bc_and_pop_de_timing_and_wrap() {
    let mut bus = TestBus::new();
    bus.mem[0..2].copy_from_slice(&[0xC5, 0xD1]); // PUSH BC ; POP DE
    let mut cpu = Cpu::new(); cpu.sp = 0x0000; cpu.b = 0x12; cpu.c = 0x34;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates), (0xFFFE, 11));
    assert_eq!((bus.mem[0xFFFF], bus.mem[0xFFFE]), (0x12, 0x34));
    assert_eq!((bus.log[1].t, bus.log[2].t), (5, 8)); // 1 internal + записи 3+3
    cpu.step(&mut bus);
    assert_eq!((cpu.d, cpu.e, cpu.sp, cpu.tstates), (0x12, 0x34, 0x0000, 21));
}

#[test]
fn ld_mem_bc_de_a_and_a_from_bc_de_wz() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0x02; // LD (BC),A
    let mut cpu = Cpu::new(); cpu.b = 0x12; cpu.c = 0x34; cpu.a = 0xAB; cpu.f = 0x5A;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x1234], cpu.tstates, cpu.wz, cpu.f), (0xAB, 7, 0xAB35, 0x5A));
    assert_eq!(bus.log[1], Access { t: 4, kind: Kind::Write, addr: 0x1234, value: 0xAB, wait: 0 });

    let mut bus = TestBus::new();
    bus.mem[0] = 0x12; // LD (DE),A
    let mut cpu = Cpu::new(); cpu.d = 0x34; cpu.e = 0x56; cpu.a = 0xCD;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x3456], cpu.tstates, cpu.wz), (0xCD, 7, 0xCD57));

    let mut bus = TestBus::new();
    bus.mem[0] = 0x0A; // LD A,(BC)
    bus.mem[0x1234] = 0x77;
    let mut cpu = Cpu::new(); cpu.b = 0x12; cpu.c = 0x34; cpu.f = 0x5A;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.wz, cpu.f), (0x77, 7, 0x1235, 0x5A));
    assert_eq!(bus.log[1], Access { t: 4, kind: Kind::Read, addr: 0x1234, value: 0x77, wait: 0 });

    let mut bus = TestBus::new();
    bus.mem[0] = 0x1A; // LD A,(DE)
    bus.mem[0x3456] = 0x88;
    let mut cpu = Cpu::new(); cpu.d = 0x34; cpu.e = 0x56;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.wz), (0x88, 7, 0x3457));
}

#[test]
fn ld_hl_nn_and_ld_nn_hl_timing_and_order() {
    let mut bus = TestBus::new();
    bus.mem[0..3].copy_from_slice(&[0x2A, 0x34, 0x12]); // LD HL,(0x1234)
    bus.mem[0x1234] = 0x34;
    bus.mem[0x1235] = 0x12;
    let mut cpu = Cpu::new(); cpu.f = 0xA5;
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.l, cpu.pc, cpu.tstates, cpu.wz, cpu.f), (0x12, 0x34, 3, 16, 0x1235, 0xA5));
    assert_eq!(&bus.log[1..3], &[
        Access { t: 4, kind: Kind::Read, addr: 0x0001, value: 0x34, wait: 0 },
        Access { t: 7, kind: Kind::Read, addr: 0x0002, value: 0x12, wait: 0 }]);
    assert_eq!(bus.log[3], Access { t: 10, kind: Kind::Read, addr: 0x1234, value: 0x34, wait: 0 });
    assert_eq!(bus.log[4], Access { t: 13, kind: Kind::Read, addr: 0x1235, value: 0x12, wait: 0 });

    let mut bus = TestBus::new();
    bus.mem[0..3].copy_from_slice(&[0x22, 0x34, 0x12]); // LD (0x1234),HL
    let mut cpu = Cpu::new(); cpu.h = 0x12; cpu.l = 0x34;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x1234], bus.mem[0x1235], cpu.tstates, cpu.wz), (0x34, 0x12, 16, 0x1235));
    assert_eq!(&bus.log[1..3], &[
        Access { t: 4, kind: Kind::Read, addr: 0x0001, value: 0x34, wait: 0 },
        Access { t: 7, kind: Kind::Read, addr: 0x0002, value: 0x12, wait: 0 }]);
    assert_eq!(bus.log[3], Access { t: 10, kind: Kind::Write, addr: 0x1234, value: 0x34, wait: 0 });
    assert_eq!(bus.log[4], Access { t: 13, kind: Kind::Write, addr: 0x1235, value: 0x12, wait: 0 });
}

#[test]
fn ld_dd_nn_timing() {
    let mut bus = TestBus::new();
    bus.mem[..12].copy_from_slice(&[
        0x01, 0x34, 0x12, // LD BC,0x1234
        0x11, 0x78, 0x56, // LD DE,0x5678
        0x21, 0xBC, 0x9A, // LD HL,0x9ABC
        0x31, 0xFF, 0xFF, // LD SP,0xFFFF
    ]);
    let mut cpu = Cpu::new(); cpu.f = 0x3C;
    for _ in 0..4 { cpu.step(&mut bus); }
    assert_eq!((cpu.b, cpu.c), (0x12, 0x34));
    assert_eq!((cpu.d, cpu.e), (0x56, 0x78));
    assert_eq!((cpu.h, cpu.l), (0x9A, 0xBC));
    assert_eq!(cpu.sp, 0xFFFF);
    assert_eq!((cpu.pc, cpu.tstates, cpu.f), (12, 40, 0x3C));
    // second instruction: fetch на t=10, lo на t=14, hi на t=17
    assert_eq!(&bus.log[3..6], &[
        Access { t: 10, kind: Kind::Fetch, addr: 0x0003, value: 0x11, wait: 0 },
        Access { t: 14, kind: Kind::Read, addr: 0x0004, value: 0x78, wait: 0 },
        Access { t: 17, kind: Kind::Read, addr: 0x0005, value: 0x56, wait: 0 }]);
}

#[test]
fn ld_sp_hl_timing() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xF9; // LD SP,HL
    let mut cpu = Cpu::new(); cpu.h = 0x12; cpu.l = 0x34; cpu.f = 0x81;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.pc, cpu.tstates, cpu.f), (0x1234, 1, 6, 0x81));
    assert_eq!(bus.log.len(), 1); // только fetch, затем 2 internal
}

#[test]
fn push_af_pop_af_loads_all_flag_bits_and_clears_q() {
    let mut bus = TestBus::new();
    bus.mem[0..2].copy_from_slice(&[0xF5, 0xF1]); // PUSH AF ; POP AF
    let mut cpu = Cpu::new(); cpu.a = 0x42; cpu.f = 0xFF; cpu.sp = 0x4000; cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates, cpu.a, cpu.f), (0x3FFE, 11, 0x42, 0xFF));
    assert_eq!((bus.mem[0x3FFF], bus.mem[0x3FFE]), (0x42, 0xFF));
    assert!(!cpu.q);
    cpu.a = 0; cpu.f = 0; cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates, cpu.a, cpu.f), (0x4000, 21, 0x42, 0xFF));
    assert!(!cpu.q);
}

#[test]
fn ex_de_hl_swaps_registers() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xEB; // EX DE,HL
    let mut cpu = Cpu::new();
    cpu.d = 0x12; cpu.e = 0x34; cpu.h = 0x56; cpu.l = 0x78; cpu.f = 0x55;
    cpu.step(&mut bus);
    assert_eq!((cpu.d, cpu.e, cpu.h, cpu.l, cpu.f, cpu.tstates), (0x56, 0x78, 0x12, 0x34, 0x55, 4));
}

#[test]
fn ex_af_af_alt_swaps_and_clears_q() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0x08; // EX AF,AF'
    let mut cpu = Cpu::new();
    cpu.a = 0x11; cpu.f = 0x22; cpu.a_alt = 0x33; cpu.f_alt = 0x44; cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.a_alt, cpu.f_alt, cpu.tstates), (0x33, 0x44, 0x11, 0x22, 4));
    assert!(!cpu.q);
}

#[test]
fn exx_swaps_alt_registers() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xD9; // EXX
    let mut cpu = Cpu::new();
    cpu.b = 1; cpu.c = 2; cpu.d = 3; cpu.e = 4; cpu.h = 5; cpu.l = 6;
    cpu.b_alt = 0x11; cpu.c_alt = 0x22; cpu.d_alt = 0x33;
    cpu.e_alt = 0x44; cpu.h_alt = 0x55; cpu.l_alt = 0x66;
    cpu.a = 0x99; cpu.f = 0x88;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l), (0x11, 0x22, 0x33, 0x44, 0x55, 0x66));
    assert_eq!((cpu.b_alt, cpu.c_alt, cpu.d_alt, cpu.e_alt, cpu.h_alt, cpu.l_alt), (1, 2, 3, 4, 5, 6));
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x99, 0x88, 4));
}

#[test]
fn ex_sp_hl_timing_and_wz() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xE3; // EX (SP),HL
    bus.mem[0x4000] = 0x34;
    bus.mem[0x4001] = 0x12;
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000; cpu.h = 0xAB; cpu.l = 0xCD; cpu.f = 0x5A; cpu.wz = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.l, cpu.sp, cpu.tstates, cpu.wz, cpu.f), (0x12, 0x34, 0x4000, 19, 0x4000, 0x5A));
    assert_eq!((bus.mem[0x4000], bus.mem[0x4001]), (0xCD, 0xAB));
    let kinds_addrs: Vec<(Kind, u16, u8)> = bus.log.iter().map(|a| (a.kind, a.addr, a.value)).collect();
    assert_eq!(kinds_addrs, vec![
        (Kind::Fetch, 0x0000, 0xE3),
        (Kind::Read, 0x4000, 0x34),
        (Kind::Read, 0x4001, 0x12),
        (Kind::Write, 0x4001, 0xAB),
        (Kind::Write, 0x4000, 0xCD),
    ]);
}

#[test]
fn ld_r_hl_r_and_r_r_hl_are_7t() {
    let mut bus = TestBus::new();
    bus.mem[0..2].copy_from_slice(&[0x70, 0x4E]); // LD (HL),B ; LD C,(HL)
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0x00; cpu.b = 0x99; cpu.f = 0xC3;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.tstates, cpu.f), (0x99, 7, 0xC3));
    assert_eq!(bus.log[1], Access { t: 4, kind: Kind::Write, addr: 0x4000, value: 0x99, wait: 0 });
    bus.mem[0x4000] = 0x77;
    cpu.step(&mut bus);
    assert_eq!((cpu.c, cpu.tstates, cpu.f), (0x77, 14, 0xC3));
    assert_eq!(bus.log[3], Access { t: 11, kind: Kind::Read, addr: 0x4000, value: 0x77, wait: 0 });
}
