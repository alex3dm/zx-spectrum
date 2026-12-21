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

#[test]
fn add_adc_sub_sbc_flags() {
    // (код, (a, b, carry_in), (a', F'), T)
    type Case = (&'static [u8], (u8, u8, u8), (u8, u8), u64);
    let cases: &[Case] = &[
        (&[0x80], (0x3A, 0xC6, 0), (0x00, 0x51), 4),       // ADD A,B: Z|H|C
        (&[0xCE, 0x0F], (0x00, 0x00, 1), (0x10, 0x10), 7), // ADC A,0x0F: H
        (&[0x90], (0x10, 0x20, 0), (0xF0, 0xA3), 4),       // SUB B: S|Y|N|C
        (&[0x98], (0x00, 0x00, 1), (0xFF, 0xBB), 4),       // SBC B: S|Y|H|X|N|C
    ];
    for &(code, (a, b, cin), (exp_a, exp_f), t) in cases {
        let mut bus = TestBus::new(); bus.mem[..code.len()].copy_from_slice(code);
        let mut cpu = Cpu::new(); cpu.a = a; cpu.b = b; cpu.f = if cin == 1 { FLAG_C } else { 0 };
        cpu.step(&mut bus);
        assert_eq!((cpu.a, cpu.f, cpu.tstates), (exp_a, exp_f, t), "opcode {:#04x}", code[0]);
        assert!(cpu.q, "opcode {:#04x}", code[0]);
    }
}

#[test]
fn logic_ops_and_cp_flags() {
    let mut bus = TestBus::new();
    bus.mem[..6].copy_from_slice(&[0xA0, 0xAF, 0xB1, 0xB8, 0xFE, 0x02]); // AND B; XOR A; OR C; CP B; CP 0x02
    let mut cpu = Cpu::new(); cpu.a = 0xF0; cpu.b = 0x3C;
    cpu.step(&mut bus); assert_eq!((cpu.a, cpu.f), (0x30, 0x34)); // AND: Y|H|P
    cpu.step(&mut bus); assert_eq!((cpu.a, cpu.f), (0x00, 0x44)); // XOR A: Z|P
    cpu.a = 0x01; cpu.c = 0x02;
    cpu.step(&mut bus); assert_eq!((cpu.a, cpu.f), (0x03, 0x04)); // OR C: P (0x03 — чётная)
    cpu.a = 0x10; cpu.b = 0x02;
    cpu.step(&mut bus); assert_eq!((cpu.a, cpu.f), (0x10, 0x12)); // CP B: X/Y из операнда 0x02, H|N
    cpu.a = 0x10;
    cpu.step(&mut bus); assert_eq!((cpu.a, cpu.f), (0x10, 0x12)); // CP 0x02: то же
}

#[test]
fn inc_dec_daa_cpl() {
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0x04, 0x35, 0xC6, 0x15, 0x27]); // INC B; DEC (HL); ADD A,0x15; DAA
    let mut cpu = Cpu::new(); cpu.b = 0x7F; cpu.f = FLAG_C; cpu.h = 0x40; cpu.l = 0x00;
    bus.mem[0x4000] = 0x01;
    cpu.step(&mut bus); // INC B: S|H|PV|C(старый)
    assert_eq!((cpu.b, cpu.f, cpu.tstates), (0x80, 0x95, 4));
    cpu.step(&mut bus); // DEC (HL): Z|N|C(старый), 11 T
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates), (0x00, 0x43, 15));
    cpu.a = 0x15; cpu.f = 0;
    cpu.step(&mut bus); // ADD A,0x15 -> 0x2A, F=0x28, tstates 22
    cpu.step(&mut bus); // DAA -> 0x30, F=0x34, tstates 26
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x30, 0x34, 26));
    // CPL: A=0xAA -> 0x55; S,Z,P/V,C сохраняются; H=1,N=1; X/Y результата 0x55 = 0
    let mut bus = TestBus::new(); bus.mem[0] = 0x2F;
    let mut cpu = Cpu::new(); cpu.a = 0xAA; cpu.f = FLAG_C | FLAG_S | FLAG_Z | FLAG_H;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x55, 0xD3));
}

#[test]
fn scf_ccf_use_q_for_xy() {
    // Q=0: X/Y = биты 5,3 от (F | A)
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0x37, 0x3F]); // SCF; CCF
    let mut cpu = Cpu::new(); cpu.a = 0x00; cpu.f = 0x28; cpu.q = false;
    cpu.step(&mut bus); // SCF: X/Y=0x28, C=1, H=0, N=0
    assert_eq!((cpu.f, cpu.q, cpu.tstates), (0x29, true, 4));
    cpu.f = 0x28; cpu.a = 0x00; cpu.q = false;
    cpu.step(&mut bus); // CCF: старый C=0 -> C=1, H=0; X/Y=0x28
    assert_eq!((cpu.f, cpu.q), (0x29, true));
    // Q=1: X/Y только из A
    cpu.a = 0x00; cpu.f = 0x28; cpu.q = true; cpu.pc = 0;
    let mut bus = TestBus::new(); bus.mem[0] = 0x37;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.q), (0x01, true));
    // после EX AF,AF' Q=0, даже если F изменился
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0x08, 0x37]);
    let mut cpu = Cpu::new(); cpu.a = 0; cpu.f_alt = 0x28; cpu.q = true;
    cpu.step(&mut bus); // EX AF,AF' -> f=0x28, q=false
    cpu.step(&mut bus); // SCF: X/Y из (F|A)=0x28
    assert_eq!((cpu.f, cpu.q), (0x29, true));
}

#[test]
fn alu_hl_and_immediate_timing() {
    // ADD A,(HL) (0x86): 7 T, чтение (HL) на t=4
    let mut bus = TestBus::new();
    bus.mem[0] = 0x86;
    bus.mem[0x4000] = 0x11;
    let mut cpu = Cpu::new(); cpu.a = 0x22; cpu.h = 0x40; cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x33, 0x20, 7));
    assert_eq!(bus.log[1], Access { t: 4, kind: Kind::Read, addr: 0x4000, value: 0x11, wait: 0 });

    // ADC A,n (0xCE 0x00) с C=1: 7 T, чтение операнда на t=4
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCE, 0x00]);
    let mut cpu = Cpu::new(); cpu.a = 0xFF; cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.pc, cpu.tstates), (0x00, 0x51, 2, 7)); // Z|H|C
    assert_eq!(bus.log[1], Access { t: 4, kind: Kind::Read, addr: 0x0001, value: 0x00, wait: 0 });

    // CP n (0xFE 0x02): 7 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFE, 0x02]);
    let mut cpu = Cpu::new(); cpu.a = 0x10;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x10, 0x12, 7));

    // SUB (HL) (0x96): 7 T, результат в A
    let mut bus = TestBus::new();
    bus.mem[0] = 0x96; bus.mem[0x4000] = 0x01;
    let mut cpu = Cpu::new(); cpu.a = 0x01; cpu.h = 0x40; cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x00, 0x42, 7)); // Z|N
    assert_eq!(bus.log[1].t, 4);
}

#[test]
fn inc_dec_r_timing_and_flags() {
    // INC B: 0x7F -> 0x80 (S|H|PV), C сохраняется, 4 T
    let mut bus = TestBus::new(); bus.mem[0] = 0x04;
    let mut cpu = Cpu::new(); cpu.b = 0x7F; cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.q), (0x80, 0x95, 4, true));

    // DEC B: 0x80 -> 0x7F (Y|H|X|PV|N), C сохраняется, 4 T
    let mut bus = TestBus::new(); bus.mem[0] = 0x05;
    let mut cpu = Cpu::new(); cpu.b = 0x80; cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.q), (0x7F, 0x3F, 4, true));

    // INC A / DEC C: 0x0F -> 0x10 (H), 0x01 -> 0x00 (Z|N), 4 T каждая
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0x3C, 0x0D]); // INC A ; DEC C
    let mut cpu = Cpu::new(); cpu.a = 0x0F; cpu.c = 0x01; cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x10, 0x10));
    cpu.step(&mut bus);
    assert_eq!((cpu.c, cpu.f, cpu.tstates), (0x00, 0x42, 8));
}

#[test]
fn inc_dec_all_registers() {
    let regs = [0u8, 1, 2, 3, 4, 5, 7];
    let mut cpu = Cpu::new();
    cpu.b = 0x10; cpu.c = 0x20; cpu.d = 0x30; cpu.e = 0x40;
    cpu.h = 0x50; cpu.l = 0x60; cpu.a = 0x70;
    let mut bus = TestBus::new();
    for (i, &r) in regs.iter().enumerate() {
        bus.mem[i] = 0x04 | (r << 3); // INC r
    }
    for _ in 0..regs.len() { cpu.step(&mut bus); }
    assert_eq!((cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a), (0x11, 0x21, 0x31, 0x41, 0x51, 0x61, 0x71));

    let mut bus = TestBus::new();
    cpu.pc = 0;
    for (i, &r) in regs.iter().enumerate() {
        bus.mem[i] = 0x05 | (r << 3); // DEC r
    }
    for _ in 0..regs.len() { cpu.step(&mut bus); }
    assert_eq!((cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a), (0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70));
}

#[test]
fn inc_dec_hl_timing_and_accesses() {
    // INC (HL) (0x34): 0x0F -> 0x10, H, 11 T; чтение t=4, запись t=7; старый C сохранён
    let mut bus = TestBus::new();
    bus.mem[0] = 0x34;
    bus.mem[0x4000] = 0x0F;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0x00; cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q), (0x10, 0x11, 11, true));
    assert_eq!(&bus.log[0..3], &[
        Access { t: 0, kind: Kind::Fetch, addr: 0x0000, value: 0x34, wait: 0 },
        Access { t: 4, kind: Kind::Read, addr: 0x4000, value: 0x0F, wait: 0 },
        Access { t: 7, kind: Kind::Write, addr: 0x4000, value: 0x10, wait: 0 },
    ]);

    // DEC (HL) (0x35): 0x80 -> 0x7F, Y|H|X|PV|N = 0x3E, 11 T
    let mut bus = TestBus::new();
    bus.mem[0] = 0x35;
    bus.mem[0x4000] = 0x80;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q), (0x7F, 0x3E, 11, true));
    assert_eq!(bus.log[2], Access { t: 7, kind: Kind::Write, addr: 0x4000, value: 0x7F, wait: 0 });
}

#[test]
fn daa_table_cases() {
    // (a, F до, a', F')
    let cases: &[(u8, u8, u8, u8)] = &[
        (0x12, FLAG_H, 0x18, 0x0C),                         // N=0, H=1: +06, X|PV
        (0x9A, 0, 0x00, 0x55),                              // N=0, high>9, low>9: +66, Z|H|PV|C
        (0x1B, FLAG_N | FLAG_H, 0x15, FLAG_N),              // N=1, H=1: -06
        (0x90, FLAG_N | FLAG_C, 0x30, 0x27),                // N=1, C=1: -60, Y|PV|N|C
    ];
    for &(a, f, exp_a, exp_f) in cases {
        let mut bus = TestBus::new(); bus.mem[0] = 0x27; // DAA
        let mut cpu = Cpu::new(); cpu.a = a; cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (exp_a, exp_f, 4, true),
                   "DAA a={a:#04x} f={f:#04x}");
    }
}

#[test]
fn accumulator_rotates_flags_and_timing() {
    // (opcode, a, F до, (a', F'))
    let cases: &[(u8, u8, u8, (u8, u8))] = &[
        // RLCA: 0x81 -> 0x03, C=1; S,Z,PV preserved, H=N=0, X/Y из результата = 0
        (0x07, 0x81, FLAG_S | FLAG_Z | FLAG_PV | FLAG_H | FLAG_N, (0x03, FLAG_S | FLAG_Z | FLAG_PV | FLAG_C)),
        // RLCA: 0x1C -> 0x38, C=0; X/Y из результата = Y|X
        (0x07, 0x1C, 0, (0x38, 0x28)),
        // RRCA: 0x01 -> 0x80, C=1; S не выставляется по результату, Z|PV preserved
        (0x0F, 0x01, FLAG_Z | FLAG_PV | FLAG_H | FLAG_N, (0x80, FLAG_Z | FLAG_PV | FLAG_C)),
        // RRCA: 0x60 -> 0x30, C=0; X/Y из результата = Y
        (0x0F, 0x60, 0, (0x30, 0x20)),
        // RLA: 0x80, old C=1 -> 0x01, C=1; S,Z,PV preserved, H=N=0
        (0x17, 0x80, FLAG_C | FLAG_S | FLAG_Z | FLAG_PV | FLAG_H | FLAG_N,
         (0x01, FLAG_S | FLAG_Z | FLAG_PV | FLAG_C)),
        // RLA: 0x14, old C=0 -> 0x28, C=0; X/Y из результата = Y|X
        (0x17, 0x14, 0, (0x28, 0x28)),
        // RRA: 0x01, old C=1 -> 0x80, C=1; S,Z,PV preserved, H=N=0
        (0x1F, 0x01, FLAG_C | FLAG_S | FLAG_Z | FLAG_PV | FLAG_H | FLAG_N,
         (0x80, FLAG_S | FLAG_Z | FLAG_PV | FLAG_C)),
        // RRA: 0x14, old C=0 -> 0x0A, C=0; X/Y из результата = X
        (0x1F, 0x14, 0, (0x0A, 0x08)),
    ];
    for &(op, a, f, (exp_a, exp_f)) in cases {
        let mut bus = TestBus::new(); bus.mem[0] = op;
        let mut cpu = Cpu::new(); cpu.a = a; cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (exp_a, exp_f, 4, true),
                   "opcode {op:#04x} a={a:#04x} f={f:#04x}");
    }
}

#[test]
fn ccf_with_old_carry_sets_h_and_clears_c() {
    let mut bus = TestBus::new(); bus.mem[0] = 0x3F; // CCF
    let mut cpu = Cpu::new();
    cpu.a = 0; cpu.f = FLAG_C | FLAG_S | FLAG_Z | FLAG_PV; cpu.q = false;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.q, cpu.tstates), (0xD4, true, 4));
}

#[test]
fn cb_rotates_reg_and_hl() {
    // RLC B (CB 00)
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x00]);
    let mut cpu = Cpu::new(); cpu.b = 0x81;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.r, cpu.q), (0x03, 0x05, 8, 2, true)); // C|P
    // RLC (HL) (CB 06): 15 T, чтение на t=8, запись на t=11
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x06]); bus.mem[0x4000] = 0x81;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates), (0x03, 0x05, 15));
    assert_eq!((bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind), (8, Kind::Read, 11, Kind::Write));
    // SLL B (CB 30): вдвигает 1
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x30]);
    let mut cpu = Cpu::new(); cpu.b = 0x80;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f), (0x01, 0x01));
    // SRA (HL) (CB 2E): 0x81 -> 0xC0, S|P|C
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x2E]); bus.mem[0x4000] = 0x81;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates), (0xC0, 0x85, 15));
}

#[test]
fn cb_bit_res_set() {
    // BIT 0,B (CB 40): Z=0,H=1, C сохраняется, X/Y из B
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x40]);
    let mut cpu = Cpu::new(); cpu.b = 0x01; cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q), (0x11, 8, true));
    // BIT 7,A (CB 7F): при установленном бите 7 выставляется S
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x7F]);
    let mut cpu = Cpu::new(); cpu.a = 0x80; cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(cpu.f, 0x91);
    // BIT 0,(HL) (CB 46): X/Y из старшего байта WZ, 12 T, чтение на t=8
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x46]); bus.mem[0x4000] = 0x01;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.wz = 0x2801;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q, bus.log[2].t), (0x38, 12, true, 8)); // WZ hi=0x28 -> Y|X|H
    // RES 0,(HL) (CB 86): флаги и q не меняются, 15 T
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x86]); bus.mem[0x4000] = 0xFF;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.f = 0x12;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q), (0xFE, 0x12, 15, false));
    // SET 0,A (CB C7): 8 T
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0xC7]);
    let mut cpu = Cpu::new(); cpu.a = 0xFE;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates), (0xFF, 8));
}

#[test]
fn cb_rotates_reg_all_kinds() {
    // (opcode, value, F до, (value', F'))
    let cases: &[(u8, u8, u8, u8, u8)] = &[
        (0x00, 0x01, FLAG_C, 0x02, 0x00),      // RLC B: carry_in игнорируется
        (0x00, 0x81, 0, 0x03, 0x05),           // RLC B: 0x81 -> 0x03, C|P
        (0x00, 0x14, 0xDF, 0x28, 0x2C),        // RLC B: X/Y из результата, старые S/Z/H/N/C/PV сброшены
        (0x08, 0x02, FLAG_C, 0x01, 0x00),      // RRC B: carry_in игнорируется
        (0x08, 0x81, 0, 0xC0, 0x85),           // RRC B: S|P|C
        (0x10, 0x81, 0, 0x02, 0x01),           // RL B: старый C=0
        (0x10, 0x81, FLAG_C, 0x03, 0x05),      // RL B: старый C=1
        (0x18, 0x81, 0, 0x40, 0x01),           // RR B: старый C=0
        (0x18, 0x01, FLAG_C, 0x80, 0x81),      // RR B: старый C=1 -> S|C
        (0x20, 0x81, 0, 0x02, 0x01),           // SLA B
        (0x20, 0x80, 0, 0x00, 0x45),           // SLA B: Z|P|C
        (0x28, 0x80, FLAG_C, 0xC0, 0x84),      // SRA B: carry_in игнорируется
        (0x28, 0x81, 0, 0xC0, 0x85),           // SRA B: S|P|C
        (0x30, 0x80, 0, 0x01, 0x01),           // SLL B: вдвигает 1
        (0x38, 0x81, 0, 0x40, 0x01),           // SRL B
        (0x38, 0x01, 0, 0x00, 0x45),           // SRL B: Z|P|C
    ];
    for &(op, v, f, exp_v, exp_f) in cases {
        let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, op]);
        let mut cpu = Cpu::new(); cpu.b = v; cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.q, cpu.r), (exp_v, exp_f, 8, true, 2), "opcode {op:#04x}");
    }
}

#[test]
fn cb_rotates_hl_all_kinds() {
    // (opcode, value, F до, (value', F'))
    let cases: &[(u8, u8, u8, u8, u8)] = &[
        (0x06, 0x81, 0, 0x03, 0x05),           // RLC (HL)
        (0x0E, 0x81, 0, 0xC0, 0x85),           // RRC (HL)
        (0x16, 0x81, 0, 0x02, 0x01),           // RL (HL): старый C=0
        (0x16, 0x81, FLAG_C, 0x03, 0x05),      // RL (HL): старый C=1
        (0x1E, 0x81, 0, 0x40, 0x01),           // RR (HL): старый C=0
        (0x1E, 0x01, FLAG_C, 0x80, 0x81),      // RR (HL): старый C=1
        (0x26, 0x14, FLAG_C, 0x28, 0x2C),      // SLA (HL): carry_in игнорируется, X/Y из результата
        (0x2E, 0x81, 0, 0xC0, 0x85),           // SRA (HL)
        (0x36, 0x80, 0, 0x01, 0x01),           // SLL (HL): вдвигает 1
        (0x3E, 0x80, 0, 0x40, 0x00),           // SRL (HL)
    ];
    for &(op, v, f, exp_v, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, op]);
        bus.mem[0x4000] = v;
        let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q, cpu.r), (exp_v, exp_f, 15, true, 2), "opcode {op:#04x}");
        assert_eq!((bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind),
                   (8, Kind::Read, 11, Kind::Write), "opcode {op:#04x}");
    }
}

#[test]
fn cb_bit_flag_rules() {
    // (bit, B, F до, F после) — BIT bit,B
    let cases: &[(u8, u8, u8, u8)] = &[
        (0, 0x24, 0xDB, 0x75),         // бит 0 сброшен: Z|PV|H + X/Y из B, C сохранён, S/N сброшены
        (7, 0x80, 0, 0x90),            // бит 7 установлен: S|H
        (7, 0x80, FLAG_C, 0x91),       // бит 7 установлен: S|H|C
        (7, 0x28, FLAG_C, 0x7D),       // бит 7 сброшен: Z|PV|H + X/Y из B + C
        (3, 0x08, 0, 0x18),            // бит 3 установлен: X|H
        (5, 0x20, 0, 0x30),            // бит 5 установлен: Y|H
        (4, 0x10, FLAG_C, 0x11),       // бит 4 установлен: H|C
        (6, 0x00, 0, 0x54),            // бит 6 сброшен: Z|PV|H
        (2, 0x04, FLAG_C, 0x11),       // бит 2 установлен: H|C
    ];
    for &(bit, b, f, exp_f) in cases {
        let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x40 | (bit << 3)]);
        let mut cpu = Cpu::new(); cpu.b = b; cpu.f = f; cpu.wz = 0x1234;
        cpu.step(&mut bus);
        assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.q, cpu.wz), (b, exp_f, 8, true, 0x1234),
                   "bit {bit} b={b:#04x} f={f:#04x}");
    }
}

#[test]
fn cb_bit_all_registers_and_hl_wz() {
    // BIT 7 для всех регистров z != 6: X/Y из значения, Z|PV|H|C
    let zs = [0u8, 1, 2, 3, 4, 5, 7];
    let mut bus = TestBus::new();
    for (i, &z) in zs.iter().enumerate() {
        bus.mem[2 * i..2 * i + 2].copy_from_slice(&[0xCB, 0x78 | z]); // BIT 7,r
    }
    let mut cpu = Cpu::new();
    cpu.b = 0x28; cpu.c = 0x28; cpu.d = 0x28; cpu.e = 0x28;
    cpu.h = 0x28; cpu.l = 0x28; cpu.a = 0x28; cpu.f = FLAG_C;
    for _ in 0..zs.len() {
        cpu.step(&mut bus);
        assert_eq!((cpu.f, cpu.q), (0x7D, true));
    }
    assert_eq!((cpu.pc, cpu.tstates, cpu.r), (14, 56, 14));

    // BIT 7,(HL): бит установлен, X/Y из старшего байта WZ, C сохраняется, 12 T, без записи
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x7E]); bus.mem[0x4000] = 0x80;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.f = FLAG_C; cpu.wz = 0x28FF;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q, cpu.r, cpu.wz), (0xB9, 12, true, 2, 0x28FF));
    assert_eq!((bus.log.len(), bus.log[2].t, bus.log[2].kind), (3, 8, Kind::Read));

    // BIT 0,(HL): бит сброшен -> Z|PV|H + C, X/Y из WZ hi=0x00
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xCB, 0x46]); bus.mem[0x4000] = 0x28;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.f = FLAG_C; cpu.wz = 0x0001;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q, cpu.wz), (0x55, 12, true, 0x0001));
    assert!(bus.log.iter().all(|a| a.kind != Kind::Write));
}

#[test]
fn cb_res_set_regs_and_hl() {
    // RES 3 для каждого регистра z != 6: флаги/WZ неизменны, q=false, 8 T
    let zs = [0u8, 1, 2, 3, 4, 5, 7];
    let mut bus = TestBus::new();
    for (i, &z) in zs.iter().enumerate() {
        bus.mem[2 * i..2 * i + 2].copy_from_slice(&[0xCB, 0x98 | z]); // RES 3,r
    }
    let mut cpu = Cpu::new();
    cpu.b = 0xFF; cpu.c = 0xFF; cpu.d = 0xFF; cpu.e = 0xFF; cpu.h = 0xFF; cpu.l = 0xFF; cpu.a = 0xFF;
    cpu.f = 0xA5; cpu.wz = 0x1234; cpu.q = true;
    for _ in 0..zs.len() {
        cpu.step(&mut bus);
        assert_eq!((cpu.f, cpu.wz, cpu.q), (0xA5, 0x1234, false));
    }
    assert_eq!((cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a), (0xF7, 0xF7, 0xF7, 0xF7, 0xF7, 0xF7, 0xF7));
    assert_eq!((cpu.pc, cpu.tstates, cpu.r), (14, 56, 14));

    // SET 4 для каждого регистра z != 6
    let mut bus = TestBus::new();
    for (i, &z) in zs.iter().enumerate() {
        bus.mem[2 * i..2 * i + 2].copy_from_slice(&[0xCB, 0xE0 | z]); // SET 4,r
    }
    let mut cpu = Cpu::new(); cpu.f = 0x5A;
    for _ in 0..zs.len() { cpu.step(&mut bus); }
    assert_eq!((cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a), (0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10));
    assert_eq!((cpu.f, cpu.wz, cpu.q, cpu.tstates), (0x5A, 0, false, 56));

    // RES/SET (HL) для всех битов: 15 T, чтение t=8, запись t=11, флаги/WZ неизменны, q=false
    for bit in 0u8..8 {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, 0x80 | (bit << 3) | 6]); // RES bit,(HL)
        bus.mem[0x4000] = 0xFF;
        let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.f = 0xA5; cpu.wz = 0x1234; cpu.q = true;
        cpu.step(&mut bus);
        assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
                   (!(1u8 << bit), 0xA5, 15, false, 0x1234, 2));
        assert_eq!((bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind),
                   (8, Kind::Read, 11, Kind::Write));

        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, 0xC0 | (bit << 3) | 6]); // SET bit,(HL)
        let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0; cpu.f = 0xA5; cpu.wz = 0x1234;
        cpu.step(&mut bus);
        assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q, cpu.wz),
                   (1u8 << bit, 0xA5, 15, false, 0x1234));
    }
}

#[test]
fn cb_all_256_opcodes_execute() {
    for op in 0u8..=255 {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, op]);
        bus.mem[0x4000] = 0x5A;
        let mut cpu = Cpu::new();
        cpu.h = 0x40; cpu.l = 0; cpu.f = FLAG_C; cpu.wz = 0x2801;
        cpu.step(&mut bus);
        let exp_t = match op >> 6 {
            0 | 2 | 3 if op & 7 == 6 => 15,
            1 if op & 7 == 6 => 12,
            _ => 8,
        };
        assert_eq!((cpu.pc, cpu.tstates, cpu.r), (2, exp_t, 2), "opcode {op:#04x}");
        assert_eq!(cpu.q, matches!(op >> 6, 0 | 1), "opcode {op:#04x}");
    }
}

#[test]
fn jp_jr_djnz_flow_and_timing() {
    // JR +5 (18 05) из 0x8000: смещение на t=4, итого 12 T, WZ=0x8007
    let mut bus = TestBus::new(); bus.mem[0x8000..0x8002].copy_from_slice(&[0x18, 0x05]);
    let mut cpu = Cpu::new(); cpu.pc = 0x8000;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.wz, bus.log[1].t), (0x8007, 12, 0x8007, 4));
    // JR NZ,+5 при Z=1: не переход, 7 T, WZ не меняется
    let mut bus = TestBus::new(); bus.mem[0x8000..0x8002].copy_from_slice(&[0x20, 0x05]);
    let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.f = FLAG_Z; cpu.wz = 0x1111;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.wz), (0x8002, 7, 0x1111));
    // JR -2 (18 FE) с PC=0xFFFF: выборка через 0xFFFF -> 0x0000, цель 0xFFFF
    let mut bus = TestBus::new(); bus.mem[0xFFFF] = 0x18; bus.mem[0x0000] = 0xFE;
    let mut cpu = Cpu::new(); cpu.pc = 0xFFFF;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0xFFFF, 12));
    // DJNZ -2 (10 FE) из 0x8000: B=2 -> 13 T с переходом; B=1 -> 8 T без
    let mut bus = TestBus::new(); bus.mem[0x8000..0x8002].copy_from_slice(&[0x10, 0xFE]);
    let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.b = 2;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (1, 0x8000, 13));
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (0, 0x8002, 21));
    // JP NZ,0x1234 при Z=1: 10 T, PC=0x0003
    let mut bus = TestBus::new(); bus.mem[..3].copy_from_slice(&[0xC2, 0x34, 0x12]);
    let mut cpu = Cpu::new(); cpu.f = FLAG_Z;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0x0003, 10));
    // JP (HL) (E9): 4 T
    let mut bus = TestBus::new(); bus.mem[0] = 0xE9;
    let mut cpu = Cpu::new(); cpu.h = 0x40; cpu.l = 0x10;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0x4010, 4));
}

#[test]
fn call_ret_rst_and_timing() {
    // CALL 0x8020 (CD 20 80) из 0x8000, SP=0x9000: 17 T, WZ=0x8020
    let mut bus = TestBus::new(); bus.mem[0x8000..0x8003].copy_from_slice(&[0xCD, 0x20, 0x80]);
    let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.sp = 0x9000;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz), (0x8020, 0x8FFE, 17, 0x8020));
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x03)); // возврат 0x8003
    assert_eq!((bus.log[1].t, bus.log[2].t, bus.log[3].t, bus.log[4].t), (4, 7, 11, 14));
    // RET (C9) из 0x8020: 10 T, WZ = адрес возврата
    let mut bus = TestBus::new(); bus.mem[0x8020] = 0xC9; bus.mem[0x8FFE] = 0x03; bus.mem[0x8FFF] = 0x80;
    cpu.pc = 0x8020; cpu.sp = 0x8FFE;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz), (0x8003, 0x9000, 27, 0x8003));
    // CALL NZ,0x1234 при Z=1: 10 T, без записи в стек
    let mut bus = TestBus::new(); bus.mem[..3].copy_from_slice(&[0xC4, 0x34, 0x12]);
    let mut cpu = Cpu::new(); cpu.f = FLAG_Z; cpu.sp = 0x9000;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0003, 0x9000, 10));
    assert!(bus.log.iter().all(|a| a.kind != Kind::Write));
    // RET Z (C8) при Z=1: 11 T, чтения на t=5 и t=8; SP=0xFFFE -> 0x0000
    let mut bus = TestBus::new(); bus.mem[0] = 0xC8; bus.mem[0xFFFE] = 0x00; bus.mem[0xFFFF] = 0x00;
    let mut cpu = Cpu::new(); cpu.sp = 0xFFFE; cpu.f = FLAG_Z;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0000, 0x0000, 11));
    assert_eq!((bus.log[1].t, bus.log[2].t), (5, 8));
    // RET NC (D0) при C=1: 5 T, PC=1
    let mut bus = TestBus::new(); bus.mem[..2].copy_from_slice(&[0xD0, 0x00]);
    let mut cpu = Cpu::new(); cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0001, 0xFFFF, 5));
    // RST 0x38 (FF) из 0x8000: 11 T, PC=0x0038, возврат 0x8001
    let mut bus = TestBus::new(); bus.mem[0x8000] = 0xFF;
    let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.sp = 0x9000;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0038, 0x8FFE, 11));
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x01));
}

#[test]
fn jp_cc_all_conditions_and_jp_nn() {
    // (cc, флаг, при котором условие истинно) для NZ,Z,NC,C,PO,PE,P,M
    let masks = [FLAG_Z, FLAG_Z, FLAG_C, FLAG_C, FLAG_PV, FLAG_PV, FLAG_S, FLAG_S];
    for cc in 0u8..8 {
        let flag = masks[cc as usize];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        let op = 0xC2 | (cc << 3);
        // взят: PC=nn, WZ=nn, 10 T, флаги и q не меняются
        let mut bus = TestBus::new(); bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.f = taken_f | FLAG_H; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q), (0x1234, 10, 0x1234, taken_f | FLAG_H, false), "cc {cc}");
        assert_eq!((bus.log[1].t, bus.log[2].t), (4, 7), "cc {cc}");
        // не взят: PC=после операнда, WZ=nn всё равно, 10 T
        let mut bus = TestBus::new(); bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.f = not_taken_f | FLAG_H; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q), (0x8003, 10, 0x1234, not_taken_f | FLAG_H, false), "cc {cc}");
    }

    // JP nn (C3): PC=nn, WZ=nn, 10 T; выборка через 0xFFFF -> 0x0000
    let mut bus = TestBus::new(); bus.mem[0xFFFF] = 0xC3; bus.mem[0x0000] = 0x34; bus.mem[0x0001] = 0x12;
    let mut cpu = Cpu::new(); cpu.pc = 0xFFFF; cpu.f = 0x5A; cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q), (0x1234, 10, 0x1234, 0x5A, false));
    assert_eq!((bus.log[1].t, bus.log[1].addr, bus.log[2].t, bus.log[2].addr), (4, 0x0000, 7, 0x0001));

    // JP (HL) не меняет WZ и флаги
    let mut bus = TestBus::new(); bus.mem[0] = 0xE9;
    let mut cpu = Cpu::new(); cpu.h = 0x12; cpu.l = 0x34; cpu.wz = 0x7777; cpu.f = 0x5A; cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q), (0x1234, 4, 0x7777, 0x5A, false));
}

#[test]
fn jr_cc_all_conditions() {
    // cc -> opcode: NZ 0x20, Z 0x28, NC 0x30, C 0x38
    let ops = [0x20u8, 0x28, 0x30, 0x38];
    let masks = [FLAG_Z, FLAG_Z, FLAG_C, FLAG_C];
    for cc in 0usize..4 {
        let flag = masks[cc];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        // взят: цель 0x8002+5=0x8007, 12 T, WZ=цель; чтение e на t=4
        let mut bus = TestBus::new(); bus.mem[0x8000..0x8002].copy_from_slice(&[ops[cc], 0x05]);
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.f = taken_f | FLAG_S; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q), (0x8007, 12, 0x8007, taken_f | FLAG_S, false), "cc {cc}");
        assert_eq!(bus.log[1].t, 4);
        // не взят: PC=0x8002, 7 T, WZ не меняется
        let mut bus = TestBus::new(); bus.mem[0x8000..0x8002].copy_from_slice(&[ops[cc], 0x05]);
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.f = not_taken_f | FLAG_S; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q), (0x8002, 7, 0x1111, not_taken_f | FLAG_S, false), "cc {cc}");
    }
}

#[test]
fn call_cc_all_conditions() {
    let masks = [FLAG_Z, FLAG_Z, FLAG_C, FLAG_C, FLAG_PV, FLAG_PV, FLAG_S, FLAG_S];
    for cc in 0u8..8 {
        let flag = masks[cc as usize];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        let op = 0xC4 | (cc << 3);
        // взят: 17 T, возврат 0x8003 на стек, PC=nn, WZ=nn
        let mut bus = TestBus::new(); bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.sp = 0x9000;
        cpu.f = taken_f | FLAG_N; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
                   (0x1234, 0x8FFE, 17, 0x1234, taken_f | FLAG_N, false), "cc {cc}");
        assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x03), "cc {cc}");
        assert_eq!((bus.log[3].t, bus.log[3].kind, bus.log[4].t, bus.log[4].kind),
                   (11, Kind::Write, 14, Kind::Write), "cc {cc}");
        // не взят: 10 T, стек и память не тронуты, WZ=nn
        let mut bus = TestBus::new(); bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.sp = 0x9000;
        cpu.f = not_taken_f | FLAG_N; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
                   (0x8003, 0x9000, 10, 0x1234, not_taken_f | FLAG_N, false), "cc {cc}");
        assert!(bus.log.iter().all(|a| a.kind != Kind::Write), "cc {cc}");
    }
}

#[test]
fn ret_cc_all_conditions() {
    let masks = [FLAG_Z, FLAG_Z, FLAG_C, FLAG_C, FLAG_PV, FLAG_PV, FLAG_S, FLAG_S];
    for cc in 0u8..8 {
        let flag = masks[cc as usize];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        let op = 0xC0 | (cc << 3);
        // взят: 11 T, чтения на t=5 и t=8, PC=0x1234, WZ=PC, SP+=2
        let mut bus = TestBus::new();
        bus.mem[0] = op; bus.mem[0x9000] = 0x34; bus.mem[0x9001] = 0x12;
        let mut cpu = Cpu::new(); cpu.sp = 0x9000;
        cpu.f = taken_f | FLAG_H; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
                   (0x1234, 0x9002, 11, 0x1234, taken_f | FLAG_H, false), "cc {cc}");
        assert_eq!((bus.log[1].t, bus.log[1].kind, bus.log[2].t, bus.log[2].kind),
                   (5, Kind::Read, 8, Kind::Read), "cc {cc}");
        // не взят: 5 T, SP/PC/WZ не меняются
        let mut bus = TestBus::new(); bus.mem[0] = op;
        let mut cpu = Cpu::new(); cpu.sp = 0x9000;
        cpu.f = not_taken_f | FLAG_H; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
                   (0x0001, 0x9000, 5, 0x1111, not_taken_f | FLAG_H, false), "cc {cc}");
        assert_eq!(bus.log.len(), 1, "cc {cc}");
    }
}

#[test]
fn rst_all_vectors() {
    for p in 0u8..8 {
        let op = 0xC7 | (p << 3);
        let mut bus = TestBus::new(); bus.mem[0x8000] = op;
        let mut cpu = Cpu::new(); cpu.pc = 0x8000; cpu.sp = 0x9000;
        cpu.f = 0x2A; cpu.q = true; cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
                   (u16::from(p) * 8, 0x8FFE, 11, u16::from(p) * 8, 0x2A, false), "p {p}");
        assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x01), "p {p}");
        assert_eq!((bus.log.len(), bus.log[1].t), (3, 5), "p {p}"); // fetch, запись hi t=5, запись lo t=8
    }
}

#[test]
fn jumps_calls_returns_wrap_pc_and_sp() {
    // CALL с PC=0xFFFF и SP=0x0001: возврат 0x0002 пишется в 0x0000/0xFFFF, SP=0xFFFF
    let mut bus = TestBus::new();
    bus.mem[0xFFFF] = 0xCD; bus.mem[0x0000] = 0x34; bus.mem[0x0001] = 0x12;
    let mut cpu = Cpu::new(); cpu.pc = 0xFFFF; cpu.sp = 0x0001;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz), (0x1234, 0xFFFF, 17, 0x1234));
    assert_eq!((bus.mem[0x0000], bus.mem[0xFFFF]), (0x00, 0x02)); // hi в sp-1=0x0000, lo в sp-2=0xFFFF

    // RET по адресу 0xFFFF: выборка переходит на 0x0000; SP=0x0001 -> 0x0003
    let mut bus = TestBus::new();
    bus.mem[0xFFFF] = 0xC9; bus.mem[0x0001] = 0x34; bus.mem[0x0002] = 0x12;
    let mut cpu = Cpu::new(); cpu.pc = 0xFFFF; cpu.sp = 0x0001;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates, cpu.wz), (0x1234, 0x0003, 10, 0x1234));
}
