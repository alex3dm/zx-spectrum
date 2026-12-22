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
    assert_eq!(
        bus.log,
        vec![Access {
            t: 0,
            kind: Kind::Fetch,
            addr: 0x0000,
            value: 0x00,
            wait: 0
        }]
    );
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
    assert_eq!(
        (cpu.a, cpu.f, cpu.b, cpu.c, cpu.pc, cpu.tstates),
        (0, 0, 0, 0, 0, 0)
    );
    assert_eq!(cpu.sp, 0xFFFF);
    assert!(
        !cpu.iff1
            && !cpu.iff2
            && !cpu.halted
            && !cpu.ei_delay
            && !cpu.nmi_pending
            && !cpu.q
            && cpu.im == 0
    );
}

#[test]
fn ld_r_r_and_ld_r_n() {
    let mut bus = TestBus::new();
    bus.mem[0x0100..0x0103].copy_from_slice(&[0x41, 0x06, 0x9A]); // LD B,C ; LD B,0x9A
    let mut cpu = Cpu::new();
    cpu.pc = 0x0100;
    cpu.b = 0x12;
    cpu.c = 0x34;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (0x34, 0x0101, 4));
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (0x9A, 0x0103, 11)); // 4 + 7
    assert_eq!(
        bus.log.last().unwrap(),
        &Access {
            t: 8,
            kind: Kind::Read,
            addr: 0x0102,
            value: 0x9A,
            wait: 0
        }
    );
}

#[test]
fn ld_a_hl_and_ld_hl_n_timing_with_accesses() {
    let mut bus = TestBus::new();
    bus.mem[0x0200..0x0203].copy_from_slice(&[0x7E, 0x36, 0x9A]); // LD A,(HL) ; LD (HL),0x9A
    bus.mem[0x4000] = 0xAB;
    let mut cpu = Cpu::new();
    cpu.pc = 0x0200;
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates), (0xAB, 7));
    assert_eq!(
        &bus.log[0..2],
        &[
            Access {
                t: 0,
                kind: Kind::Fetch,
                addr: 0x0200,
                value: 0x7E,
                wait: 0
            },
            Access {
                t: 4,
                kind: Kind::Read,
                addr: 0x4000,
                value: 0xAB,
                wait: 0
            }
        ]
    );
    bus.log.clear();
    cpu.step(&mut bus);
    assert_eq!(bus.mem[0x4000], 0x9A);
    assert_eq!(cpu.tstates, 17); // 7 + 10
    assert_eq!(
        &bus.log[0..3],
        &[
            Access {
                t: 7,
                kind: Kind::Fetch,
                addr: 0x0201,
                value: 0x36,
                wait: 0
            },
            Access {
                t: 11,
                kind: Kind::Read,
                addr: 0x0202,
                value: 0x9A,
                wait: 0
            },
            Access {
                t: 14,
                kind: Kind::Write,
                addr: 0x4000,
                value: 0x9A,
                wait: 0
            }
        ]
    );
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
    let mut cpu = Cpu::new();
    cpu.a = 0x77;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x1234], cpu.tstates, cpu.wz), (0x77, 13, 0x7735)); // WZ=(A<<8)|((nn+1)&0xFF)
}

#[test]
fn push_bc_and_pop_de_timing_and_wrap() {
    let mut bus = TestBus::new();
    bus.mem[0..2].copy_from_slice(&[0xC5, 0xD1]); // PUSH BC ; POP DE
    let mut cpu = Cpu::new();
    cpu.sp = 0x0000;
    cpu.b = 0x12;
    cpu.c = 0x34;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates), (0xFFFE, 11));
    assert_eq!((bus.mem[0xFFFF], bus.mem[0xFFFE]), (0x12, 0x34));
    assert_eq!((bus.log[1].t, bus.log[2].t), (5, 8)); // 1 internal + записи 3+3
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.d, cpu.e, cpu.sp, cpu.tstates),
        (0x12, 0x34, 0x0000, 21)
    );
}

#[test]
fn ld_mem_bc_de_a_and_a_from_bc_de_wz() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0x02; // LD (BC),A
    let mut cpu = Cpu::new();
    cpu.b = 0x12;
    cpu.c = 0x34;
    cpu.a = 0xAB;
    cpu.f = 0x5A;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x1234], cpu.tstates, cpu.wz, cpu.f),
        (0xAB, 7, 0xAB35, 0x5A)
    );
    assert_eq!(
        bus.log[1],
        Access {
            t: 4,
            kind: Kind::Write,
            addr: 0x1234,
            value: 0xAB,
            wait: 0
        }
    );

    let mut bus = TestBus::new();
    bus.mem[0] = 0x12; // LD (DE),A
    let mut cpu = Cpu::new();
    cpu.d = 0x34;
    cpu.e = 0x56;
    cpu.a = 0xCD;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x3456], cpu.tstates, cpu.wz), (0xCD, 7, 0xCD57));

    let mut bus = TestBus::new();
    bus.mem[0] = 0x0A; // LD A,(BC)
    bus.mem[0x1234] = 0x77;
    let mut cpu = Cpu::new();
    cpu.b = 0x12;
    cpu.c = 0x34;
    cpu.f = 0x5A;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.wz, cpu.f), (0x77, 7, 0x1235, 0x5A));
    assert_eq!(
        bus.log[1],
        Access {
            t: 4,
            kind: Kind::Read,
            addr: 0x1234,
            value: 0x77,
            wait: 0
        }
    );

    let mut bus = TestBus::new();
    bus.mem[0] = 0x1A; // LD A,(DE)
    bus.mem[0x3456] = 0x88;
    let mut cpu = Cpu::new();
    cpu.d = 0x34;
    cpu.e = 0x56;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.wz), (0x88, 7, 0x3457));
}

#[test]
fn ld_hl_nn_and_ld_nn_hl_timing_and_order() {
    let mut bus = TestBus::new();
    bus.mem[0..3].copy_from_slice(&[0x2A, 0x34, 0x12]); // LD HL,(0x1234)
    bus.mem[0x1234] = 0x34;
    bus.mem[0x1235] = 0x12;
    let mut cpu = Cpu::new();
    cpu.f = 0xA5;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.pc, cpu.tstates, cpu.wz, cpu.f),
        (0x12, 0x34, 3, 16, 0x1235, 0xA5)
    );
    assert_eq!(
        &bus.log[1..3],
        &[
            Access {
                t: 4,
                kind: Kind::Read,
                addr: 0x0001,
                value: 0x34,
                wait: 0
            },
            Access {
                t: 7,
                kind: Kind::Read,
                addr: 0x0002,
                value: 0x12,
                wait: 0
            }
        ]
    );
    assert_eq!(
        bus.log[3],
        Access {
            t: 10,
            kind: Kind::Read,
            addr: 0x1234,
            value: 0x34,
            wait: 0
        }
    );
    assert_eq!(
        bus.log[4],
        Access {
            t: 13,
            kind: Kind::Read,
            addr: 0x1235,
            value: 0x12,
            wait: 0
        }
    );

    let mut bus = TestBus::new();
    bus.mem[0..3].copy_from_slice(&[0x22, 0x34, 0x12]); // LD (0x1234),HL
    let mut cpu = Cpu::new();
    cpu.h = 0x12;
    cpu.l = 0x34;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x1234], bus.mem[0x1235], cpu.tstates, cpu.wz),
        (0x34, 0x12, 16, 0x1235)
    );
    assert_eq!(
        &bus.log[1..3],
        &[
            Access {
                t: 4,
                kind: Kind::Read,
                addr: 0x0001,
                value: 0x34,
                wait: 0
            },
            Access {
                t: 7,
                kind: Kind::Read,
                addr: 0x0002,
                value: 0x12,
                wait: 0
            }
        ]
    );
    assert_eq!(
        bus.log[3],
        Access {
            t: 10,
            kind: Kind::Write,
            addr: 0x1234,
            value: 0x34,
            wait: 0
        }
    );
    assert_eq!(
        bus.log[4],
        Access {
            t: 13,
            kind: Kind::Write,
            addr: 0x1235,
            value: 0x12,
            wait: 0
        }
    );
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
    let mut cpu = Cpu::new();
    cpu.f = 0x3C;
    for _ in 0..4 {
        cpu.step(&mut bus);
    }
    assert_eq!((cpu.b, cpu.c), (0x12, 0x34));
    assert_eq!((cpu.d, cpu.e), (0x56, 0x78));
    assert_eq!((cpu.h, cpu.l), (0x9A, 0xBC));
    assert_eq!(cpu.sp, 0xFFFF);
    assert_eq!((cpu.pc, cpu.tstates, cpu.f), (12, 40, 0x3C));
    // second instruction: fetch на t=10, lo на t=14, hi на t=17
    assert_eq!(
        &bus.log[3..6],
        &[
            Access {
                t: 10,
                kind: Kind::Fetch,
                addr: 0x0003,
                value: 0x11,
                wait: 0
            },
            Access {
                t: 14,
                kind: Kind::Read,
                addr: 0x0004,
                value: 0x78,
                wait: 0
            },
            Access {
                t: 17,
                kind: Kind::Read,
                addr: 0x0005,
                value: 0x56,
                wait: 0
            }
        ]
    );
}

#[test]
fn ld_sp_hl_timing() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xF9; // LD SP,HL
    let mut cpu = Cpu::new();
    cpu.h = 0x12;
    cpu.l = 0x34;
    cpu.f = 0x81;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.pc, cpu.tstates, cpu.f), (0x1234, 1, 6, 0x81));
    assert_eq!(bus.log.len(), 1); // только fetch, затем 2 internal
}

#[test]
fn push_af_pop_af_loads_all_flag_bits_and_clears_q() {
    let mut bus = TestBus::new();
    bus.mem[0..2].copy_from_slice(&[0xF5, 0xF1]); // PUSH AF ; POP AF
    let mut cpu = Cpu::new();
    cpu.a = 0x42;
    cpu.f = 0xFF;
    cpu.sp = 0x4000;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.sp, cpu.tstates, cpu.a, cpu.f),
        (0x3FFE, 11, 0x42, 0xFF)
    );
    assert_eq!((bus.mem[0x3FFF], bus.mem[0x3FFE]), (0x42, 0xFF));
    assert!(!cpu.q);
    cpu.a = 0;
    cpu.f = 0;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.sp, cpu.tstates, cpu.a, cpu.f),
        (0x4000, 21, 0x42, 0xFF)
    );
    assert!(!cpu.q);
}

#[test]
fn ex_de_hl_swaps_registers() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xEB; // EX DE,HL
    let mut cpu = Cpu::new();
    cpu.d = 0x12;
    cpu.e = 0x34;
    cpu.h = 0x56;
    cpu.l = 0x78;
    cpu.f = 0x55;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.d, cpu.e, cpu.h, cpu.l, cpu.f, cpu.tstates),
        (0x56, 0x78, 0x12, 0x34, 0x55, 4)
    );
}

#[test]
fn ex_af_af_alt_swaps_and_clears_q() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0x08; // EX AF,AF'
    let mut cpu = Cpu::new();
    cpu.a = 0x11;
    cpu.f = 0x22;
    cpu.a_alt = 0x33;
    cpu.f_alt = 0x44;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.a_alt, cpu.f_alt, cpu.tstates),
        (0x33, 0x44, 0x11, 0x22, 4)
    );
    assert!(!cpu.q);
}

#[test]
fn exx_swaps_alt_registers() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xD9; // EXX
    let mut cpu = Cpu::new();
    cpu.b = 1;
    cpu.c = 2;
    cpu.d = 3;
    cpu.e = 4;
    cpu.h = 5;
    cpu.l = 6;
    cpu.b_alt = 0x11;
    cpu.c_alt = 0x22;
    cpu.d_alt = 0x33;
    cpu.e_alt = 0x44;
    cpu.h_alt = 0x55;
    cpu.l_alt = 0x66;
    cpu.a = 0x99;
    cpu.f = 0x88;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l),
        (0x11, 0x22, 0x33, 0x44, 0x55, 0x66)
    );
    assert_eq!(
        (
            cpu.b_alt, cpu.c_alt, cpu.d_alt, cpu.e_alt, cpu.h_alt, cpu.l_alt
        ),
        (1, 2, 3, 4, 5, 6)
    );
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x99, 0x88, 4));
}

#[test]
fn ex_sp_hl_timing_and_wz() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0xE3; // EX (SP),HL
    bus.mem[0x4000] = 0x34;
    bus.mem[0x4001] = 0x12;
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.h = 0xAB;
    cpu.l = 0xCD;
    cpu.f = 0x5A;
    cpu.wz = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.sp, cpu.tstates, cpu.wz, cpu.f),
        (0x12, 0x34, 0x4000, 19, 0x1234, 0x5A)
    );
    assert_eq!((bus.mem[0x4000], bus.mem[0x4001]), (0xCD, 0xAB));
    let kinds_addrs: Vec<(Kind, u16, u8)> =
        bus.log.iter().map(|a| (a.kind, a.addr, a.value)).collect();
    assert_eq!(
        kinds_addrs,
        vec![
            (Kind::Fetch, 0x0000, 0xE3),
            (Kind::Read, 0x4000, 0x34),
            (Kind::Read, 0x4001, 0x12),
            (Kind::Write, 0x4001, 0xAB),
            (Kind::Write, 0x4000, 0xCD),
        ]
    );
}

#[test]
fn ex_sp_hl_wz_observed_by_bit_hl_xy() {
    let mut bus = TestBus::new();
    // EX (SP),HL; BIT 0,(HL)
    bus.mem[..3].copy_from_slice(&[0xE3, 0xCB, 0x46]);
    bus.mem[0x4000] = 0x34;
    bus.mem[0x4001] = 0x28; // значение со стека = 0x2834 -> новый HL и WZ
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.l, cpu.wz), (0x28, 0x34, 0x2834));
    // HL = 0x2834; BIT 0,(HL) читает 0x01: X/Y из старшего байта WZ=0x28
    bus.mem[0x2834] = 0x01;
    cpu.step(&mut bus);
    // H=0x10, X/Y=0x28 (если бы WZ был старым SP=0x4000, X/Y были бы 0)
    assert_eq!((cpu.f, cpu.wz), (FLAG_H | FLAG_X | FLAG_Y, 0x2834));
    assert_eq!(bus.log.last().unwrap().addr, 0x2834);
}

#[test]
fn ld_r_hl_r_and_r_r_hl_are_7t() {
    let mut bus = TestBus::new();
    bus.mem[0..2].copy_from_slice(&[0x70, 0x4E]); // LD (HL),B ; LD C,(HL)
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.b = 0x99;
    cpu.f = 0xC3;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.tstates, cpu.f), (0x99, 7, 0xC3));
    assert_eq!(
        bus.log[1],
        Access {
            t: 4,
            kind: Kind::Write,
            addr: 0x4000,
            value: 0x99,
            wait: 0
        }
    );
    bus.mem[0x4000] = 0x77;
    cpu.step(&mut bus);
    assert_eq!((cpu.c, cpu.tstates, cpu.f), (0x77, 14, 0xC3));
    assert_eq!(
        bus.log[3],
        Access {
            t: 11,
            kind: Kind::Read,
            addr: 0x4000,
            value: 0x77,
            wait: 0
        }
    );
}

#[test]
fn add_adc_sub_sbc_flags() {
    // (код, (a, b, carry_in), (a', F'), T)
    type Case = (&'static [u8], (u8, u8, u8), (u8, u8), u64);
    let cases: &[Case] = &[
        (&[0x80], (0x3A, 0xC6, 0), (0x00, 0x51), 4), // ADD A,B: Z|H|C
        (&[0xCE, 0x0F], (0x00, 0x00, 1), (0x10, 0x10), 7), // ADC A,0x0F: H
        (&[0x90], (0x10, 0x20, 0), (0xF0, 0xA3), 4), // SUB B: S|Y|N|C
        (&[0x98], (0x00, 0x00, 1), (0xFF, 0xBB), 4), // SBC B: S|Y|H|X|N|C
    ];
    for &(code, (a, b, cin), (exp_a, exp_f), t) in cases {
        let mut bus = TestBus::new();
        bus.mem[..code.len()].copy_from_slice(code);
        let mut cpu = Cpu::new();
        cpu.a = a;
        cpu.b = b;
        cpu.f = if cin == 1 { FLAG_C } else { 0 };
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.a, cpu.f, cpu.tstates),
            (exp_a, exp_f, t),
            "opcode {:#04x}",
            code[0]
        );
        assert!(cpu.q, "opcode {:#04x}", code[0]);
    }
}

#[test]
fn logic_ops_and_cp_flags() {
    let mut bus = TestBus::new();
    bus.mem[..6].copy_from_slice(&[0xA0, 0xAF, 0xB1, 0xB8, 0xFE, 0x02]); // AND B; XOR A; OR C; CP B; CP 0x02
    let mut cpu = Cpu::new();
    cpu.a = 0xF0;
    cpu.b = 0x3C;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x30, 0x34)); // AND: Y|H|P
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x00, 0x44)); // XOR A: Z|P
    cpu.a = 0x01;
    cpu.c = 0x02;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x03, 0x04)); // OR C: P (0x03 — чётная)
    cpu.a = 0x10;
    cpu.b = 0x02;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x10, 0x12)); // CP B: X/Y из операнда 0x02, H|N
    cpu.a = 0x10;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x10, 0x12)); // CP 0x02: то же
}

#[test]
fn inc_dec_daa_cpl() {
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0x04, 0x35, 0xC6, 0x15, 0x27]); // INC B; DEC (HL); ADD A,0x15; DAA
    let mut cpu = Cpu::new();
    cpu.b = 0x7F;
    cpu.f = FLAG_C;
    cpu.h = 0x40;
    cpu.l = 0x00;
    bus.mem[0x4000] = 0x01;
    cpu.step(&mut bus); // INC B: S|H|PV|C(старый)
    assert_eq!((cpu.b, cpu.f, cpu.tstates), (0x80, 0x95, 4));
    cpu.step(&mut bus); // DEC (HL): Z|N|C(старый), 11 T
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates), (0x00, 0x43, 15));
    cpu.a = 0x15;
    cpu.f = 0;
    cpu.step(&mut bus); // ADD A,0x15 -> 0x2A, F=0x28, tstates 22
    cpu.step(&mut bus); // DAA -> 0x30, F=0x34, tstates 26
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x30, 0x34, 26));
    // CPL: A=0xAA -> 0x55; S,Z,P/V,C сохраняются; H=1,N=1; X/Y результата 0x55 = 0
    let mut bus = TestBus::new();
    bus.mem[0] = 0x2F;
    let mut cpu = Cpu::new();
    cpu.a = 0xAA;
    cpu.f = FLAG_C | FLAG_S | FLAG_Z | FLAG_H;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x55, 0xD3));
}

#[test]
fn scf_ccf_use_q_for_xy() {
    // Q=0: X/Y = биты 5,3 от (F | A)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x37, 0x3F]); // SCF; CCF
    let mut cpu = Cpu::new();
    cpu.a = 0x00;
    cpu.f = 0x28;
    cpu.q = false;
    cpu.step(&mut bus); // SCF: X/Y=0x28, C=1, H=0, N=0
    assert_eq!((cpu.f, cpu.q, cpu.tstates), (0x29, true, 4));
    cpu.f = 0x28;
    cpu.a = 0x00;
    cpu.q = false;
    cpu.step(&mut bus); // CCF: старый C=0 -> C=1, H=0; X/Y=0x28
    assert_eq!((cpu.f, cpu.q), (0x29, true));
    // Q=1: X/Y только из A
    cpu.a = 0x00;
    cpu.f = 0x28;
    cpu.q = true;
    cpu.pc = 0;
    let mut bus = TestBus::new();
    bus.mem[0] = 0x37;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.q), (0x01, true));
    // после EX AF,AF' Q=0, даже если F изменился
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x08, 0x37]);
    let mut cpu = Cpu::new();
    cpu.a = 0;
    cpu.f_alt = 0x28;
    cpu.q = true;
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
    let mut cpu = Cpu::new();
    cpu.a = 0x22;
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x33, 0x20, 7));
    assert_eq!(
        bus.log[1],
        Access {
            t: 4,
            kind: Kind::Read,
            addr: 0x4000,
            value: 0x11,
            wait: 0
        }
    );

    // ADC A,n (0xCE 0x00) с C=1: 7 T, чтение операнда на t=4
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCE, 0x00]);
    let mut cpu = Cpu::new();
    cpu.a = 0xFF;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.pc, cpu.tstates), (0x00, 0x51, 2, 7)); // Z|H|C
    assert_eq!(
        bus.log[1],
        Access {
            t: 4,
            kind: Kind::Read,
            addr: 0x0001,
            value: 0x00,
            wait: 0
        }
    );

    // CP n (0xFE 0x02): 7 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFE, 0x02]);
    let mut cpu = Cpu::new();
    cpu.a = 0x10;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x10, 0x12, 7));

    // SUB (HL) (0x96): 7 T, результат в A
    let mut bus = TestBus::new();
    bus.mem[0] = 0x96;
    bus.mem[0x4000] = 0x01;
    let mut cpu = Cpu::new();
    cpu.a = 0x01;
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x00, 0x42, 7)); // Z|N
    assert_eq!(bus.log[1].t, 4);
}

#[test]
fn inc_dec_r_timing_and_flags() {
    // INC B: 0x7F -> 0x80 (S|H|PV), C сохраняется, 4 T
    let mut bus = TestBus::new();
    bus.mem[0] = 0x04;
    let mut cpu = Cpu::new();
    cpu.b = 0x7F;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.q), (0x80, 0x95, 4, true));

    // DEC B: 0x80 -> 0x7F (Y|H|X|PV|N), C сохраняется, 4 T
    let mut bus = TestBus::new();
    bus.mem[0] = 0x05;
    let mut cpu = Cpu::new();
    cpu.b = 0x80;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f, cpu.tstates, cpu.q), (0x7F, 0x3F, 4, true));

    // INC A / DEC C: 0x0F -> 0x10 (H), 0x01 -> 0x00 (Z|N), 4 T каждая
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x3C, 0x0D]); // INC A ; DEC C
    let mut cpu = Cpu::new();
    cpu.a = 0x0F;
    cpu.c = 0x01;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f), (0x10, 0x10));
    cpu.step(&mut bus);
    assert_eq!((cpu.c, cpu.f, cpu.tstates), (0x00, 0x42, 8));
}

#[test]
fn inc_dec_all_registers() {
    let regs = [0u8, 1, 2, 3, 4, 5, 7];
    let mut cpu = Cpu::new();
    cpu.b = 0x10;
    cpu.c = 0x20;
    cpu.d = 0x30;
    cpu.e = 0x40;
    cpu.h = 0x50;
    cpu.l = 0x60;
    cpu.a = 0x70;
    let mut bus = TestBus::new();
    for (i, &r) in regs.iter().enumerate() {
        bus.mem[i] = 0x04 | (r << 3); // INC r
    }
    for _ in 0..regs.len() {
        cpu.step(&mut bus);
    }
    assert_eq!(
        (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a),
        (0x11, 0x21, 0x31, 0x41, 0x51, 0x61, 0x71)
    );

    let mut bus = TestBus::new();
    cpu.pc = 0;
    for (i, &r) in regs.iter().enumerate() {
        bus.mem[i] = 0x05 | (r << 3); // DEC r
    }
    for _ in 0..regs.len() {
        cpu.step(&mut bus);
    }
    assert_eq!(
        (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a),
        (0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70)
    );
}

#[test]
fn inc_dec_hl_timing_and_accesses() {
    // INC (HL) (0x34): 0x0F -> 0x10, H, 11 T; чтение t=4, internal(1), запись t=8
    let mut bus = TestBus::new();
    bus.mem[0] = 0x34;
    bus.mem[0x4000] = 0x0F;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q),
        (0x10, 0x11, 11, true)
    );
    assert_eq!(
        &bus.log[0..3],
        &[
            Access {
                t: 0,
                kind: Kind::Fetch,
                addr: 0x0000,
                value: 0x34,
                wait: 0
            },
            Access {
                t: 4,
                kind: Kind::Read,
                addr: 0x4000,
                value: 0x0F,
                wait: 0
            },
            Access {
                t: 8,
                kind: Kind::Write,
                addr: 0x4000,
                value: 0x10,
                wait: 0
            },
        ]
    );

    // DEC (HL) (0x35): 0x80 -> 0x7F, Y|H|X|PV|N = 0x3E, 11 T; запись t=8
    let mut bus = TestBus::new();
    bus.mem[0] = 0x35;
    bus.mem[0x4000] = 0x80;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q),
        (0x7F, 0x3E, 11, true)
    );
    assert_eq!(
        bus.log[2],
        Access {
            t: 8,
            kind: Kind::Write,
            addr: 0x4000,
            value: 0x7F,
            wait: 0
        }
    );
}

#[test]
fn daa_table_cases() {
    // (a, F до, a', F')
    let cases: &[(u8, u8, u8, u8)] = &[
        (0x12, FLAG_H, 0x18, 0x0C),            // N=0, H=1: +06, X|PV
        (0x9A, 0, 0x00, 0x55),                 // N=0, high>9, low>9: +66, Z|H|PV|C
        (0x1B, FLAG_N | FLAG_H, 0x15, FLAG_N), // N=1, H=1: -06
        (0x90, FLAG_N | FLAG_C, 0x30, 0x27),   // N=1, C=1: -60, Y|PV|N|C
    ];
    for &(a, f, exp_a, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[0] = 0x27; // DAA
        let mut cpu = Cpu::new();
        cpu.a = a;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.a, cpu.f, cpu.tstates, cpu.q),
            (exp_a, exp_f, 4, true),
            "DAA a={a:#04x} f={f:#04x}"
        );
    }
}

#[test]
fn accumulator_rotates_flags_and_timing() {
    // (opcode, a, F до, (a', F'))
    let cases: &[(u8, u8, u8, (u8, u8))] = &[
        // RLCA: 0x81 -> 0x03, C=1; S,Z,PV preserved, H=N=0, X/Y из результата = 0
        (
            0x07,
            0x81,
            FLAG_S | FLAG_Z | FLAG_PV | FLAG_H | FLAG_N,
            (0x03, FLAG_S | FLAG_Z | FLAG_PV | FLAG_C),
        ),
        // RLCA: 0x1C -> 0x38, C=0; X/Y из результата = Y|X
        (0x07, 0x1C, 0, (0x38, 0x28)),
        // RRCA: 0x01 -> 0x80, C=1; S не выставляется по результату, Z|PV preserved
        (
            0x0F,
            0x01,
            FLAG_Z | FLAG_PV | FLAG_H | FLAG_N,
            (0x80, FLAG_Z | FLAG_PV | FLAG_C),
        ),
        // RRCA: 0x60 -> 0x30, C=0; X/Y из результата = Y
        (0x0F, 0x60, 0, (0x30, 0x20)),
        // RLA: 0x80, old C=1 -> 0x01, C=1; S,Z,PV preserved, H=N=0
        (
            0x17,
            0x80,
            FLAG_C | FLAG_S | FLAG_Z | FLAG_PV | FLAG_H | FLAG_N,
            (0x01, FLAG_S | FLAG_Z | FLAG_PV | FLAG_C),
        ),
        // RLA: 0x14, old C=0 -> 0x28, C=0; X/Y из результата = Y|X
        (0x17, 0x14, 0, (0x28, 0x28)),
        // RRA: 0x01, old C=1 -> 0x80, C=1; S,Z,PV preserved, H=N=0
        (
            0x1F,
            0x01,
            FLAG_C | FLAG_S | FLAG_Z | FLAG_PV | FLAG_H | FLAG_N,
            (0x80, FLAG_S | FLAG_Z | FLAG_PV | FLAG_C),
        ),
        // RRA: 0x14, old C=0 -> 0x0A, C=0; X/Y из результата = X
        (0x1F, 0x14, 0, (0x0A, 0x08)),
    ];
    for &(op, a, f, (exp_a, exp_f)) in cases {
        let mut bus = TestBus::new();
        bus.mem[0] = op;
        let mut cpu = Cpu::new();
        cpu.a = a;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.a, cpu.f, cpu.tstates, cpu.q),
            (exp_a, exp_f, 4, true),
            "opcode {op:#04x} a={a:#04x} f={f:#04x}"
        );
    }
}

#[test]
fn ccf_with_old_carry_sets_h_and_clears_c() {
    let mut bus = TestBus::new();
    bus.mem[0] = 0x3F; // CCF
    let mut cpu = Cpu::new();
    cpu.a = 0;
    cpu.f = FLAG_C | FLAG_S | FLAG_Z | FLAG_PV;
    cpu.q = false;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.q, cpu.tstates), (0xD4, true, 4));
}

#[test]
fn cb_rotates_reg_and_hl() {
    // RLC B (CB 00)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x00]);
    let mut cpu = Cpu::new();
    cpu.b = 0x81;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.f, cpu.tstates, cpu.r, cpu.q),
        (0x03, 0x05, 8, 2, true)
    ); // C|P
    // RLC (HL) (CB 06): 15 T, чтение на t=8, internal(1), запись на t=12
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x06]);
    bus.mem[0x4000] = 0x81;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0x00;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates), (0x03, 0x05, 15));
    assert_eq!(
        (bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind),
        (8, Kind::Read, 12, Kind::Write)
    );
    // SLL B (CB 30): вдвигает 1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x30]);
    let mut cpu = Cpu::new();
    cpu.b = 0x80;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.f), (0x01, 0x01));
    // SRA (HL) (CB 2E): 0x81 -> 0xC0, S|P|C
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x2E]);
    bus.mem[0x4000] = 0x81;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.f, cpu.tstates), (0xC0, 0x85, 15));
}

#[test]
fn cb_bit_res_set() {
    // BIT 0,B (CB 40): Z=0,H=1, C сохраняется, X/Y из B
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x40]);
    let mut cpu = Cpu::new();
    cpu.b = 0x01;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q), (0x11, 8, true));
    // BIT 7,A (CB 7F): при установленном бите 7 выставляется S
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x7F]);
    let mut cpu = Cpu::new();
    cpu.a = 0x80;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(cpu.f, 0x91);
    // BIT 0,(HL) (CB 46): X/Y из старшего байта WZ, 12 T, чтение на t=8
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x46]);
    bus.mem[0x4000] = 0x01;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.wz = 0x2801;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.f, cpu.tstates, cpu.q, bus.log[2].t),
        (0x38, 12, true, 8)
    ); // WZ hi=0x28 -> Y|X|H
    // RES 0,(HL) (CB 86): флаги и q не меняются, 15 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x86]);
    bus.mem[0x4000] = 0xFF;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.f = 0x12;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q),
        (0xFE, 0x12, 15, false)
    );
    // SET 0,A (CB C7): 8 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0xC7]);
    let mut cpu = Cpu::new();
    cpu.a = 0xFE;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates), (0xFF, 8));
}

#[test]
fn cb_rotates_reg_all_kinds() {
    // (opcode, value, F до, (value', F'))
    let cases: &[(u8, u8, u8, u8, u8)] = &[
        (0x00, 0x01, FLAG_C, 0x02, 0x00), // RLC B: carry_in игнорируется
        (0x00, 0x81, 0, 0x03, 0x05),      // RLC B: 0x81 -> 0x03, C|P
        (0x00, 0x14, 0xDF, 0x28, 0x2C),   // RLC B: X/Y из результата, старые S/Z/H/N/C/PV сброшены
        (0x08, 0x02, FLAG_C, 0x01, 0x00), // RRC B: carry_in игнорируется
        (0x08, 0x81, 0, 0xC0, 0x85),      // RRC B: S|P|C
        (0x10, 0x81, 0, 0x02, 0x01),      // RL B: старый C=0
        (0x10, 0x81, FLAG_C, 0x03, 0x05), // RL B: старый C=1
        (0x18, 0x81, 0, 0x40, 0x01),      // RR B: старый C=0
        (0x18, 0x01, FLAG_C, 0x80, 0x81), // RR B: старый C=1 -> S|C
        (0x20, 0x81, 0, 0x02, 0x01),      // SLA B
        (0x20, 0x80, 0, 0x00, 0x45),      // SLA B: Z|P|C
        (0x28, 0x80, FLAG_C, 0xC0, 0x84), // SRA B: carry_in игнорируется
        (0x28, 0x81, 0, 0xC0, 0x85),      // SRA B: S|P|C
        (0x30, 0x80, 0, 0x01, 0x01),      // SLL B: вдвигает 1
        (0x38, 0x81, 0, 0x40, 0x01),      // SRL B
        (0x38, 0x01, 0, 0x00, 0x45),      // SRL B: Z|P|C
    ];
    for &(op, v, f, exp_v, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, op]);
        let mut cpu = Cpu::new();
        cpu.b = v;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.b, cpu.f, cpu.tstates, cpu.q, cpu.r),
            (exp_v, exp_f, 8, true, 2),
            "opcode {op:#04x}"
        );
    }
}

#[test]
fn cb_rotates_hl_all_kinds() {
    // (opcode, value, F до, (value', F'))
    let cases: &[(u8, u8, u8, u8, u8)] = &[
        (0x06, 0x81, 0, 0x03, 0x05),      // RLC (HL)
        (0x0E, 0x81, 0, 0xC0, 0x85),      // RRC (HL)
        (0x16, 0x81, 0, 0x02, 0x01),      // RL (HL): старый C=0
        (0x16, 0x81, FLAG_C, 0x03, 0x05), // RL (HL): старый C=1
        (0x1E, 0x81, 0, 0x40, 0x01),      // RR (HL): старый C=0
        (0x1E, 0x01, FLAG_C, 0x80, 0x81), // RR (HL): старый C=1
        (0x26, 0x14, FLAG_C, 0x28, 0x2C), // SLA (HL): carry_in игнорируется, X/Y из результата
        (0x2E, 0x81, 0, 0xC0, 0x85),      // SRA (HL)
        (0x36, 0x80, 0, 0x01, 0x01),      // SLL (HL): вдвигает 1
        (0x3E, 0x80, 0, 0x40, 0x00),      // SRL (HL)
    ];
    for &(op, v, f, exp_v, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, op]);
        bus.mem[0x4000] = v;
        let mut cpu = Cpu::new();
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q, cpu.r),
            (exp_v, exp_f, 15, true, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(
            (bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind),
            (8, Kind::Read, 12, Kind::Write),
            "opcode {op:#04x}"
        );
    }
}

#[test]
fn cb_bit_flag_rules() {
    // (bit, B, F до, F после) — BIT bit,B
    let cases: &[(u8, u8, u8, u8)] = &[
        (0, 0x24, 0xDB, 0x75), // бит 0 сброшен: Z|PV|H + X/Y из B, C сохранён, S/N сброшены
        (7, 0x80, 0, 0x90),    // бит 7 установлен: S|H
        (7, 0x80, FLAG_C, 0x91), // бит 7 установлен: S|H|C
        (7, 0x28, FLAG_C, 0x7D), // бит 7 сброшен: Z|PV|H + X/Y из B + C
        (3, 0x08, 0, 0x18),    // бит 3 установлен: X|H
        (5, 0x20, 0, 0x30),    // бит 5 установлен: Y|H
        (4, 0x10, FLAG_C, 0x11), // бит 4 установлен: H|C
        (6, 0x00, 0, 0x54),    // бит 6 сброшен: Z|PV|H
        (2, 0x04, FLAG_C, 0x11), // бит 2 установлен: H|C
    ];
    for &(bit, b, f, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, 0x40 | (bit << 3)]);
        let mut cpu = Cpu::new();
        cpu.b = b;
        cpu.f = f;
        cpu.wz = 0x1234;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.b, cpu.f, cpu.tstates, cpu.q, cpu.wz),
            (b, exp_f, 8, true, 0x1234),
            "bit {bit} b={b:#04x} f={f:#04x}"
        );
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
    cpu.b = 0x28;
    cpu.c = 0x28;
    cpu.d = 0x28;
    cpu.e = 0x28;
    cpu.h = 0x28;
    cpu.l = 0x28;
    cpu.a = 0x28;
    cpu.f = FLAG_C;
    for _ in 0..zs.len() {
        cpu.step(&mut bus);
        assert_eq!((cpu.f, cpu.q), (0x7D, true));
    }
    assert_eq!((cpu.pc, cpu.tstates, cpu.r), (14, 56, 14));

    // BIT 7,(HL): бит установлен, X/Y из старшего байта WZ, C сохраняется, 12 T, без записи
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x7E]);
    bus.mem[0x4000] = 0x80;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.f = FLAG_C;
    cpu.wz = 0x28FF;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.f, cpu.tstates, cpu.q, cpu.r, cpu.wz),
        (0xB9, 12, true, 2, 0x28FF)
    );
    assert_eq!(
        (bus.log.len(), bus.log[2].t, bus.log[2].kind),
        (3, 8, Kind::Read)
    );

    // BIT 0,(HL): бит сброшен -> Z|PV|H + C, X/Y из WZ hi=0x00
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xCB, 0x46]);
    bus.mem[0x4000] = 0x28;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.f = FLAG_C;
    cpu.wz = 0x0001;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.f, cpu.tstates, cpu.q, cpu.wz),
        (0x55, 12, true, 0x0001)
    );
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
    cpu.b = 0xFF;
    cpu.c = 0xFF;
    cpu.d = 0xFF;
    cpu.e = 0xFF;
    cpu.h = 0xFF;
    cpu.l = 0xFF;
    cpu.a = 0xFF;
    cpu.f = 0xA5;
    cpu.wz = 0x1234;
    cpu.q = true;
    for _ in 0..zs.len() {
        cpu.step(&mut bus);
        assert_eq!((cpu.f, cpu.wz, cpu.q), (0xA5, 0x1234, false));
    }
    assert_eq!(
        (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a),
        (0xF7, 0xF7, 0xF7, 0xF7, 0xF7, 0xF7, 0xF7)
    );
    assert_eq!((cpu.pc, cpu.tstates, cpu.r), (14, 56, 14));

    // SET 4 для каждого регистра z != 6
    let mut bus = TestBus::new();
    for (i, &z) in zs.iter().enumerate() {
        bus.mem[2 * i..2 * i + 2].copy_from_slice(&[0xCB, 0xE0 | z]); // SET 4,r
    }
    let mut cpu = Cpu::new();
    cpu.f = 0x5A;
    for _ in 0..zs.len() {
        cpu.step(&mut bus);
    }
    assert_eq!(
        (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a),
        (0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10)
    );
    assert_eq!((cpu.f, cpu.wz, cpu.q, cpu.tstates), (0x5A, 0, false, 56));

    // RES/SET (HL) для всех битов: 15 T, чтение t=8, internal(1), запись t=12,
    // флаги/WZ неизменны, q=false
    for bit in 0u8..8 {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, 0x80 | (bit << 3) | 6]); // RES bit,(HL)
        bus.mem[0x4000] = 0xFF;
        let mut cpu = Cpu::new();
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.f = 0xA5;
        cpu.wz = 0x1234;
        cpu.q = true;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
            (!(1u8 << bit), 0xA5, 15, false, 0x1234, 2)
        );
        assert_eq!(
            (bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind),
            (8, Kind::Read, 12, Kind::Write)
        );

        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, 0xC0 | (bit << 3) | 6]); // SET bit,(HL)
        let mut cpu = Cpu::new();
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.f = 0xA5;
        cpu.wz = 0x1234;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4000], cpu.f, cpu.tstates, cpu.q, cpu.wz),
            (1u8 << bit, 0xA5, 15, false, 0x1234)
        );
    }
}

#[test]
fn cb_all_256_opcodes_execute() {
    for op in 0u8..=255 {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xCB, op]);
        bus.mem[0x4000] = 0x5A;
        let mut cpu = Cpu::new();
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.f = FLAG_C;
        cpu.wz = 0x2801;
        cpu.step(&mut bus);
        let exp_t = match op >> 6 {
            0 | 2 | 3 if op & 7 == 6 => 15,
            1 if op & 7 == 6 => 12,
            _ => 8,
        };
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.r),
            (2, exp_t, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(cpu.q, matches!(op >> 6, 0 | 1), "opcode {op:#04x}");
    }
}

#[test]
fn jp_jr_djnz_flow_and_timing() {
    // JR +5 (18 05) из 0x8000: смещение на t=4, итого 12 T, WZ=0x8007
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0x18, 0x05]);
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.wz, bus.log[1].t),
        (0x8007, 12, 0x8007, 4)
    );
    // JR NZ,+5 при Z=1: не переход, 7 T, WZ не меняется
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0x20, 0x05]);
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.f = FLAG_Z;
    cpu.wz = 0x1111;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.wz), (0x8002, 7, 0x1111));
    // JR -2 (18 FE) с PC=0xFFFF: выборка через 0xFFFF -> 0x0000, цель 0xFFFF
    let mut bus = TestBus::new();
    bus.mem[0xFFFF] = 0x18;
    bus.mem[0x0000] = 0xFE;
    let mut cpu = Cpu::new();
    cpu.pc = 0xFFFF;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0xFFFF, 12));
    // DJNZ -2 (10 FE) из 0x8000: fetch 4 T, internal(1), чтение e на t=5 (3 T):
    // B=2 -> 13 T с переходом (+5 T); B=1 -> 8 T без
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0x10, 0xFE]);
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (1, 0x8000, 13));
    assert_eq!(
        (
            bus.log[1].t,
            bus.log[1].kind,
            bus.log[1].addr,
            bus.log[1].value
        ),
        (5, Kind::Read, 0x8001, 0xFE)
    );
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc, cpu.tstates), (0, 0x8002, 21));
    assert_eq!(
        (bus.log[3].t, bus.log[3].kind, bus.log[3].addr),
        (18, Kind::Read, 0x8001)
    );
    // JP NZ,0x1234 при Z=1: 10 T, PC=0x0003
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xC2, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.f = FLAG_Z;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0x0003, 10));
    // JP (HL) (E9): 4 T
    let mut bus = TestBus::new();
    bus.mem[0] = 0xE9;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0x10;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0x4010, 4));
}

#[test]
fn call_ret_rst_and_timing() {
    // CALL 0x8020 (CD 20 80) из 0x8000, SP=0x9000: 17 T, WZ=0x8020
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8003].copy_from_slice(&[0xCD, 0x20, 0x80]);
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.sp = 0x9000;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.wz),
        (0x8020, 0x8FFE, 17, 0x8020)
    );
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x03)); // возврат 0x8003
    assert_eq!(
        (bus.log[1].t, bus.log[2].t, bus.log[3].t, bus.log[4].t),
        (4, 7, 11, 14)
    );
    // RET (C9) из 0x8020: 10 T, WZ = адрес возврата
    let mut bus = TestBus::new();
    bus.mem[0x8020] = 0xC9;
    bus.mem[0x8FFE] = 0x03;
    bus.mem[0x8FFF] = 0x80;
    cpu.pc = 0x8020;
    cpu.sp = 0x8FFE;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.wz),
        (0x8003, 0x9000, 27, 0x8003)
    );
    // CALL NZ,0x1234 при Z=1: 10 T, без записи в стек
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xC4, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.f = FLAG_Z;
    cpu.sp = 0x9000;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0003, 0x9000, 10));
    assert!(bus.log.iter().all(|a| a.kind != Kind::Write));
    // RET Z (C8) при Z=1: 11 T, чтения на t=5 и t=8; SP=0xFFFE -> 0x0000
    let mut bus = TestBus::new();
    bus.mem[0] = 0xC8;
    bus.mem[0xFFFE] = 0x00;
    bus.mem[0xFFFF] = 0x00;
    let mut cpu = Cpu::new();
    cpu.sp = 0xFFFE;
    cpu.f = FLAG_Z;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0000, 0x0000, 11));
    assert_eq!((bus.log[1].t, bus.log[2].t), (5, 8));
    // RET NC (D0) при C=1: 5 T, PC=1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xD0, 0x00]);
    let mut cpu = Cpu::new();
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0001, 0xFFFF, 5));
    // RST 0x38 (FF) из 0x8000: 11 T, PC=0x0038, возврат 0x8001
    let mut bus = TestBus::new();
    bus.mem[0x8000] = 0xFF;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.sp = 0x9000;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0038, 0x8FFE, 11));
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x01));
}

#[test]
fn jp_cc_all_conditions_and_jp_nn() {
    // (cc, флаг, при котором условие истинно) для NZ,Z,NC,C,PO,PE,P,M
    let masks = [
        FLAG_Z, FLAG_Z, FLAG_C, FLAG_C, FLAG_PV, FLAG_PV, FLAG_S, FLAG_S,
    ];
    for cc in 0u8..8 {
        let flag = masks[cc as usize];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        let op = 0xC2 | (cc << 3);
        // взят: PC=nn, WZ=nn, 10 T, флаги и q не меняются
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.f = taken_f | FLAG_H;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x1234, 10, 0x1234, taken_f | FLAG_H, false),
            "cc {cc}"
        );
        assert_eq!((bus.log[1].t, bus.log[2].t), (4, 7), "cc {cc}");
        // не взят: PC=после операнда, WZ=nn всё равно, 10 T
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.f = not_taken_f | FLAG_H;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x8003, 10, 0x1234, not_taken_f | FLAG_H, false),
            "cc {cc}"
        );
    }

    // JP nn (C3): PC=nn, WZ=nn, 10 T; выборка через 0xFFFF -> 0x0000
    let mut bus = TestBus::new();
    bus.mem[0xFFFF] = 0xC3;
    bus.mem[0x0000] = 0x34;
    bus.mem[0x0001] = 0x12;
    let mut cpu = Cpu::new();
    cpu.pc = 0xFFFF;
    cpu.f = 0x5A;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q),
        (0x1234, 10, 0x1234, 0x5A, false)
    );
    assert_eq!(
        (bus.log[1].t, bus.log[1].addr, bus.log[2].t, bus.log[2].addr),
        (4, 0x0000, 7, 0x0001)
    );

    // JP (HL) не меняет WZ и флаги
    let mut bus = TestBus::new();
    bus.mem[0] = 0xE9;
    let mut cpu = Cpu::new();
    cpu.h = 0x12;
    cpu.l = 0x34;
    cpu.wz = 0x7777;
    cpu.f = 0x5A;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q),
        (0x1234, 4, 0x7777, 0x5A, false)
    );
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
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8002].copy_from_slice(&[ops[cc], 0x05]);
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.f = taken_f | FLAG_S;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x8007, 12, 0x8007, taken_f | FLAG_S, false),
            "cc {cc}"
        );
        assert_eq!(bus.log[1].t, 4);
        // не взят: PC=0x8002, 7 T, WZ не меняется
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8002].copy_from_slice(&[ops[cc], 0x05]);
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.f = not_taken_f | FLAG_S;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x8002, 7, 0x1111, not_taken_f | FLAG_S, false),
            "cc {cc}"
        );
    }
}

#[test]
fn call_cc_all_conditions() {
    let masks = [
        FLAG_Z, FLAG_Z, FLAG_C, FLAG_C, FLAG_PV, FLAG_PV, FLAG_S, FLAG_S,
    ];
    for cc in 0u8..8 {
        let flag = masks[cc as usize];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        let op = 0xC4 | (cc << 3);
        // взят: 17 T, возврат 0x8003 на стек, PC=nn, WZ=nn
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.sp = 0x9000;
        cpu.f = taken_f | FLAG_N;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x1234, 0x8FFE, 17, 0x1234, taken_f | FLAG_N, false),
            "cc {cc}"
        );
        assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x03), "cc {cc}");
        assert_eq!(
            (bus.log[3].t, bus.log[3].kind, bus.log[4].t, bus.log[4].kind),
            (11, Kind::Write, 14, Kind::Write),
            "cc {cc}"
        );
        // не взят: 10 T, стек и память не тронуты, WZ=nn
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8003].copy_from_slice(&[op, 0x34, 0x12]);
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.sp = 0x9000;
        cpu.f = not_taken_f | FLAG_N;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x8003, 0x9000, 10, 0x1234, not_taken_f | FLAG_N, false),
            "cc {cc}"
        );
        assert!(bus.log.iter().all(|a| a.kind != Kind::Write), "cc {cc}");
    }
}

#[test]
fn ret_cc_all_conditions() {
    let masks = [
        FLAG_Z, FLAG_Z, FLAG_C, FLAG_C, FLAG_PV, FLAG_PV, FLAG_S, FLAG_S,
    ];
    for cc in 0u8..8 {
        let flag = masks[cc as usize];
        let taken_f = if cc & 1 == 1 { flag } else { 0 };
        let not_taken_f = if cc & 1 == 1 { 0 } else { flag };
        let op = 0xC0 | (cc << 3);
        // взят: 11 T, чтения на t=5 и t=8, PC=0x1234, WZ=PC, SP+=2
        let mut bus = TestBus::new();
        bus.mem[0] = op;
        bus.mem[0x9000] = 0x34;
        bus.mem[0x9001] = 0x12;
        let mut cpu = Cpu::new();
        cpu.sp = 0x9000;
        cpu.f = taken_f | FLAG_H;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x1234, 0x9002, 11, 0x1234, taken_f | FLAG_H, false),
            "cc {cc}"
        );
        assert_eq!(
            (bus.log[1].t, bus.log[1].kind, bus.log[2].t, bus.log[2].kind),
            (5, Kind::Read, 8, Kind::Read),
            "cc {cc}"
        );
        // не взят: 5 T, SP/PC/WZ не меняются
        let mut bus = TestBus::new();
        bus.mem[0] = op;
        let mut cpu = Cpu::new();
        cpu.sp = 0x9000;
        cpu.f = not_taken_f | FLAG_H;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (0x0001, 0x9000, 5, 0x1111, not_taken_f | FLAG_H, false),
            "cc {cc}"
        );
        assert_eq!(bus.log.len(), 1, "cc {cc}");
    }
}

#[test]
fn rst_all_vectors() {
    for p in 0u8..8 {
        let op = 0xC7 | (p << 3);
        let mut bus = TestBus::new();
        bus.mem[0x8000] = op;
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.sp = 0x9000;
        cpu.f = 0x2A;
        cpu.q = true;
        cpu.wz = 0x1111;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.wz, cpu.f, cpu.q),
            (u16::from(p) * 8, 0x8FFE, 11, u16::from(p) * 8, 0x2A, false),
            "p {p}"
        );
        assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x80, 0x01), "p {p}");
        assert_eq!((bus.log.len(), bus.log[1].t), (3, 5), "p {p}"); // fetch, запись hi t=5, запись lo t=8
    }
}

#[test]
fn jumps_calls_returns_wrap_pc_and_sp() {
    // CALL с PC=0xFFFF и SP=0x0001: возврат 0x0002 пишется в 0x0000/0xFFFF, SP=0xFFFF
    let mut bus = TestBus::new();
    bus.mem[0xFFFF] = 0xCD;
    bus.mem[0x0000] = 0x34;
    bus.mem[0x0001] = 0x12;
    let mut cpu = Cpu::new();
    cpu.pc = 0xFFFF;
    cpu.sp = 0x0001;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.wz),
        (0x1234, 0xFFFF, 17, 0x1234)
    );
    assert_eq!((bus.mem[0x0000], bus.mem[0xFFFF]), (0x00, 0x02)); // hi в sp-1=0x0000, lo в sp-2=0xFFFF

    // RET по адресу 0xFFFF: выборка переходит на 0x0000; SP=0x0001 -> 0x0003
    let mut bus = TestBus::new();
    bus.mem[0xFFFF] = 0xC9;
    bus.mem[0x0001] = 0x34;
    bus.mem[0x0002] = 0x12;
    let mut cpu = Cpu::new();
    cpu.pc = 0xFFFF;
    cpu.sp = 0x0001;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.wz),
        (0x1234, 0x0003, 10, 0x1234)
    );
}

#[test]
fn ed_16bit_loads_and_arith() {
    // LD (0x4000),BC (ED 43 00 40): 20 T, WZ=0x4001
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xED, 0x43, 0x00, 0x40]);
    let mut cpu = Cpu::new();
    cpu.b = 0x12;
    cpu.c = 0x34;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4000], bus.mem[0x4001], cpu.tstates, cpu.wz, cpu.r),
        (0x34, 0x12, 20, 0x4001, 2)
    );
    // ADC HL,BC (ED 4A): 0x7FFF + 1 -> 0x8000, F=S|H|PV=0x94, 15 T, WZ=старый HL+1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x4A]);
    let mut cpu = Cpu::new();
    cpu.h = 0x7F;
    cpu.l = 0xFF;
    cpu.c = 0x01;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.f, cpu.tstates, cpu.wz),
        (0x80, 0x00, 0x94, 15, 0x8000)
    );
    // SBC HL,HL (ED 62) при C=1: 0 - 0 - 1 = 0xFFFF, F=0xBB
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x62]);
    let mut cpu = Cpu::new();
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.l, cpu.f, cpu.tstates), (0xFF, 0xFF, 0xBB, 15));
}

#[test]
fn ed_io_instructions() {
    // IN A,(0xFE) (DB FE): порт 0x12FE, A=0x34, 11 T, WZ=0x12FF, флаги не меняются
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDB, 0xFE]);
    bus.io_in[0x12FE] = 0x34;
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.f = FLAG_Z;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.tstates, cpu.wz),
        (0x34, FLAG_Z, 11, 0x12FF)
    );
    assert_eq!(
        (bus.log[1].t, bus.log[2].t, bus.log[2].kind),
        (4, 7, Kind::In)
    );
    // IN B,(C) (ED 40): BC=0x12FE, вход 0x34 -> B=0x34, F=Y(0x20), 12 T, WZ=BC+1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x40]);
    bus.io_in[0x12FE] = 0x34;
    let mut cpu = Cpu::new();
    cpu.b = 0x12;
    cpu.c = 0xFE;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.f, cpu.tstates, cpu.wz),
        (0x34, 0xFE, 0x20, 12, 0x12FF)
    );
    // OUT (C),0 (ED 71): пишет 0 на порт BC, 12 T, обращение к порту на t=8
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x71]);
    let mut cpu = Cpu::new();
    cpu.b = 0x12;
    cpu.c = 0xFE;
    cpu.step(&mut bus);
    assert_eq!(
        (
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].value,
            bus.log[2].t,
            cpu.tstates
        ),
        (Kind::Out, 0x12FE, 0, 8, 12)
    );
}

#[test]
fn ed_misc_neg_ld_air_rrd_im() {
    // NEG (ED 44): A=0x80 -> 0x80, F=0x87, 8 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x44]);
    let mut cpu = Cpu::new();
    cpu.a = 0x80;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x80, 0x87, 8));
    // LD A,R (ED 5F): R=0 -> после двух M1 R=2 -> A=2; P/V=IFF2, C сохраняется; 9 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x5F]);
    let mut cpu = Cpu::new();
    cpu.iff2 = true;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (0x02, 0x05, 9, true)); // C|PV
    // RRD (ED 67): A=0x12, (HL)=0x34 -> A=0x14, (HL)=0x23; F=P (0x04), 18 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x67]);
    bus.mem[0x4000] = 0x34;
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, bus.mem[0x4000], cpu.f, cpu.tstates),
        (0x14, 0x23, 0x04, 18)
    );
    // IM 1 (ED 56): 8 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x56]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.im, cpu.tstates), (1, 8));
    // RETN (ED 45): 14 T, возврат 0x1234, IFF1=IFF2
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x45]);
    bus.mem[0xFFFE] = 0x34;
    bus.mem[0xFFFF] = 0x12;
    let mut cpu = Cpu::new();
    cpu.sp = 0xFFFE;
    cpu.iff2 = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.iff1, cpu.tstates, cpu.wz),
        (0x1234, 0, true, 14, 0x1234)
    );
}

#[test]
fn ed_ld_dd_nn_and_nn_dd_all_pairs() {
    let load_ops = [0x4B, 0x5B, 0x6B, 0x7B];
    for (i, &op) in load_ops.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xED, op, 0x34, 0x12]); // LD dd,(0x1234)
        bus.mem[0x1234] = 0x78;
        bus.mem[0x1235] = 0x56;
        let mut cpu = Cpu::new();
        cpu.f = 0x5A;
        cpu.wz = 0xFFFF;
        cpu.q = true;
        cpu.step(&mut bus);
        match i {
            0 => assert_eq!((cpu.b, cpu.c), (0x56, 0x78)),
            1 => assert_eq!((cpu.d, cpu.e), (0x56, 0x78)),
            2 => assert_eq!((cpu.h, cpu.l), (0x56, 0x78)),
            _ => assert_eq!(cpu.sp, 0x5678),
        }
        assert_eq!(
            (cpu.tstates, cpu.wz, cpu.f, cpu.q, cpu.pc, cpu.r),
            (20, 0x1235, 0x5A, false, 4, 2)
        );
        assert_eq!(
            (
                bus.log.len(),
                bus.log[2].t,
                bus.log[3].t,
                bus.log[4].t,
                bus.log[5].t
            ),
            (6, 8, 11, 14, 17)
        );
        assert_eq!(
            (
                bus.log[4].kind,
                bus.log[4].addr,
                bus.log[5].kind,
                bus.log[5].addr
            ),
            (Kind::Read, 0x1234, Kind::Read, 0x1235)
        );
    }

    let store_ops = [0x43, 0x53, 0x63, 0x73];
    for (i, &op) in store_ops.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xED, op, 0x34, 0x12]); // LD (0x1234),dd
        let mut cpu = Cpu::new();
        cpu.b = 0x11;
        cpu.c = 0x22;
        cpu.d = 0x33;
        cpu.e = 0x44;
        cpu.h = 0x55;
        cpu.l = 0x66;
        cpu.sp = 0x7788;
        cpu.f = 0x5A;
        cpu.wz = 0xFFFF;
        cpu.q = true;
        cpu.step(&mut bus);
        let (hi, lo) = match i {
            0 => (0x11, 0x22),
            1 => (0x33, 0x44),
            2 => (0x55, 0x66),
            _ => (0x77, 0x88),
        };
        assert_eq!((bus.mem[0x1234], bus.mem[0x1235]), (lo, hi));
        assert_eq!(
            (cpu.tstates, cpu.wz, cpu.f, cpu.q, cpu.pc, cpu.r),
            (20, 0x1235, 0x5A, false, 4, 2)
        );
        assert_eq!(
            (
                bus.log.len(),
                bus.log[2].t,
                bus.log[3].t,
                bus.log[4].t,
                bus.log[5].t
            ),
            (6, 8, 11, 14, 17)
        );
        assert_eq!(
            (bus.log[4].kind, bus.log[4].addr, bus.log[4].value),
            (Kind::Write, 0x1234, lo)
        );
        assert_eq!(
            (bus.log[5].kind, bus.log[5].addr, bus.log[5].value),
            (Kind::Write, 0x1235, hi)
        );
    }

    // Обёртка адреса: LD HL,(0xFFFF) и LD (0xFFFF),SP, WZ=0x0000
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8004].copy_from_slice(&[0xED, 0x6B, 0xFF, 0xFF]);
    bus.mem[0xFFFF] = 0x34;
    bus.mem[0x0000] = 0x12;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.wz, cpu.tstates),
        (0x12, 0x34, 0x0000, 20)
    );
    assert_eq!((bus.log[4].addr, bus.log[5].addr), (0xFFFF, 0x0000));

    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8004].copy_from_slice(&[0xED, 0x73, 0xFF, 0xFF]);
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.sp = 0x1234;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0xFFFF], bus.mem[0x0000], cpu.wz, cpu.tstates),
        (0x34, 0x12, 0x0000, 20)
    );
}

#[test]
fn ed_adc_sbc_hl_all_pairs() {
    let adc_ops = [0x4A, 0x5A, 0x6A, 0x7A];
    for (i, &op) in adc_ops.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        let mut cpu = Cpu::new();
        cpu.h = 0x10;
        cpu.l = 0x00;
        cpu.f = FLAG_C;
        cpu.q = true;
        let (exp_hi, exp_lo) = match i {
            0 => {
                cpu.b = 0x02;
                cpu.c = 0x34;
                (0x12, 0x35)
            }
            1 => {
                cpu.d = 0x02;
                cpu.e = 0x34;
                (0x12, 0x35)
            }
            2 => (0x20, 0x01),
            _ => {
                cpu.sp = 0x0234;
                (0x12, 0x35)
            }
        };
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.h, cpu.l, cpu.tstates, cpu.wz, cpu.q, cpu.r),
            (exp_hi, exp_lo, 15, 0x1001, true, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(bus.log.len(), 2, "opcode {op:#04x}");
        assert!(
            bus.log.iter().all(|a| a.kind == Kind::Fetch),
            "opcode {op:#04x}"
        );
    }

    let sbc_ops = [0x42, 0x52, 0x62, 0x72];
    for (i, &op) in sbc_ops.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        let mut cpu = Cpu::new();
        cpu.h = 0x10;
        cpu.l = 0x00;
        cpu.f = FLAG_C;
        cpu.q = true;
        let (exp_hi, exp_lo) = match i {
            0 => {
                cpu.b = 0x02;
                cpu.c = 0x34;
                (0x0D, 0xCB)
            }
            1 => {
                cpu.d = 0x02;
                cpu.e = 0x34;
                (0x0D, 0xCB)
            }
            2 => (0xFF, 0xFF),
            _ => {
                cpu.sp = 0x0234;
                (0x0D, 0xCB)
            }
        };
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.h, cpu.l, cpu.tstates, cpu.wz, cpu.q, cpu.r),
            (exp_hi, exp_lo, 15, 0x1001, true, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(bus.log.len(), 2, "opcode {op:#04x}");
        assert!(
            bus.log.iter().all(|a| a.kind == Kind::Fetch),
            "opcode {op:#04x}"
        );
    }

    // (opcode, HL, BC, carry_in, ожидаемые HL и F)
    let flags_cases: &[(u8, u16, u16, bool, u16, u8)] = &[
        (0x4A, 0x7FFF, 0x0001, false, 0x8000, 0x94), // S|H|PV
        (0x4A, 0xFFFF, 0x0000, true, 0x0000, 0x51),  // Z|H|C
        (0x4A, 0x8000, 0x8000, false, 0x0000, 0x45), // Z|PV|C
        (0x4A, 0x0800, 0x0000, false, 0x0800, 0x08), // X из старшего байта результата
        (0x4A, 0x2000, 0x0000, false, 0x2000, 0x20), // Y из старшего байта результата
        (0x42, 0x8000, 0x0001, false, 0x7FFF, 0x3E), // Y|X|H|PV|N
        (0x42, 0x0000, 0x0000, true, 0xFFFF, 0xBB),  // S|Y|X|H|N|C
        (0x42, 0x1234, 0x1234, false, 0x0000, 0x42), // Z|N
    ];
    for &(op, hl, ss, cin, exp_hl, exp_f) in flags_cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        let mut cpu = Cpu::new();
        cpu.h = (hl >> 8) as u8;
        cpu.l = hl as u8;
        cpu.b = (ss >> 8) as u8;
        cpu.c = ss as u8;
        cpu.f = if cin { FLAG_C } else { 0 };
        cpu.step(&mut bus);
        assert_eq!(
            (u16::from_be_bytes([cpu.h, cpu.l]), cpu.f),
            (exp_hl, exp_f),
            "opcode {op:#04x} hl={hl:#06x} ss={ss:#06x} cin={cin}"
        );
        assert_eq!(cpu.wz, hl.wrapping_add(1));
        assert!(cpu.q);
    }
}

#[test]
fn ed_neg_all_aliases_and_flags() {
    for &op in &[0x44u8, 0x4C, 0x54, 0x5C, 0x64, 0x6C, 0x74, 0x7C] {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        let mut cpu = Cpu::new();
        cpu.a = 0x80;
        cpu.f = 0x5A;
        cpu.q = true;
        cpu.wz = 0x1234;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.a, cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r, cpu.pc),
            (0x80, 0x87, 8, true, 0x1234, 2, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(bus.log.len(), 2, "opcode {op:#04x}");
        assert!(
            bus.log.iter().all(|a| a.kind == Kind::Fetch),
            "opcode {op:#04x}"
        );
    }
    let cases: &[(u8, u8)] = &[
        (0x00, 0x42), // Z|N
        (0x01, 0xBB), // S|Y|X|H|N|C
        (0x12, 0xBB), // S|Y|X|H|N|C
        (0xFF, 0x13), // H|N|C (0 - 0xFF = 0x01)
    ];
    for &(a, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, 0x44]);
        let mut cpu = Cpu::new();
        cpu.a = a;
        cpu.step(&mut bus);
        assert_eq!((cpu.a, cpu.f), (0u8.wrapping_sub(a), exp_f), "a={a:#04x}");
        assert!(cpu.q);
    }
}

#[test]
fn ed_in_r_c_all_registers_and_flags() {
    let in_ops = [0x40u8, 0x48, 0x50, 0x58, 0x60, 0x68, 0x70, 0x78];
    for (r, &op) in in_ops.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        bus.io_in[0x12FE] = 0x34;
        let mut cpu = Cpu::new();
        cpu.b = 0x12;
        cpu.c = 0xFE;
        cpu.d = 0x11;
        cpu.e = 0x22;
        cpu.h = 0x33;
        cpu.l = 0x44;
        cpu.a = 0x55;
        cpu.f = 0xDF;
        cpu.wz = 0;
        cpu.q = true;
        let mut regs = [0x12u8, 0xFE, 0x11, 0x22, 0x33, 0x44, 0x55];
        if r != 6 {
            regs[if r == 7 { 6 } else { r }] = 0x34;
        }
        cpu.step(&mut bus);
        assert_eq!(
            [cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a],
            regs,
            "opcode {op:#04x}"
        );
        assert_eq!(
            (cpu.f, cpu.tstates, cpu.wz, cpu.q, cpu.r, cpu.pc),
            (0x21, 12, 0x12FF, true, 2, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(
            (
                bus.log.len(),
                bus.log[2].kind,
                bus.log[2].addr,
                bus.log[2].value,
                bus.log[2].t
            ),
            (3, Kind::In, 0x12FE, 0x34, 8),
            "opcode {op:#04x}"
        );
    }

    // (вход, старый F, новый F) для IN (C) (ED 70)
    let flag_cases: &[(u8, u8, u8)] = &[
        (0x00, 0xDF, 0x45),   // Z|PV|C (C сохранён)
        (0x80, 0x00, 0x80),   // S
        (0x28, 0x00, 0x2C),   // Y|X|PV
        (0x01, FLAG_C, 0x01), // сохраняется только C
    ];
    for &(val, old_f, exp_f) in flag_cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, 0x70]);
        bus.io_in[0x1234] = val;
        let mut cpu = Cpu::new();
        cpu.b = 0x12;
        cpu.c = 0x34;
        cpu.f = old_f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.f, cpu.tstates, cpu.q),
            (exp_f, 12, true),
            "val={val:#04x}"
        );
    }
}

#[test]
fn ed_out_c_r_all_registers() {
    let out_ops = [0x41u8, 0x49, 0x51, 0x59, 0x61, 0x69, 0x71, 0x79];
    for (r, &op) in out_ops.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        let mut cpu = Cpu::new();
        cpu.b = 0x12;
        cpu.c = 0xFE;
        cpu.d = 0x22;
        cpu.e = 0x33;
        cpu.h = 0x44;
        cpu.l = 0x55;
        cpu.a = 0x66;
        cpu.f = 0x5A;
        cpu.wz = 0;
        cpu.q = true;
        cpu.step(&mut bus);
        let exp_val = match r {
            0 => 0x12, // B
            1 => 0xFE, // C
            2 => 0x22, // D
            3 => 0x33, // E
            4 => 0x44, // H
            5 => 0x55, // L
            6 => 0x00, // OUT (C),0
            _ => 0x66, // A
        };
        assert_eq!(
            (cpu.f, cpu.tstates, cpu.wz, cpu.q, cpu.r, cpu.pc),
            (0x5A, 12, 0x12FF, false, 2, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(bus.log.len(), 3, "opcode {op:#04x}");
        assert_eq!(
            (
                bus.log[2].kind,
                bus.log[2].addr,
                bus.log[2].value,
                bus.log[2].t
            ),
            (Kind::Out, 0x12FE, exp_val, 8),
            "opcode {op:#04x}"
        );
        assert_eq!(
            (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a),
            (0x12, 0xFE, 0x22, 0x33, 0x44, 0x55, 0x66)
        );
    }
}

#[test]
fn out_n_a_and_in_a_n_timing_flags_wz() {
    // OUT (n),A (D3 FE): 11 T, n на t=4, порт на t=7, WZ=(A<<8)|((n+1)&0xFF)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xD3, 0xFE]);
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.f = 0x5A;
    cpu.q = true;
    cpu.wz = 0x1111;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.tstates, cpu.pc, cpu.wz, cpu.q, cpu.r),
        (0x12, 0x5A, 11, 2, 0x12FF, false, 1)
    );
    assert_eq!(
        (
            bus.log.len(),
            bus.log[1].t,
            bus.log[1].kind,
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].value
        ),
        (3, 4, Kind::Read, 7, Kind::Out, 0x12FE, 0x12)
    );
    // n=0xFF: маска младшего байта WZ
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xD3, 0xFF]);
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.step(&mut bus);
    assert_eq!((bus.log[2].addr, cpu.wz), (0x12FF, 0x1200));

    // IN A,(n) (DB FE): порт (старый A<<8)|n, A=вход, WZ=порт+1, флаги не меняются
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDB, 0xFE]);
    bus.io_in[0x12FE] = 0x34;
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.f = FLAG_Z | FLAG_C;
    cpu.q = true;
    cpu.wz = 0x1111;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.tstates, cpu.pc, cpu.wz, cpu.q, cpu.r),
        (0x34, FLAG_Z | FLAG_C, 11, 2, 0x12FF, false, 1)
    );
    assert_eq!(
        (
            bus.log.len(),
            bus.log[1].t,
            bus.log[1].kind,
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].value
        ),
        (3, 4, Kind::Read, 7, Kind::In, 0x12FE, 0x34)
    );
    // n=0xFF: WZ=порт+1 с переносом в старший байт
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDB, 0xFF]);
    bus.io_in[0x12FF] = 0x77;
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.wz), (0x77, 0, 0x1300));
}

#[test]
fn ed_ld_i_a_ld_r_a_and_ld_a_i_r() {
    // LD I,A (ED 47): 9 T, I=A, флаги/WZ не меняются, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x47]);
    let mut cpu = Cpu::new();
    cpu.a = 0x5A;
    cpu.f = 0xA5;
    cpu.wz = 0x1234;
    cpu.q = true;
    cpu.r = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.i,
            cpu.a,
            cpu.f,
            cpu.tstates,
            cpu.wz,
            cpu.q,
            cpu.r,
            cpu.pc
        ),
        (0x5A, 0x5A, 0xA5, 9, 0x1234, false, 2, 2)
    );
    assert_eq!(bus.log.len(), 2);

    // LD R,A (ED 4F): 9 T, R=A после двух M1 (инкременты затёрты)
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xED, 0x4F, 0x00]);
    let mut cpu = Cpu::new();
    cpu.a = 0x80;
    cpu.r = 0x7F;
    cpu.f = 0xA5;
    cpu.wz = 0x1234;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.r, cpu.f, cpu.tstates, cpu.wz, cpu.q, cpu.pc),
        (0x80, 0xA5, 9, 0x1234, false, 2)
    );
    // Следующий NOP: R инкрементирует младшие 7 бит, сохраняя бит 7
    cpu.step(&mut bus);
    assert_eq!(cpu.r, 0x81);

    // LD A,I (ED 57): 9 T; S,Z,Y,X из I, H=0, PV=IFF2, N=0, C сохраняется, q=true
    let cases: &[(u8, bool, u8, u8)] = &[
        (
            0x00,
            true,
            FLAG_C | FLAG_S | FLAG_Z | FLAG_H | FLAG_N,
            FLAG_Z | FLAG_PV | FLAG_C,
        ),
        (0x80, false, FLAG_C, FLAG_S | FLAG_C),
        (0x28, true, 0, FLAG_X | FLAG_Y | FLAG_PV),
        (0xFF, false, FLAG_C, FLAG_S | FLAG_X | FLAG_Y | FLAG_C),
    ];
    for &(i, iff2, old_f, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, 0x57]);
        let mut cpu = Cpu::new();
        cpu.i = i;
        cpu.iff2 = iff2;
        cpu.f = old_f;
        cpu.wz = 0x1234;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.a, cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
            (i, exp_f, 9, true, 0x1234, 2),
            "i={i:#04x} iff2={iff2}"
        );
    }

    // LD A,R (ED 5F): R после двух M1; PV=IFF2, C сохраняется
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x5F]);
    let mut cpu = Cpu::new();
    cpu.r = 0xFE;
    cpu.iff2 = false;
    cpu.f = FLAG_C;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    // 0xFE -> 0xFF -> 0x80 (бит 7 сохраняется, младшие 7 бит обёртываются)
    assert_eq!(
        (cpu.a, cpu.f, cpu.r, cpu.tstates, cpu.q, cpu.wz),
        (0x80, FLAG_S | FLAG_C, 0x80, 9, true, 0x1234)
    );
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x5F]);
    let mut cpu = Cpu::new();
    cpu.r = 0x05;
    cpu.iff2 = true;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.r, cpu.tstates, cpu.q),
        (0x07, FLAG_PV, 0x07, 9, true)
    );
}

#[test]
fn ed_rrd_rld_semantics_flags_and_timing() {
    // (op, A, M, старый F, новый A, новый M, новый F)
    let cases: &[(u8, u8, u8, u8, u8, u8, u8)] = &[
        (0x67, 0x12, 0x34, 0, 0x14, 0x23, 0x04), // PV от нового A
        (0x67, 0x82, 0xF8, FLAG_H | FLAG_N, 0x88, 0x2F, 0x8C), // S|X|PV
        (0x67, 0x00, 0x00, FLAG_C | FLAG_H | FLAG_N, 0x00, 0x00, 0x45), // C сохранён, Z|PV
        (0x6F, 0x12, 0x34, 0, 0x13, 0x42, 0x00),
        (
            0x6F,
            0x12,
            0x84,
            FLAG_C,
            0x18,
            0x42,
            FLAG_C | FLAG_X | FLAG_PV,
        ),
        (
            0x6F,
            0xFF,
            0xFF,
            FLAG_H | FLAG_N | FLAG_C,
            0xFF,
            0xFF,
            FLAG_S | FLAG_X | FLAG_Y | FLAG_PV | FLAG_C,
        ),
    ];
    for (idx, &(op, a, m, old_f, new_a, new_m, new_f)) in cases.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        bus.mem[0x4000] = m;
        let mut cpu = Cpu::new();
        cpu.a = a;
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.f = old_f;
        cpu.q = true;
        cpu.wz = 0;
        cpu.step(&mut bus);
        assert_eq!(
            (
                cpu.a,
                bus.mem[0x4000],
                cpu.f,
                cpu.tstates,
                cpu.wz,
                cpu.q,
                cpu.r,
                cpu.pc
            ),
            (new_a, new_m, new_f, 18, 0x4001, true, 2, 2),
            "case {idx}: op={op:#04x}"
        );
        assert_eq!(
            (
                bus.log.len(),
                bus.log[2].t,
                bus.log[2].kind,
                bus.log[2].addr,
                bus.log[3].t,
                bus.log[3].kind,
                bus.log[3].addr
            ),
            (4, 8, Kind::Read, 0x4000, 15, Kind::Write, 0x4000),
            "case {idx}: op={op:#04x}"
        );
        assert_eq!(
            (bus.log[2].value, bus.log[3].value),
            (m, new_m),
            "case {idx}: op={op:#04x}"
        );
    }
    // WZ=HL+1 с обёрткой
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x6F]);
    let mut cpu = Cpu::new();
    cpu.a = 0;
    cpu.h = 0xFF;
    cpu.l = 0xFF;
    cpu.step(&mut bus);
    assert_eq!((cpu.wz, cpu.tstates), (0x0000, 18));
}

#[test]
fn ed_im_all_aliases() {
    let groups: &[(&[u8], u8)] = &[
        (&[0x46, 0x4E, 0x66, 0x6E], 0),
        (&[0x56, 0x76], 1),
        (&[0x5E, 0x7E], 2),
    ];
    for &(ops, exp_im) in groups {
        for &op in ops {
            let mut bus = TestBus::new();
            bus.mem[..2].copy_from_slice(&[0xED, op]);
            let mut cpu = Cpu::new();
            cpu.im = if exp_im == 0 { 1 } else { 0 };
            cpu.f = 0x5A;
            cpu.wz = 0x1234;
            cpu.q = true;
            cpu.r = 0;
            cpu.step(&mut bus);
            assert_eq!(
                (cpu.im, cpu.f, cpu.tstates, cpu.wz, cpu.q, cpu.r, cpu.pc),
                (exp_im, 0x5A, 8, 0x1234, false, 2, 2),
                "opcode {op:#04x}"
            );
            assert_eq!(bus.log.len(), 2, "opcode {op:#04x}");
            assert!(
                bus.log.iter().all(|a| a.kind == Kind::Fetch),
                "opcode {op:#04x}"
            );
        }
    }
}

#[test]
fn ed_retn_reti_all_aliases() {
    let ops = [0x45u8, 0x55, 0x65, 0x75, 0x4D, 0x5D, 0x6D, 0x7D];
    for &op in &ops {
        for &iff2 in &[true, false] {
            let mut bus = TestBus::new();
            bus.mem[..2].copy_from_slice(&[0xED, op]);
            bus.mem[0xFFFE] = 0x34;
            bus.mem[0xFFFF] = 0x12;
            let mut cpu = Cpu::new();
            cpu.sp = 0xFFFE;
            cpu.iff1 = !iff2;
            cpu.iff2 = iff2;
            cpu.f = 0x5A;
            cpu.wz = 0;
            cpu.q = true;
            cpu.r = 0;
            cpu.step(&mut bus);
            assert_eq!(
                (
                    cpu.pc,
                    cpu.sp,
                    cpu.iff1,
                    cpu.iff2,
                    cpu.f,
                    cpu.tstates,
                    cpu.wz,
                    cpu.q,
                    cpu.r
                ),
                (0x1234, 0x0000, iff2, iff2, 0x5A, 14, 0x1234, false, 2),
                "opcode {op:#04x} iff2={iff2}"
            );
            assert_eq!(
                (
                    bus.log.len(),
                    bus.log[2].t,
                    bus.log[2].kind,
                    bus.log[2].addr,
                    bus.log[3].t,
                    bus.log[3].kind,
                    bus.log[3].addr
                ),
                (4, 8, Kind::Read, 0xFFFE, 11, Kind::Read, 0xFFFF),
                "opcode {op:#04x}"
            );
            assert!(
                bus.log.iter().all(|a| a.kind != Kind::Write),
                "opcode {op:#04x}"
            );
        }
    }
}

#[test]
fn ed_undefined_opcodes_are_2byte_nops() {
    for &op in &[0x77u8, 0xCB, 0x00, 0xFF] {
        let mut bus = TestBus::new();
        bus.mem[..3].copy_from_slice(&[0xED, op, 0x00]);
        let mut cpu = Cpu::new();
        cpu.f = 0x5A;
        cpu.wz = 0x1234;
        cpu.q = true;
        cpu.r = 0;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.f, cpu.tstates, cpu.wz, cpu.q, cpu.r),
            (2, 0x5A, 8, 0x1234, false, 2),
            "opcode {op:#04x}"
        );
        assert_eq!(bus.log.len(), 2, "opcode {op:#04x}");
        assert_eq!(
            (
                bus.log[0].t,
                bus.log[0].kind,
                bus.log[0].addr,
                bus.log[0].value
            ),
            (0, Kind::Fetch, 0x0000, 0xED),
            "opcode {op:#04x}"
        );
        assert_eq!(
            (
                bus.log[1].t,
                bus.log[1].kind,
                bus.log[1].addr,
                bus.log[1].value
            ),
            (4, Kind::Fetch, 0x0001, op),
            "opcode {op:#04x}"
        );
    }
    // R+2 с обёрткой младших 7 бит и сохранением бита 7
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x77]);
    let mut cpu = Cpu::new();
    cpu.r = 0x7F;
    cpu.step(&mut bus);
    assert_eq!(cpu.r, 0x01); // 0x7F -> 0x00 -> 0x01
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0x77]);
    let mut cpu = Cpu::new();
    cpu.r = 0xFF;
    cpu.step(&mut bus);
    assert_eq!(cpu.r, 0x81); // 0xFF -> 0x80 -> 0x81
}

#[test]
fn ldi_and_ldir_timing_repeat_and_flags() {
    // LDI (ED A0): A=0, [HL]=0x02 -> Y=бит1(A+byte)=0x20, X=бит3=0; PV (BC 2->1); 16 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA0]);
    bus.mem[0x4000] = 0x02;
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.d = 0x50;
    cpu.e = 0;
    cpu.c = 2;
    cpu.step(&mut bus);
    assert_eq!(
        (
            bus.mem[0x5000],
            cpu.h,
            cpu.l,
            cpu.d,
            cpu.e,
            cpu.c,
            cpu.f,
            cpu.tstates,
            cpu.r
        ),
        (0x02, 0x40, 0x01, 0x50, 0x01, 0x01, 0x24, 16, 2)
    );
    assert_eq!(
        (bus.log[2].t, bus.log[2].kind, bus.log[3].t, bus.log[3].kind),
        (8, Kind::Read, 11, Kind::Write)
    );
    // LDIR (ED B0): BC=2 -> 21 T с возвратом PC на префикс, затем 16 T и PC дальше
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB0]);
    bus.mem[0x4000..0x4002].copy_from_slice(&[0xAA, 0xBB]);
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.d = 0x50;
    cpu.e = 0;
    cpu.c = 2;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.c,
            cpu.r,
            bus.mem[0x5000],
            bus.mem[0x5001]
        ),
        (0x8000, 21, 1, 2, 0xAA, 0x00)
    );
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.r, bus.mem[0x5001]),
        (0x8002, 37, 0, 4, 0xBB)
    );
}

#[test]
fn cpi_single_and_cpir() {
    // CPI (ED A1): A=0x10, [HL]=0x20 -> F=S|PV|N=0x86 (C сохраняется=0), HL+1, BC-1, 16 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA1]);
    bus.mem[0x4000] = 0x20;
    let mut cpu = Cpu::new();
    cpu.a = 0x10;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.c = 2;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.c, cpu.f, cpu.tstates),
        (0x40, 0x01, 0x01, 0x86, 16)
    );
    // CPIR (ED B1): ищем 0x10 в [0x4000]=0x20, [0x4001]=0x10, BC=2
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB1]);
    bus.mem[0x4000] = 0x20;
    bus.mem[0x4001] = 0x10;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.a = 0x10;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.c = 2;
    cpu.step(&mut bus); // не совпало, BC=1 -> повтор
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.f & (FLAG_Z | FLAG_PV)),
        (0x8000, 21, 1, 0x04)
    );
    cpu.step(&mut bus); // совпало -> без повтора, Z=1, PV=0
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.f & (FLAG_Z | FLAG_PV)),
        (0x8002, 37, 0, FLAG_Z)
    );
}

#[test]
fn ini_and_otir_flags_and_repeat() {
    // INI (ED A2): B=0x10 -> 0x0F (X=бит3 B'=0x08), порт 0x1000 -> [HL]; 16 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA2]);
    let mut cpu = Cpu::new();
    cpu.b = 0x10;
    cpu.c = 0;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4000], cpu.b, cpu.h, cpu.l, cpu.f, cpu.tstates),
        (0x00, 0x0F, 0x40, 0x01, 0x08, 16)
    );
    assert_eq!(
        (
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].t,
            bus.log[3].kind,
            bus.log[3].t
        ),
        (Kind::In, 0x1000, 9, Kind::Write, 13)
    );
    // OTIR (ED B3): B=2, C=0xFE -> порты 0x02FE, 0x01FE; 21 T + 16 T
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB3]);
    bus.mem[0x4000] = 0x11;
    bus.mem[0x4001] = 0x22;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0xFE;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.b, cpu.l), (0x8000, 21, 1, 1));
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates, cpu.b, cpu.l), (0x8002, 37, 0, 2));
    let outs: Vec<_> = bus
        .log
        .iter()
        .filter(|a| a.kind == Kind::Out)
        .map(|a| (a.addr, a.value))
        .collect();
    assert_eq!(outs, vec![(0x02FE, 0x11), (0x01FE, 0x22)]);
}

#[test]
fn ldd_lddr_ldir_flags_wz_and_wrap() {
    // LDD (ED A8): HL/DE/BC декремент с обёрткой 0 -> 0xFFFF; флаги: S,Z,C сохраняются,
    // H=N=0, X/Y из A+byte, PV=(BC_after!=0); WZ не меняется.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xA8]);
    bus.mem[0x0000] = 0x12;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.a = 0x10;
    cpu.h = 0;
    cpu.l = 0;
    cpu.d = 0;
    cpu.e = 5;
    cpu.b = 0;
    cpu.c = 2;
    cpu.f = FLAG_S | FLAG_Z | FLAG_C;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    // sum=0x22: Y=бит1=1, X=бит3=0; F=S|Z|C|Y|PV=0xE5
    assert_eq!(
        (
            cpu.pc,
            bus.mem[0x0005],
            cpu.h,
            cpu.l,
            cpu.d,
            cpu.e,
            cpu.b,
            cpu.c
        ),
        (0x8002, 0x12, 0xFF, 0xFF, 0, 4, 0, 1)
    );
    assert_eq!(
        (cpu.f, cpu.tstates, cpu.wz, cpu.q, cpu.r),
        (0xE5, 16, 0x1234, true, 2)
    );
    assert_eq!(
        (
            bus.log.len(),
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr
        ),
        (4, 8, Kind::Read, 0x0000, 11, Kind::Write, 0x0005)
    );

    // LDD: DE=0 -> запись в старый DE=0, затем DE-- до 0xFFFF (обёртка)
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xA8]);
    bus.mem[0x4000] = 0x99;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.d = 0;
    cpu.e = 0;
    cpu.b = 0;
    cpu.c = 1;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x0000], cpu.h, cpu.l, cpu.d, cpu.e),
        (0x99, 0x3F, 0xFF, 0xFF, 0xFF)
    );

    // LDI: старые F=0xFF -> H=N=0, X/Y из A+byte=0 -> сброшены, S/Z/C сохранены, PV=1 (BC 0->0xFFFF)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA0]);
    let mut cpu = Cpu::new();
    cpu.h = 0x40;
    cpu.f = 0xFF;
    cpu.b = 0;
    cpu.c = 0;
    cpu.wz = 0xBEEF;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.f, cpu.tstates, cpu.pc, cpu.wz),
        (
            0xFF,
            0xFF,
            FLAG_S | FLAG_Z | FLAG_C | FLAG_PV,
            16,
            2,
            0xBEEF
        )
    );

    // LDIR: флаги пересчитываются заново на каждой итерации; WZ на повторе = адрес_инструкции+1,
    // на последней итерации не меняется.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB0]);
    bus.mem[0x4000] = 0x02;
    bus.mem[0x4001] = 0x0A;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.a = 0;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.d = 0x50;
    cpu.e = 0;
    cpu.b = 0;
    cpu.c = 2;
    cpu.step(&mut bus);
    // byte=0x02 -> sum=0x02: Y=1, PV=1; повтор: X/Y из PC=0x8000 (0), 21 T, pc=0x8000, WZ=0x8001
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.f, cpu.wz, cpu.r),
        (0x8000, 21, 1, FLAG_PV, 0x8001, 2)
    );
    cpu.step(&mut bus);
    // byte=0x0A -> sum=0x0A: Y=1, X=1, PV=0 -> F=0x28; финал: 16 T, pc=0x8002, WZ без изменений
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.c,
            cpu.f,
            cpu.wz,
            cpu.r,
            bus.mem[0x5000],
            bus.mem[0x5001]
        ),
        (0x8002, 37, 0, FLAG_Y | FLAG_X, 0x8001, 4, 0x02, 0x0A)
    );

    // LDIR с BC=1 не повторяется за 16 T и не трогает WZ
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB0]);
    bus.mem[0x4000] = 0x77;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.h = 0x40;
    cpu.d = 0x50;
    cpu.c = 1;
    cpu.wz = 0xABCD;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.wz, bus.mem[0x5000]),
        (0x8002, 16, 0, 0xABCD, 0x77)
    );

    // LDDR: две итерации; WZ на повторе = 0x8001, финальная итерация WZ не меняет
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB8]);
    bus.mem[0x4001] = 0xAA;
    bus.mem[0x4000] = 0xBB;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.h = 0x40;
    cpu.l = 1;
    cpu.d = 0x50;
    cpu.e = 1;
    cpu.c = 2;
    cpu.wz = 0x1111;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.c,
            cpu.l,
            cpu.wz,
            cpu.r,
            bus.mem[0x5001]
        ),
        (0x8000, 21, 1, 0, 0x8001, 2, 0xAA)
    );
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.c,
            cpu.d,
            cpu.e,
            cpu.l,
            cpu.wz,
            cpu.r,
            bus.mem[0x5000]
        ),
        (0x8002, 37, 0, 0x4F, 0xFF, 0xFF, 0x8001, 4, 0xBB)
    );
    assert_eq!(
        (
            bus.log[4].t,
            bus.log[4].kind,
            bus.log[4].addr,
            bus.log[5].t,
            bus.log[6].t,
            bus.log[6].kind,
            bus.log[6].addr,
            bus.log[7].t
        ),
        (21, Kind::Fetch, 0x8000, 25, 29, Kind::Read, 0x4000, 32)
    );
}

#[test]
fn cpd_cpdr_flags_wz_wrap_and_match_stop() {
    // CPD (ED A9): A=0x24, [HL]=0x18 -> res=0x0C, H=1; X/Y из res-H=0x0B -> X=1,Y=1;
    // C сохраняется (1), N=1, PV=(BC_after!=0); HL/BC декремент с обёрткой; WZ-1; 16 T.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xA9]);
    bus.mem[0x0000] = 0x18;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.a = 0x24;
    cpu.b = 0;
    cpu.c = 2;
    cpu.f = FLAG_C;
    cpu.wz = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.h,
            cpu.l,
            cpu.c,
            cpu.f,
            cpu.tstates,
            cpu.wz,
            cpu.q,
            cpu.r
        ),
        (
            0x8002,
            0xFF,
            0xFF,
            1,
            FLAG_H | FLAG_N | FLAG_PV | FLAG_X | FLAG_Y | FLAG_C,
            16,
            0xFFFF,
            true,
            2
        )
    );
    assert_eq!(
        (
            bus.log.len(),
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr
        ),
        (3, 8, Kind::Read, 0x0000)
    );

    // CPIR останавливается при A==(HL), даже если BC после декремента != 0; WZ+1.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB1]);
    bus.mem[0x4000] = 0x10;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.a = 0x10;
    cpu.h = 0x40;
    cpu.c = 3;
    cpu.wz = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.c,
            cpu.f & (FLAG_Z | FLAG_PV),
            cpu.tstates,
            cpu.wz,
            cpu.r
        ),
        (0x8002, 2, FLAG_Z | FLAG_PV, 16, 0x0001, 2)
    );

    // CPDR: ищем 0x10 в [0x4001]=0x20, [0x4000]=0x10, BC=2.
    // Первая итерация: не совпало, BC=1 -> повтор (21 T, WZ=адрес+1=0x8001).
    // Вторая: совпало -> стоп (16 T), WZ = 0x8001-1 = 0x8000, PV=0, Z=1.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB9]);
    bus.mem[0x4001] = 0x20;
    bus.mem[0x4000] = 0x10;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.a = 0x10;
    cpu.h = 0x40;
    cpu.l = 1;
    cpu.c = 2;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.c,
            cpu.l,
            cpu.wz,
            cpu.f & (FLAG_Z | FLAG_PV),
            cpu.r
        ),
        (0x8000, 21, 1, 0, 0x8001, FLAG_PV, 2)
    );
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.c,
            cpu.l,
            cpu.wz,
            cpu.f & (FLAG_Z | FLAG_PV),
            cpu.r
        ),
        (0x8002, 37, 0, 0xFF, 0x8000, FLAG_Z, 4)
    );

    // CPI: X/Y от A-(HL)-H: A=0x01,[HL]=0x02 -> res=0xFF,H=1, n=0xFE -> X=1,Y=1;
    // C сохраняется=0; BC 0->0xFFFF => PV=1; WZ 0xFFFF+1=0.
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA1]);
    bus.mem[0x4000] = 0x02;
    let mut cpu = Cpu::new();
    cpu.a = 0x01;
    cpu.h = 0x40;
    cpu.b = 0;
    cpu.c = 0;
    cpu.f = 0;
    cpu.wz = 0xFFFF;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.f, cpu.wz, cpu.tstates),
        (
            0xFF,
            0xFF,
            FLAG_S | FLAG_H | FLAG_N | FLAG_PV | FLAG_X | FLAG_Y,
            0x0000,
            16
        )
    );
}

#[test]
fn ind_indr_semantics_flags_repeat_and_wz() {
    // IND (ED AA): B=2, C=0xFE, порт BC=0x02FE -> 0x02 в [HL=0]; HL-- с обёрткой, B=1;
    // H=C=0 (C-1=0xFD +2=0xFF без переноса), PV=1, SZYX=0, N=0 -> F=0x04;
    // WZ=BC_old-1=0x02FD; In t=9, Write t=13; 16 T.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xAA]);
    bus.io_in[0x02FE] = 0x02;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0xFE;
    cpu.h = 0;
    cpu.l = 0;
    cpu.f = 0xFF;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.b,
            cpu.c,
            cpu.h,
            cpu.l,
            cpu.f,
            cpu.tstates,
            cpu.wz,
            cpu.q,
            cpu.r
        ),
        (0x8002, 1, 0xFE, 0xFF, 0xFF, FLAG_PV, 16, 0x02FD, true, 2)
    );
    assert_eq!(
        (
            bus.log.len(),
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].value,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr,
            bus.log[3].value,
            bus.mem[0]
        ),
        (
            4,
            9,
            Kind::In,
            0x02FE,
            0x02,
            13,
            Kind::Write,
            0x0000,
            0x02,
            0x02
        )
    );

    // INDR (ED BA): B=2 -> две итерации: порты 0x02FE, 0x01FE; [0x4001]=0x02, [0x4000]=0x00;
    // первая повтор (21 T, WZ=0x8001), вторая финал (16 T, WZ=BC_old-1=0x01FD); флаги пересчитаны.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xBA]);
    bus.io_in[0x02FE] = 0x02;
    bus.io_in[0x01FE] = 0x00;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0xFE;
    cpu.h = 0x40;
    cpu.l = 1;
    cpu.step(&mut bus);
    // итерация 1: val=0x02, B'=1: C-1=0xFD+2=0xFF (hcf=0); repeat p=(7^1)=6,
    // PV=parity(6^(B'&7=1)=7)=odd -> 0; остальные флаги 0 -> F=0
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f, cpu.wz, cpu.r),
        (0x8000, 21, 1, 0, 0, 0x8001, 2)
    );
    cpu.step(&mut bus);
    // итерация 2: val=0x00, B'=0: C-1=0xFD, sum=0xFD (hcf=0); PV=parity(5^0=5)=even -> PV;
    // B'=0 -> Z; F=0x44
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f, cpu.wz, cpu.r),
        (0x8002, 37, 0, 0xFF, FLAG_Z | FLAG_PV, 0x01FD, 4)
    );
    assert_eq!((bus.mem[0x4001], bus.mem[0x4000]), (0x02, 0x00));
    assert_eq!(
        (
            bus.log[6].t,
            bus.log[6].kind,
            bus.log[6].addr,
            bus.log[7].t,
            bus.log[7].kind,
            bus.log[7].addr
        ),
        (30, Kind::In, 0x01FE, 34, Kind::Write, 0x4000)
    );
}

#[test]
fn outi_outd_otir_otdr_semantics_flags_and_wz() {
    // OUTI (ED A3): [HL=0x4000]=0x80 -> порт BC=0x817F (B до декремента), B'=0x80, HL=0x4001 (new L=1);
    // base=new L=1 +0x80=0x81 без переноса; S (B'.7), N (val.7), PV=parity(1^0x80=0x81)=even -> PV; F=0x86;
    // WZ=BC_after+1=0x807F+1=0x8080; Read t=9, Out t=12; 16 T.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xA3]);
    bus.mem[0x4000] = 0x80;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 0x81;
    cpu.c = 0x7F;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.f = 0xFF;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.b,
            cpu.c,
            cpu.h,
            cpu.l,
            cpu.f,
            cpu.tstates,
            cpu.wz,
            cpu.q,
            cpu.r
        ),
        (
            0x8002,
            0x80,
            0x7F,
            0x40,
            1,
            FLAG_S | FLAG_N | FLAG_PV,
            16,
            0x8080,
            true,
            2
        )
    );
    assert_eq!(
        (
            bus.log.len(),
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].value,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr,
            bus.log[3].value
        ),
        (4, 9, Kind::Read, 0x4000, 0x80, 12, Kind::Out, 0x817F, 0x80)
    );

    // OUTD (ED AB): [HL=0x4000]=0xFF, B=0x09,C=0x01 -> B'=0x08, HL=0x3FFF (new L=0xFF);
    // base=new L=0xFF +0xFF=0x1FE -> H|C; B'=0x08 -> X, N (val.7), PV=parity(6^8=14)=odd -> 0; F=0x1B;
    // WZ=BC_after-1=0x0801-1=0x0800.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xAB]);
    bus.mem[0x4000] = 0xFF;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 0x09;
    cpu.c = 0x01;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.b, cpu.h, cpu.l, cpu.f, cpu.tstates, cpu.wz),
        (
            0x8002,
            8,
            0x3F,
            0xFF,
            FLAG_H | FLAG_C | FLAG_X | FLAG_N,
            16,
            0x0800
        )
    );
    assert_eq!(
        (
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr,
            bus.log[3].value
        ),
        (9, Kind::Read, 0x4000, 12, Kind::Out, 0x0901, 0xFF)
    );

    // OTDR (ED BB): B=2,C=0xFE, [0x4001]=0x11, [0x4000]=0x22 -> порты 0x02FE, 0x01FE;
    // 21+16 T, WZ финал=0x00FE-1=0x00FD.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xBB]);
    bus.mem[0x4001] = 0x11;
    bus.mem[0x4000] = 0x22;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0xFE;
    cpu.h = 0x40;
    cpu.l = 1;
    cpu.step(&mut bus);
    // val=0x11, B'=1: new L=0; sum=0x11 (hcf=0); repeat p=(1^1)=0, p^(B'&7=1)=1 odd -> PV=0;
    // N=0; F=0
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f, cpu.wz, cpu.r),
        (0x8000, 21, 1, 0, 0, 0x8001, 2)
    );
    cpu.step(&mut bus);
    // val=0x22, B'=0: new L=0xFF; sum=0xFF+0x22=0x121 hcf -> H|C; Z; N=0;
    // PV=parity(1^0)=odd -> 0 -> F=Z|H|C=0x51
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f, cpu.wz, cpu.r),
        (0x8002, 37, 0, 0xFF, FLAG_Z | FLAG_H | FLAG_C, 0x00FD, 4)
    );
    let outs: Vec<_> = bus
        .log
        .iter()
        .filter(|a| a.kind == Kind::Out)
        .map(|a| (a.addr, a.value))
        .collect();
    assert_eq!(outs, vec![(0x02FE, 0x11), (0x01FE, 0x22)]);
    assert_eq!(
        (
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[3].t,
            bus.log[6].t,
            bus.log[7].t
        ),
        (9, Kind::Read, 0x4001, 12, 30, 33)
    );
}

#[test]
fn block_io_flags_gimeno_vectors() {
    // (op, B до, C, value, ожидаемый F)
    let cases: &[(u8, u8, u8, u8, u8)] = &[
        (0xA2, 0x11, 0xFE, 0x02, 0x15), // INI: C+1=0xFF +2 -> перенос; PV=parity(1^0x10)=even; B'=0x10
        (0xA2, 0x01, 0xFF, 0xFF, 0x42), // INI: C+1 wraps 0 -> нет переноса; B'=0 -> Z; N=val.7; PV=parity(7)=odd
        (0xAA, 0x02, 0x00, 0x02, 0x15), // IND: C-1=0xFF +2 -> перенос; PV=parity(1^1)=even; B'=1
        (0xA3, 0x81, 0x7F, 0x80, 0x86), // OUTI: new L=1 +0x80=0x81 без переноса; B'=0x80 -> S; N; PV=parity(1^0x80)=even
        (0xAB, 0x09, 0x01, 0xFF, 0x1B), // OUTD: new L=0xFF +0xFF=0x1FE перенос; B'=0x08 -> X; N; PV=parity(6^8)=odd
        (0xAB, 0x31, 0x11, 0x00, 0x20), // OUTD: new L=0xFF +0=0xFF; B'=0x30 -> Y; PV=parity(7^0x30)=odd
    ];
    for (idx, &(op, b, c, val, exp_f)) in cases.iter().enumerate() {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xED, op]);
        bus.mem[0x4000] = val;
        bus.io_in[(((b as u16) << 8) | c as u16) as usize] = val;
        let mut cpu = Cpu::new();
        cpu.b = b;
        cpu.c = c;
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.f = 0xAA;
        cpu.step(&mut bus);
        let inc = matches!(op, 0xA2 | 0xA3);
        let new_b = b.wrapping_sub(1);
        let new_l = if inc { 0x01 } else { 0xFF };
        let bc_old = u16::from_be_bytes([b, c]);
        let bc_after = u16::from_be_bytes([new_b, c]);
        let exp_wz = if matches!(op, 0xA2 | 0xAA) {
            bc_old.wrapping_add(if inc { 1 } else { u16::MAX })
        } else {
            bc_after.wrapping_add(if inc { 1 } else { u16::MAX })
        };
        assert_eq!(
            (cpu.b, cpu.f, cpu.tstates, cpu.wz, cpu.l, cpu.q, cpu.r),
            (new_b, exp_f, 16, exp_wz, new_l, true, 2),
            "case {idx}: op={op:#04x}"
        );
        if matches!(op, 0xA2 | 0xAA) {
            assert_eq!(bus.mem[0x4000], val, "case {idx}: op={op:#04x}");
            assert_eq!(
                (
                    bus.log[2].kind,
                    bus.log[2].t,
                    bus.log[2].addr,
                    bus.log[2].value,
                    bus.log[3].kind,
                    bus.log[3].t,
                    bus.log[3].addr,
                    bus.log[3].value
                ),
                (Kind::In, 9, bc_old, val, Kind::Write, 13, 0x4000, val),
                "case {idx}: op={op:#04x}"
            );
        } else {
            assert_eq!(
                (
                    bus.log[2].kind,
                    bus.log[2].t,
                    bus.log[2].addr,
                    bus.log[2].value,
                    bus.log[3].kind,
                    bus.log[3].t,
                    bus.log[3].addr,
                    bus.log[3].value
                ),
                (Kind::Read, 9, 0x4000, val, Kind::Out, 12, bc_old, val),
                "case {idx}: op={op:#04x}"
            );
        }
    }
}

#[test]
fn outi_outd_flags_use_new_l() {
    // OUTI (ED A3): B=0x10,C=0x7F,HL=0x4000,[HL]=0x90 -> B'=0x0F, HL=0x4001 (new L=1);
    // base=new L=1, sum=0x91 (no H/C), p=(1^0x0F)=14 parity odd -> PV=0; X из B' (0x08), N (val.7) ->
    // F = FLAG_X | FLAG_N = 0x0A (старая C+1 формула дала бы H|C).
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA3]);
    bus.mem[0x4000] = 0x90;
    let mut cpu = Cpu::new();
    cpu.b = 0x10;
    cpu.c = 0x7F;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.h, cpu.l, cpu.f, cpu.tstates, cpu.pc),
        (0x0F, 0x7F, 0x40, 0x01, FLAG_X | FLAG_N, 16, 2)
    );

    // OUTD (ED AB): B=0x08,C=0x7F,HL=0x4000,[HL]=0x01 -> B'=0x07, new L=0xFF;
    // sum=0x100 -> H|C; F = FLAG_H | FLAG_C = 0x11 (старая C-1 формула без переноса).
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xAB]);
    bus.mem[0x4000] = 0x01;
    let mut cpu = Cpu::new();
    cpu.b = 0x08;
    cpu.c = 0x7F;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.h, cpu.l, cpu.f, cpu.tstates, cpu.pc),
        (0x07, 0x7F, 0x3F, 0xFF, FLAG_H | FLAG_C, 16, 2)
    );
}

#[test]
fn repeat_cycle_sets_xy_from_start_pc_and_banks_h_pv() {
    // OTIR (ED B3) в PC=0x2800 (bits13/11 = 1/1 -> Y|X=0x28), B=2,C=0,HL=0x4000,[HL]=0x80:
    // new B'=1, new L=1, sum=0x81 (hcf=0), p=(1^1)=0; PV=parity(p^(B'&7=1))=odd -> 0;
    // N=1; S/Z=0; F = Y|X|N = 0x2A; PC после шага снова 0x2800, tstates=21.
    let mut bus = TestBus::new();
    bus.mem[0x2800..0x2802].copy_from_slice(&[0xED, 0xB3]);
    bus.mem[0x4000] = 0x80;
    let mut cpu = Cpu::new();
    cpu.pc = 0x2800;
    cpu.b = 2;
    cpu.c = 0;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f),
        (0x2800, 21, 1, 1, FLAG_Y | FLAG_X | FLAG_N)
    );

    // Тот же OTIR в PC=0x8000 (X/Y=0), B=2,C=0,HL=0x3FFE,[HL]=0x80 ->
    // new L=0xFF, sum=0x17F (hcf=1), B'=1 low nibble !=0 -> H=0, C=1, N=1,
    // p=(7^1)=6 parity even -> PV=1; F = C|N|PV = 0x07.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB3]);
    bus.mem[0x3FFE] = 0x80;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0;
    cpu.h = 0x3F;
    cpu.l = 0xFE;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f),
        (0x8000, 21, 1, 0xFF, FLAG_C | FLAG_N | FLAG_PV)
    );

    // INIR (ED B2): PC=0x8000, B=2,C=0xFE (C+1=0xFF), [port]=0x01 -> sum=0x100 hcf, B'=1,
    // value.7=0 -> N=0; B' low nibble !=0xF -> H=0, C=1; p=(0^1)=1, (B'+1)&7=2,
    // p^2=3 (2 единицы) -> PV=1; F = C|PV = 0x05.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB2]);
    bus.io_in[0x02FE] = 0x01;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0xFE;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f),
        (0x8000, 21, 1, 1, FLAG_C | FLAG_PV)
    );

    // INIR, hcf=0 branch с PV=1: PC=0x8000, B=2,C=0, [0x0200]=0x02 -> sum=3, B'=1,
    // p=(3^1)=2, p^(B'&7=1)=3 (2 единицы) -> PV=1; F=PV=0x04.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB2]);
    bus.io_in[0x0200] = 0x02;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 2;
    cpu.c = 0;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f),
        (0x8000, 21, 1, 1, FLAG_PV)
    );

    // INIR, hcf=1, value.7=0, H-ветка: PC=0x8000, B=0x10,C=0xFE, [0x10FE]=0x7F ->
    // C+1=0xFF, sum=0x17E, B'=0x0F (low nibble 0xF -> H), C=1; p=(6^0x0F)=9,
    // (B'+1)&7=0, parity(9)=even -> PV; F = H|C|PV = 0x15.
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, 0xB2]);
    bus.io_in[0x10FE] = 0x7F;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.b = 0x10;
    cpu.c = 0xFE;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.l, cpu.f),
        (0x8000, 21, 0x0F, 1, FLAG_H | FLAG_C | FLAG_PV)
    );
}

#[test]
fn ldir_cpir_repeat_rewrites_xy_from_start_pc() {
    // LDIR (ED B0) с PC=0x2800, BC=2 -> после шага PC=0x2800, tstates=21; X/Y = 0x28;
    let mut bus = TestBus::new();
    bus.mem[0x2800..0x2802].copy_from_slice(&[0xED, 0xB0]);
    bus.mem[0x4000] = 0x00;
    let mut cpu = Cpu::new();
    cpu.pc = 0x2800;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.d = 0x50;
    cpu.e = 0;
    cpu.b = 0;
    cpu.c = 2;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.f & (FLAG_X | FLAG_Y)),
        (0x2800, 21, 1, FLAG_X | FLAG_Y)
    );
    assert_eq!(cpu.f, FLAG_X | FLAG_Y | FLAG_PV);

    // CPIR (ED B1) с A != (HL), BC=2 -> X/Y = 0x28.
    let mut bus = TestBus::new();
    bus.mem[0x2800..0x2802].copy_from_slice(&[0xED, 0xB1]);
    bus.mem[0x4000] = 0x20;
    let mut cpu = Cpu::new();
    cpu.pc = 0x2800;
    cpu.a = 0x10;
    cpu.h = 0x40;
    cpu.l = 0;
    cpu.b = 0;
    cpu.c = 2;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.c, cpu.f & (FLAG_X | FLAG_Y)),
        (0x2800, 21, 1, FLAG_X | FLAG_Y)
    );
    assert_eq!(cpu.f, FLAG_S | FLAG_N | FLAG_PV | FLAG_X | FLAG_Y);
}

#[test]
fn ed_block_wz_wrap_and_repeat_corners() {
    // INI: BC_old=0xFFFF -> WZ=0x0000 (обёртка)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA2]);
    let mut cpu = Cpu::new();
    cpu.b = 0xFF;
    cpu.c = 0xFF;
    cpu.h = 0x40;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.h, cpu.l, cpu.wz), (0xFE, 0x40, 1, 0x0000));

    // IND: BC_old=0x0000 -> WZ=0xFFFF
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xAA]);
    let mut cpu = Cpu::new();
    cpu.b = 0;
    cpu.c = 0;
    cpu.h = 0x40;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.h, cpu.l, cpu.wz), (0xFF, 0x3F, 0xFF, 0xFFFF));

    // OUTI: B=0 -> B'=0xFF (обёртка), BC_after=0xFFFF -> WZ=0x0000
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xA3]);
    let mut cpu = Cpu::new();
    cpu.b = 0;
    cpu.c = 0xFF;
    cpu.h = 0x40;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.l, cpu.wz), (0xFF, 0x01, 0x0000));

    // OUTD: B=1,C=0 -> B'=0, BC_after=0x0000 -> WZ=0xFFFF
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xAB]);
    let mut cpu = Cpu::new();
    cpu.b = 1;
    cpu.c = 0;
    cpu.h = 0x40;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.l, cpu.wz), (0, 0xFF, 0xFFFF));

    // INIR финал (B=1 -> 0): WZ = BC_old + 1 = 0x0100 + C + 1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xB2]);
    let mut cpu = Cpu::new();
    cpu.b = 1;
    cpu.c = 0x34;
    cpu.h = 0x40;
    cpu.wz = 0x1234;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.wz, cpu.r),
        (2, 16, 0, 0x0135, 2)
    );

    // OTIR финал (B=1 -> 0): WZ = BC_after + 1 = C + 1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xB3]);
    bus.mem[0x4000] = 0x55;
    let mut cpu = Cpu::new();
    cpu.b = 1;
    cpu.c = 0x34;
    cpu.h = 0x40;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.wz, cpu.r),
        (2, 16, 0, 0x0035, 2)
    );

    // OTDR финал (B=1 -> 0, C=0): WZ = BC_after - 1 = 0xFFFF
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xED, 0xBB]);
    bus.mem[0x4000] = 0x55;
    let mut cpu = Cpu::new();
    cpu.b = 1;
    cpu.c = 0;
    cpu.h = 0x40;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.b, cpu.wz, cpu.r),
        (2, 16, 0, 0xFFFF, 2)
    );
}

#[test]
fn ed_block_all_opcodes_single_iteration_timing_r_q() {
    let ops = [
        0xA0u8, 0xA1, 0xA2, 0xA3, 0xA8, 0xA9, 0xAA, 0xAB, 0xB0, 0xB1, 0xB2, 0xB3, 0xB8, 0xB9, 0xBA,
        0xBB,
    ];
    for &op in &ops {
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, op]);
        bus.mem[0x4000] = 0x10;
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.h = 0x40;
        cpu.l = 0;
        cpu.d = 0x50;
        cpu.e = 0;
        cpu.a = 0x10;
        // Одиночная итерация: BC=1 для LD, совпадение A==(HL) для CP, B=1 для IN/OUT.
        match op {
            0xA0 | 0xA8 | 0xB0 | 0xB8 => {
                cpu.b = 0;
                cpu.c = 1;
            }
            0xA1 | 0xA9 | 0xB1 | 0xB9 => {
                cpu.b = 0;
                cpu.c = 2;
            }
            _ => {
                cpu.b = 1;
                cpu.c = 0xFE;
            }
        }
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.r, cpu.q),
            (0x8002, 16, 2, true),
            "opcode {op:#04x}"
        );
        assert_eq!(
            (
                bus.log[0].t,
                bus.log[0].kind,
                bus.log[0].addr,
                bus.log[0].value
            ),
            (0, Kind::Fetch, 0x8000, 0xED),
            "opcode {op:#04x}"
        );
        assert_eq!(
            (
                bus.log[1].t,
                bus.log[1].kind,
                bus.log[1].addr,
                bus.log[1].value
            ),
            (4, Kind::Fetch, 0x8001, op),
            "opcode {op:#04x}"
        );
    }
}

#[test]
fn ed_block_repeat_r_plus_2_and_stop_conditions() {
    // Все повторяемые опкоды: первая итерация с повтором — 21 T, PC на ED-префиксе, R+2;
    // вторая (финальная) — 16 T, PC за инструкцией, R ещё +2.
    for &op in &[0xB0u8, 0xB8, 0xB1, 0xB9, 0xB2, 0xBA, 0xB3, 0xBB] {
        let mut bus = TestBus::new();
        bus.mem[0x8000..0x8002].copy_from_slice(&[0xED, op]);
        match op {
            0xB0 => {
                bus.mem[0x4000] = 1;
                bus.mem[0x4001] = 2;
            }
            0xB8 => {
                bus.mem[0x4001] = 1;
                bus.mem[0x4000] = 2;
            }
            0xB1 => {
                bus.mem[0x4000] = 0x20;
                bus.mem[0x4001] = 0x10;
            }
            0xB9 => {
                bus.mem[0x4001] = 0x20;
                bus.mem[0x4000] = 0x10;
            }
            _ => {
                bus.mem[0x4001] = 0x11;
                bus.mem[0x4000] = 0x22;
            }
        }
        let mut cpu = Cpu::new();
        cpu.pc = 0x8000;
        cpu.a = 0x10;
        cpu.h = 0x40;
        cpu.d = 0x50;
        cpu.e = 0;
        match op {
            0xB0 => {
                cpu.b = 0;
                cpu.c = 2;
                cpu.l = 0;
            }
            0xB8 => {
                cpu.b = 0;
                cpu.c = 2;
                cpu.l = 1;
                cpu.e = 1;
            }
            0xB1 => {
                cpu.b = 0;
                cpu.c = 2;
                cpu.l = 0;
            }
            0xB9 => {
                cpu.b = 0;
                cpu.c = 2;
                cpu.l = 1;
            }
            _ => {
                cpu.b = 2;
                cpu.c = 0xFE;
                cpu.l = if matches!(op, 0xBA | 0xBB) { 1 } else { 0 };
            }
        }
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.r, cpu.q, cpu.wz),
            (0x8000, 21, 2, true, 0x8001),
            "opcode {op:#04x} repeat"
        );
        cpu.step(&mut bus);
        let final_wz = match op {
            0xB0 | 0xB8 => 0x8001, // LDIR/LDDR: финальная итерация WZ не меняет
            0xB1 => 0x8002,        // CPIR: WZ+1 от 0x8001
            0xB9 => 0x8000,        // CPDR: WZ-1 от 0x8001
            0xB2 => 0x01FF,        // INIR: BC_old (0x01FE) + 1
            0xBA => 0x01FD,        // INDR: BC_old (0x01FE) - 1
            0xB3 => 0x00FF,        // OTIR: BC_after (0x00FE) + 1
            _ => 0x00FD,           // OTDR: BC_after (0x00FE) - 1
        };
        assert_eq!(
            (cpu.pc, cpu.tstates, cpu.r, cpu.q, cpu.wz),
            (0x8002, 37, 4, true, final_wz),
            "opcode {op:#04x} final"
        );
    }
}

#[test]
fn dd_fd_swap_hl_with_index_and_prefix_chains() {
    // LD IX,0x1234 (DD 21 34 12): 14 T, R+2
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0x21, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.h, cpu.l, cpu.pc, cpu.tstates, cpu.r),
        (0x1234, 0, 0, 4, 14, 2)
    );
    // DD FD 21 34 12 -> LD IY,0x1234: действует последний префикс, 18 T, R+3
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0xDD, 0xFD, 0x21, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.iy, cpu.ix, cpu.pc, cpu.tstates, cpu.r),
        (0x1234, 0, 5, 18, 3)
    );
    // DD ED 56 -> IM 1; ED-страница игнорирует DD по смыслу, но префикс стоит 4 T: 12 T, R+3
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0xED, 0x56]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.im, cpu.tstates, cpu.r), (1, 12, 3));
    // DD EB -> EX DE,HL (HL не заменяется на IX): 8 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xEB]);
    let mut cpu = Cpu::new();
    cpu.h = 0x11;
    cpu.l = 0x22;
    cpu.d = 0x33;
    cpu.e = 0x44;
    cpu.ix = 0x9999;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.d, cpu.e, cpu.ix, cpu.tstates),
        (0x33, 0x44, 0x11, 0x22, 0x9999, 8)
    );
    // JP (IX) (DD E9): 8 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xE9]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x4321;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (0x4321, 8));
}

#[test]
fn indexed_displacement_and_undocumented_half_registers() {
    // LD A,(IX+2) (DD 7E 02): 19 T, WZ=0x4002
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x7E, 0x02]);
    bus.mem[0x4002] = 0x55;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.wz, cpu.pc), (0x55, 19, 0x4002, 3));
    // LD H,(IX-1) (DD 66 FF): H — обычный H; IX не меняется; 19 T
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x66, 0xFF]);
    bus.mem[0x3FFF] = 0x77;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.ix, cpu.tstates), (0x77, 0x4000, 19));
    // LD IXH,0x56 (DD 26 56): 11 T -> IX=0x5634
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x26, 0x56]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.tstates), (0x5634, 11));
    // ADD A,IXH (DD 84): 8 T; 0x7F + 0x01 = 0x80, F=S|H|PV=0x94
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x84]);
    let mut cpu = Cpu::new();
    cpu.a = 0x7F;
    cpu.ix = 0x0100;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x80, 0x94, 8));
    // INC (IX+5) (DD 34 05): 23 T
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x34, 0x05]);
    bus.mem[0x5005] = 0x0F;
    let mut cpu = Cpu::new();
    cpu.ix = 0x5000;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x5005], cpu.tstates, cpu.wz), (0x10, 23, 0x5005));
    // ADD IX,BC (DD 09): 15 T; 0x0FFF + 1 = 0x1000, F=H(0x10), WZ=старый IX+1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x09]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x0FFF;
    cpu.c = 1;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.f, cpu.tstates, cpu.wz),
        (0x1000, 0x10, 15, 0x1000)
    );
}

#[test]
fn ddcb_ops_and_undocumented_register_copy() {
    // RLC (IX+2) (DD CB 02 06): 23 T, WZ=0x4002, [0x4002]=0x81 -> 0x03, F=0x05, R+2
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, 0x06]);
    bus.mem[0x4002] = 0x81;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4002], cpu.f, cpu.tstates, cpu.wz, cpu.r),
        (0x03, 0x05, 23, 0x4002, 2)
    );
    // RLC (IX+2),B (DD CB 02 00): результат пишется и в память, и в B
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, 0x00]);
    bus.mem[0x4002] = 0x81;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4002], cpu.b, cpu.tstates), (0x03, 0x03, 23));
    // BIT 0,(IX+0) (DD CB 00 46): 20 T, X/Y из старшего байта WZ=0x2800 -> Y|X; Z|H|PV
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x00, 0x46]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x2800;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.wz), (0x7C, 20, 0x2800));
    // SET 3,(IX-1),A (DD CB FF DF): 23 T, результат в (IX-1) и в A.
    // В плане здесь опечатка (0xDE = z=6, копии в регистр нет); z=7 — A.
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0xFF, 0xDF]);
    bus.mem[0x3FFF] = 0x01;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x3FFF], cpu.a, cpu.tstates), (0x09, 0x09, 23));
    // SET 3,(IX-1) с z=6 (0xDE): копии в регистр нет, меняется только память
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0xFF, 0xDE]);
    bus.mem[0x3FFF] = 0x01;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.a = 0xAA;
    cpu.b = 0xBB;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x3FFF], cpu.a, cpu.b, cpu.tstates),
        (0x09, 0xAA, 0xBB, 23)
    );
}

#[test]
fn fd_prefix_variants_and_chains() {
    // FD 21 34 12 -> LD IY,0x1234: 14 T, R+2
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0x21, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.iy, cpu.ix, cpu.pc, cpu.tstates, cpu.r),
        (0x1234, 0, 4, 14, 2)
    );
    // FD 7E FE -> LD A,(IY-2): 19 T, WZ=0x3FFE
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x7E, 0xFE]);
    bus.mem[0x3FFE] = 0x42;
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.tstates, cpu.wz, cpu.pc, cpu.r),
        (0x42, 19, 0x3FFE, 3, 2)
    );
    // FD 26 78 -> LD IYH,0x78: IY=0x1234 -> 0x7834, 11 T
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x26, 0x78]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.iy, cpu.tstates, cpu.r), (0x7834, 11, 2));
    // FD 2E 99 -> LD IYL,0x99: 11 T
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x2E, 0x99]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.iy, cpu.tstates), (0x1299, 11));
    // FD 09 -> ADD IY,BC: 15 T, WZ=старый IY+1, q=true
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0x09]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x0FFF;
    cpu.b = 0;
    cpu.c = 1;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.iy, cpu.f, cpu.tstates, cpu.wz, cpu.q),
        (0x1000, FLAG_H, 15, 0x1000, true)
    );
    // FD CB 01 06 -> RLC (IY+1): 23 T, R+2, WZ=0x4001
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0xCB, 0x01, 0x06]);
    bus.mem[0x4001] = 0x81;
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4001], cpu.f, cpu.tstates, cpu.wz, cpu.r, cpu.q),
        (0x03, 0x05, 23, 0x4001, 2, true)
    );
    // DD FD 21 34 12 -> действует последний префикс FD: LD IY,0x1234, 18 T, R+3
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0xDD, 0xFD, 0x21, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.iy, cpu.ix, cpu.pc, cpu.tstates, cpu.r),
        (0x1234, 0, 5, 18, 3)
    );
    // FD DD 21 34 12 -> действует последний префикс DD: LD IX,0x1234
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0xFD, 0xDD, 0x21, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.iy, cpu.pc, cpu.tstates, cpu.r),
        (0x1234, 0, 5, 18, 3)
    );
    // DD DD 21 34 12 -> LD IX,0x1234, 18 T, R+3
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0xDD, 0xDD, 0x21, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.pc, cpu.tstates, cpu.r), (0x1234, 5, 18, 3));
    // DD FD ED 56 -> IM 1, игнорируются оба префикса: 16 T, R+4
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xFD, 0xED, 0x56]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.im, cpu.tstates, cpu.r, cpu.pc), (1, 16, 4, 4));
    // DD ED 6B (LD HL,(nn)): ED-страница игнорирует DD по смыслу (HL, не IX),
    // но префикс стоит 4 T: 20 + 4 = 24 T, R=3, WZ=nn+1
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0xDD, 0xED, 0x6B, 0x00, 0x40]);
    bus.mem[0x4000] = 0xCD;
    bus.mem[0x4001] = 0xAB;
    let mut cpu = Cpu::new();
    cpu.ix = 0x1111;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.ix, cpu.tstates, cpu.r, cpu.wz),
        (0xAB, 0xCD, 0x1111, 24, 3, 0x4001)
    );
}

#[test]
fn ddcb_rotations_and_shifts_on_index_memory() {
    // (sub, value, F до, (value', F'))
    let cases: &[(u8, u8, u8, u8, u8)] = &[
        (0x06, 0x81, 0, 0x03, 0x05),      // RLC
        (0x0E, 0x81, 0, 0xC0, 0x85),      // RRC
        (0x16, 0x81, 0, 0x02, 0x01),      // RL: старый C=0
        (0x16, 0x81, FLAG_C, 0x03, 0x05), // RL: старый C=1
        (0x1E, 0x81, 0, 0x40, 0x01),      // RR: старый C=0
        (0x1E, 0x01, FLAG_C, 0x80, 0x81), // RR: старый C=1
        (0x26, 0x14, FLAG_C, 0x28, 0x2C), // SLA: X/Y из результата
        (0x2E, 0x81, 0, 0xC0, 0x85),      // SRA
        (0x36, 0x80, 0, 0x01, 0x01),      // SLL
        (0x3E, 0x80, 0, 0x40, 0x00),      // SRL
    ];
    for &(sub, v, f, exp_v, exp_f) in cases {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, sub]);
        bus.mem[0x4002] = v;
        let mut cpu = Cpu::new();
        cpu.ix = 0x4000;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4002], cpu.f, cpu.tstates, cpu.q, cpu.r, cpu.wz),
            (exp_v, exp_f, 23, true, 2, 0x4002),
            "sub {sub:#04x}"
        );
    }
    // RLC (IX+2),C (sub 0x01): и память, и C получают результат
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, 0x01]);
    bus.mem[0x4002] = 0x81;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.c = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4002], cpu.c, cpu.tstates, cpu.q),
        (0x03, 0x03, 23, true)
    );
    // RLC (IY-1),H (sub 0x04): копия в обычный H (не IYH), IY не меняется
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0xCB, 0xFF, 0x04]);
    bus.mem[0x3FFF] = 0x81;
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.h = 0xAA;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x3FFF], cpu.h, cpu.iy, cpu.tstates),
        (0x03, 0x03, 0x4000, 23)
    );
}

#[test]
fn ddcb_res_set_register_copies_and_z6_no_copy() {
    let targets = [0u8, 1, 2, 3, 4, 5, 7];
    for &z in &targets {
        // RES 1,(IX+2),z: sub = 0x88 | z; 0xFF -> 0xFD
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, 0x88 | z]);
        bus.mem[0x4002] = 0xFF;
        let mut cpu = Cpu::new();
        cpu.ix = 0x4000;
        cpu.f = 0x12;
        cpu.q = true;
        cpu.b = 0xBB;
        cpu.c = 0xCC;
        cpu.d = 0xDD;
        cpu.e = 0xEE;
        cpu.h = 0x11;
        cpu.l = 0x22;
        cpu.a = 0xAA;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4002], cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
            (0xFD, 0x12, 23, false, 0x4002, 2),
            "RES z={z}"
        );
        let orig = [0xBBu8, 0xCC, 0xDD, 0xEE, 0x11, 0x22, 0xAA];
        let after = [cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a];
        for (i, &r) in targets.iter().enumerate() {
            let expected = if r == z { 0xFD } else { orig[i] };
            assert_eq!(after[i], expected, "RES z={z} reg {r}");
        }
        assert_eq!(cpu.ix, 0x4000, "RES z={z} IX unchanged");

        // SET 2,(IX+2),z: sub = 0xD0 | z; 0x01 -> 0x05
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, 0xD0 | z]);
        bus.mem[0x4002] = 0x01;
        let mut cpu = Cpu::new();
        cpu.ix = 0x4000;
        cpu.f = 0x12;
        cpu.q = true;
        cpu.b = 0xBB;
        cpu.c = 0xCC;
        cpu.d = 0xDD;
        cpu.e = 0xEE;
        cpu.h = 0x11;
        cpu.l = 0x22;
        cpu.a = 0xAA;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4002], cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
            (0x05, 0x12, 23, false, 0x4002, 2),
            "SET z={z}"
        );
        let orig = [0xBBu8, 0xCC, 0xDD, 0xEE, 0x11, 0x22, 0xAA];
        let after = [cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a];
        for (i, &r) in targets.iter().enumerate() {
            let expected = if r == z { 0x05 } else { orig[i] };
            assert_eq!(after[i], expected, "SET z={z} reg {r}");
        }
        assert_eq!(cpu.ix, 0x4000, "SET z={z} IX unchanged");
    }
    // z=6: копии в регистр нет (RES 1 z=6 = 0x8E, SET 2 z=6 = 0xD6)
    for &(sub, init, expected) in &[(0x8Eu8, 0xFFu8, 0xFDu8), (0xD6, 0x01, 0x05)] {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x02, sub]);
        bus.mem[0x4002] = init;
        let mut cpu = Cpu::new();
        cpu.ix = 0x4000;
        cpu.f = 0x12;
        cpu.q = true;
        cpu.b = 0xBB;
        cpu.c = 0xCC;
        cpu.d = 0xDD;
        cpu.e = 0xEE;
        cpu.h = 0x11;
        cpu.l = 0x22;
        cpu.a = 0xAA;
        cpu.step(&mut bus);
        assert_eq!(
            (bus.mem[0x4002], cpu.tstates, cpu.q),
            (expected, 23, false),
            "sub {sub:#04x}"
        );
        assert_eq!(
            (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l, cpu.a),
            (0xBB, 0xCC, 0xDD, 0xEE, 0x11, 0x22, 0xAA),
            "sub {sub:#04x} no copy"
        );
    }
    // FD variant: SET 0,(IY-1),A (FD CB FF C7, z=7)
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0xCB, 0xFF, 0xC7]);
    bus.mem[0x3FFF] = 0x00;
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x3FFF], cpu.a, cpu.tstates, cpu.wz),
        (0x01, 0x01, 23, 0x3FFF)
    );
}

#[test]
fn ddcb_bit_sets_xy_from_wz_and_never_writes_register() {
    let targets = [0u8, 1, 2, 3, 4, 5, 7];
    for &z in &targets {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0x00, 0x40 | z]); // BIT 0,(IX+0),z
        bus.mem[0x2800] = 0x01; // бит 0 установлен: Z=0, PV=0
        let mut cpu = Cpu::new();
        cpu.ix = 0x2800;
        cpu.f = FLAG_C;
        cpu.a = 0xAA;
        cpu.b = 0xBB;
        cpu.c = 0xCC;
        cpu.d = 0xDD;
        cpu.e = 0xEE;
        cpu.h = 0x11;
        cpu.l = 0x22;
        cpu.step(&mut bus);
        // F: H | X/Y(WZ hi=0x28) | C = 0x10 | 0x28 | 0x01 = 0x39
        assert_eq!(
            (cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
            (0x39, 20, true, 0x2800, 2),
            "BIT z={z}"
        );
        assert_eq!(
            (cpu.a, cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l),
            (0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x11, 0x22),
            "BIT z={z} must not write register"
        );
    }
}

#[test]
fn ddcb_negative_displacement_and_address_wrap() {
    // DD CB FE 06: IX=0x4000 -> 0x3FFE, RLC 0x81 -> 0x03
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCB, 0xFE, 0x06]);
    bus.mem[0x3FFE] = 0x81;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x3FFE], cpu.f, cpu.tstates, cpu.wz),
        (0x03, 0x05, 23, 0x3FFE)
    );
    // FD CB FF 06: IY=0x0000 -> 0xFFFF (wrap), RLC 0x81 -> 0x03
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0xCB, 0xFF, 0x06]);
    bus.mem[0xFFFF] = 0x81;
    let mut cpu = Cpu::new();
    cpu.iy = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0xFFFF], cpu.f, cpu.tstates, cpu.wz),
        (0x03, 0x05, 23, 0xFFFF)
    );
    // DD CB 80 06: d=-128, IX=0x0080 -> 0x0000
    let mut bus = TestBus::new();
    bus.mem[0x8000..0x8004].copy_from_slice(&[0xDD, 0xCB, 0x80, 0x06]);
    bus.mem[0x0000] = 0x81;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    cpu.ix = 0x0080;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x0000], cpu.tstates, cpu.wz), (0x03, 23, 0x0000));
}

#[test]
fn indexed_stack_ex_sp_and_16bit_loads() {
    // PUSH IX (DD E5): 15 T, R+2, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xE5]);
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.ix = 0x1234;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (
            bus.mem[0x3FFF],
            bus.mem[0x3FFE],
            cpu.sp,
            cpu.tstates,
            cpu.r,
            cpu.q
        ),
        (0x12, 0x34, 0x3FFE, 15, 2, false)
    );
    // POP IX (DD E1): 14 T, R+2, flags untouched, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xE1]);
    bus.mem[0x3FFE] = 0x34;
    bus.mem[0x3FFF] = 0x12;
    let mut cpu = Cpu::new();
    cpu.sp = 0x3FFE;
    cpu.f = 0x55;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.sp, cpu.f, cpu.tstates, cpu.r, cpu.q),
        (0x1234, 0x4000, 0x55, 14, 2, false)
    );
    // FD PUSH IY / POP IY
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0xE5]);
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.iy = 0xABCD;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x3FFF], bus.mem[0x3FFE], cpu.sp, cpu.tstates),
        (0xAB, 0xCD, 0x3FFE, 15)
    );
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0xE1]);
    bus.mem[0x3FFE] = 0xCD;
    bus.mem[0x3FFF] = 0xAB;
    let mut cpu = Cpu::new();
    cpu.sp = 0x3FFE;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.iy, cpu.sp, cpu.tstates, cpu.r),
        (0xABCD, 0x4000, 14, 2)
    );

    // EX (SP),IX (DD E3): 23 T, WZ=значение со стека (новый IX), q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xE3]);
    bus.mem[0x4000] = 0x78;
    bus.mem[0x4001] = 0x56;
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.ix = 0x1234;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.ix,
            bus.mem[0x4000],
            bus.mem[0x4001],
            cpu.sp,
            cpu.wz,
            cpu.tstates,
            cpu.r,
            cpu.q
        ),
        (0x5678, 0x34, 0x12, 0x4000, 0x5678, 23, 2, false)
    );
    // FD EX (SP),IY
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0xE3]);
    bus.mem[0x4000] = 0x78;
    bus.mem[0x4001] = 0x56;
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.iy = 0x1234;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.iy,
            bus.mem[0x4000],
            bus.mem[0x4001],
            cpu.wz,
            cpu.tstates
        ),
        (0x5678, 0x34, 0x12, 0x5678, 23)
    );

    // LD (nn),IX (DD 22): 20 T, WZ=nn+1, lo-hi order
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0x22, 0x00, 0x40]);
    let mut cpu = Cpu::new();
    cpu.ix = 0xABCD;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (
            bus.mem[0x4000],
            bus.mem[0x4001],
            cpu.wz,
            cpu.tstates,
            cpu.r,
            cpu.q
        ),
        (0xCD, 0xAB, 0x4001, 20, 2, false)
    );
    // LD IX,(nn) (DD 2A): 20 T, WZ=nn+1
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0x2A, 0x00, 0x40]);
    bus.mem[0x4000] = 0xCD;
    bus.mem[0x4001] = 0xAB;
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.wz, cpu.tstates, cpu.r, cpu.q),
        (0xABCD, 0x4001, 20, 2, false)
    );
    // FD LD (nn),IY / LD IY,(nn)
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0x22, 0x00, 0x40]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x1234;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4000], bus.mem[0x4001], cpu.wz, cpu.tstates),
        (0x34, 0x12, 0x4001, 20)
    );
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0x2A, 0x00, 0x40]);
    bus.mem[0x4000] = 0x34;
    bus.mem[0x4001] = 0x12;
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.iy, cpu.wz, cpu.tstates), (0x1234, 0x4001, 20));
}

#[test]
fn indexed_inc_dec_16bit_ld_sp_and_prefix_ignored_forms() {
    // INC IX (DD 23): 10 T, флаги не меняются, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x23]);
    let mut cpu = Cpu::new();
    cpu.ix = 0xFFFF;
    cpu.f = 0x85;
    cpu.wz = 0x1234;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.f, cpu.wz, cpu.pc, cpu.tstates, cpu.r, cpu.q),
        (0x0000, 0x85, 0x1234, 2, 10, 2, false)
    );
    // DEC IX (DD 2B): 10 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x2B]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x0000;
    cpu.f = 0x85;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.f, cpu.tstates, cpu.r), (0xFFFF, 0x85, 10, 2));
    // INC/DEC IY (FD 23 / FD 2B)
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0x23, 0xFD, 0x2B]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x7FFF;
    cpu.step(&mut bus);
    assert_eq!((cpu.iy, cpu.tstates), (0x8000, 10));
    cpu.step(&mut bus);
    assert_eq!((cpu.iy, cpu.tstates), (0x7FFF, 20));
    // LD SP,IX (DD F9): 10 T, флаги не меняются, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xF9]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x4321;
    cpu.f = 0x81;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.sp, cpu.f, cpu.tstates, cpu.r, cpu.q),
        (0x4321, 0x81, 10, 2, false)
    );
    // LD SP,IY (FD F9)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0xF9]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x8765;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates, cpu.r), (0x8765, 10, 2));
    // ADD IX,IX (DD 29) / ADD IY,IY (FD 29): 15 T, тот же регистр
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x29]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x0101;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.f, cpu.wz, cpu.tstates, cpu.q),
        (0x0202, 0, 0x0102, 15, true)
    );
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0x29]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x8001;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.iy, cpu.f, cpu.wz, cpu.tstates, cpu.q),
        (0x0002, FLAG_C, 0x8002, 15, true)
    );
    // ADD IX,SP (DD 39): IX=0x1234 + SP=0x0001
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x39]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.sp = 1;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.wz, cpu.tstates), (0x1235, 0x1235, 15));
    // DD 00 = NOP: 8 T, R+2, флаги не меняются, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x00]);
    let mut cpu = Cpu::new();
    cpu.f = 0xA5;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.f, cpu.tstates, cpu.r, cpu.q),
        (2, 0xA5, 8, 2, false)
    );
    // DD 3E 05 = LD A,5: 11 T, R+2, флаги не меняются, q=false
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x3E, 0x05]);
    let mut cpu = Cpu::new();
    cpu.a = 0xAA;
    cpu.f = 0x55;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.pc, cpu.tstates, cpu.r, cpu.q),
        (0x05, 0x55, 3, 11, 2, false)
    );
    // FD 3E 06 = LD A,6: 11 T
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x3E, 0x06]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.r), (0x06, 11, 2));
}

#[test]
fn base_inc_dec_rr_and_add_hl_ss() {
    // INC BC (0x03): 6 T, wrap 0xFFFF -> 0, flags/WZ unchanged, q=false
    let mut bus = TestBus::new();
    bus.mem[0] = 0x03;
    let mut cpu = Cpu::new();
    cpu.b = 0xFF;
    cpu.c = 0xFF;
    cpu.f = 0x81;
    cpu.wz = 0x1234;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.f, cpu.wz, cpu.tstates, cpu.q),
        (0, 0, 0x81, 0x1234, 6, false)
    );
    // DEC BC (0x0B): 0 -> 0xFFFF
    let mut bus = TestBus::new();
    bus.mem[0] = 0x0B;
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.c, cpu.tstates), (0xFF, 0xFF, 6));
    // INC DE / DEC DE / INC HL / DEC HL / INC SP / DEC SP
    let mut bus = TestBus::new();
    bus.mem[..8].copy_from_slice(&[0x13, 0x1B, 0x23, 0x2B, 0x33, 0x3B, 0x00, 0x00]);
    let mut cpu = Cpu::new();
    cpu.d = 1;
    cpu.e = 1;
    cpu.h = 2;
    cpu.l = 2;
    cpu.sp = 0x1000;
    for _ in 0..6 {
        cpu.step(&mut bus);
    }
    assert_eq!(
        (cpu.d, cpu.e, cpu.h, cpu.l, cpu.sp, cpu.tstates),
        (1, 1, 2, 2, 0x1000, 36)
    );
    // ADD HL,BC (0x09): 11 T, S/Z/PV сохраняются, H/C/N/X/Y по правилам ADD HL,ss, WZ=old HL+1
    let mut bus = TestBus::new();
    bus.mem[0] = 0x09;
    let mut cpu = Cpu::new();
    cpu.h = 0x0F;
    cpu.l = 0xFF;
    cpu.b = 0;
    cpu.c = 1;
    cpu.f = FLAG_S | FLAG_Z | FLAG_PV | FLAG_N | FLAG_X | FLAG_Y;
    cpu.step(&mut bus);
    // 0x0FFF + 1 = 0x1000: H=1, C=0, S/Z/PV сохранены, N=0, X/Y из hi=0x10 -> 0
    assert_eq!(
        (cpu.h, cpu.l, cpu.f, cpu.wz, cpu.tstates, cpu.q),
        (
            0x10,
            0x00,
            FLAG_S | FLAG_Z | FLAG_PV | FLAG_H,
            0x1000,
            11,
            true
        )
    );
    // ADD HL,HL (0x29): 0x8001 + 0x8001 = 0x0002, C=1, hi=0 -> X/Y=0
    let mut bus = TestBus::new();
    bus.mem[0] = 0x29;
    let mut cpu = Cpu::new();
    cpu.h = 0x80;
    cpu.l = 0x01;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.f, cpu.wz, cpu.tstates),
        (0x00, 0x02, FLAG_C, 0x8002, 11)
    );
    // ADD HL,DE (0x19) / ADD HL,SP (0x39)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x19, 0x39]);
    let mut cpu = Cpu::new();
    cpu.d = 0x12;
    cpu.e = 0x34;
    cpu.sp = 0x0001;
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.l, cpu.wz), (0x12, 0x34, 0x0001));
    cpu.step(&mut bus);
    assert_eq!((cpu.h, cpu.l, cpu.wz), (0x12, 0x35, 0x1235));
}

#[test]
fn indexed_half_registers_all_forms() {
    // LD IXH,n / LD IXL,n: 11 T, меняется только нужный байт
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x26, 0x56]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.h = 0xAA;
    cpu.l = 0xBB;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.h, cpu.l, cpu.tstates, cpu.r),
        (0x5634, 0xAA, 0xBB, 11, 2)
    );
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x2E, 0x78]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.h = 0xAA;
    cpu.l = 0xBB;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.h, cpu.l, cpu.tstates),
        (0x1278, 0xAA, 0xBB, 11)
    );

    // LD r,r' с полурегистрами: DD 44 = LD B,IXH; DD 4D = LD C,IXL;
    // DD 67 = LD IXH,A; DD 65 = LD IXH,IXL; DD 6C = LD IXL,IXH
    let mut bus = TestBus::new();
    bus.mem[..5].copy_from_slice(&[0xDD, 0x44, 0xDD, 0x4D, 0x00]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.a = 0x77;
    cpu.h = 0xAA;
    cpu.l = 0xBB;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.ix, cpu.tstates, cpu.r, cpu.q),
        (0x12, 0x1234, 8, 2, false)
    );
    cpu.step(&mut bus);
    assert_eq!((cpu.c, cpu.ix, cpu.tstates), (0x34, 0x1234, 16));
    assert_eq!((cpu.h, cpu.l), (0xAA, 0xBB));

    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x67]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.a = 0x77;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.a, cpu.tstates), (0x7734, 0x77, 8));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x6C]); // LD IXL,IXH
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.tstates), (0x1212, 8));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x65]); // LD IXH,IXL
    let mut cpu = Cpu::new();
    cpu.ix = 0x1234;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.tstates), (0x3434, 8));
    // FD 44 = LD B,IYH; FD 45 = LD B,IYL
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0x45]);
    let mut cpu = Cpu::new();
    cpu.iy = 0xABCD;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.iy, cpu.tstates), (0xCD, 0xABCD, 8));

    // INC/DEC IXH/IXL: DD 24/25/2C/2D, 8 T, флаги как у INC/DEC, C сохраняется, q=true
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x24]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x12FF;
    cpu.f = FLAG_C;
    cpu.h = 0x55;
    cpu.l = 0x66;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.f, cpu.tstates, cpu.q),
        (0x13FF, FLAG_C, 8, true)
    );
    assert_eq!((cpu.h, cpu.l), (0x55, 0x66));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x25]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x13FF;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.f, cpu.tstates, cpu.q),
        (0x12FF, FLAG_C | FLAG_N, 8, true)
    );
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x2C]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1250;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.ix, cpu.f, cpu.tstates), (0x1251, FLAG_C, 8));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x2D]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x1250;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.ix, cpu.f, cpu.tstates),
        (0x124F, FLAG_C | FLAG_X | FLAG_N | FLAG_H, 8)
    );
    // FD 2C/2D — IYL
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0x2C]);
    let mut cpu = Cpu::new();
    cpu.iy = 0xABFF;
    cpu.step(&mut bus);
    assert_eq!((cpu.iy, cpu.tstates), (0xAB00, 8));

    // ALU A,IXH/IXL/IYH/IYL: 8 T, флаги и q=true
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x95]); // SUB A,IXL
    let mut cpu = Cpu::new();
    cpu.a = 0x10;
    cpu.ix = 0x0001;
    cpu.f = FLAG_C;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.tstates, cpu.q),
        (0x0F, FLAG_X | FLAG_H | FLAG_N, 8, true)
    );
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xFD, 0x84]); // ADD A,IYH
    let mut cpu = Cpu::new();
    cpu.a = 0x10;
    cpu.iy = 0x0100;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (0x11, 0, 8, true));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xBC]); // CP A,IXH
    let mut cpu = Cpu::new();
    cpu.a = 0x80;
    cpu.ix = 0x8000;
    cpu.f = 0;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.tstates, cpu.q),
        (0x80, FLAG_Z | FLAG_N, 8, true)
    );
}

#[test]
fn indexed_memory_load_forms_and_hl_normal_behavior() {
    // LD r,(IX+d): 19 T, WZ=адрес, H/L — обычные
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x46, 0x02]);
    bus.mem[0x4002] = 0x5A;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.h = 0x11;
    cpu.l = 0x22;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.ix, cpu.wz, cpu.tstates, cpu.r, cpu.q),
        (0x5A, 0x4000, 0x4002, 19, 2, false)
    );
    assert_eq!((cpu.h, cpu.l), (0x11, 0x22));
    // d читается на t=8 (3 T), internal(5), затем чтение (IX+d) на t=16
    assert_eq!(
        (
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[2].value,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr,
            bus.log[3].value
        ),
        (8, Kind::Read, 0x0002, 0x02, 16, Kind::Read, 0x4002, 0x5A)
    );
    // LD L,(IX+1): DD 6E 01 -> L, обычный L
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x6E, 0x01]);
    bus.mem[0x4001] = 0x77;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.h = 0x11;
    cpu.l = 0x22;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.h, cpu.l, cpu.ix, cpu.wz, cpu.tstates),
        (0x11, 0x77, 0x4000, 0x4001, 19)
    );
    // FD 46 FE: LD B,(IY-2)
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x46, 0xFE]);
    bus.mem[0x3FFE] = 0x9A;
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.wz, cpu.tstates), (0x9A, 0x3FFE, 19));

    // LD (IX+d),r: 19 T, WZ=адрес; H/L — обычные H/L
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x70, 0x02]);
    bus.mem[0x4002] = 0;
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.b = 0xAB;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4002], cpu.wz, cpu.tstates, cpu.r),
        (0xAB, 0x4002, 19, 2)
    );
    // d на t=8, internal(5), запись (IX+d) на t=16
    assert_eq!(
        (
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr,
            bus.log[3].value
        ),
        (8, Kind::Read, 0x0002, 16, Kind::Write, 0x4002, 0xAB)
    );
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x74, 0x02]);
    let mut cpu = Cpu::new();
    cpu.ix = 0xABCD;
    cpu.h = 0x12;
    cpu.l = 0x34;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0xABCF], cpu.ix, cpu.wz, cpu.tstates),
        (0x12, 0xABCD, 0xABCF, 19)
    );
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x75, 0x02]);
    let mut cpu = Cpu::new();
    cpu.ix = 0xABCD;
    cpu.h = 0x12;
    cpu.l = 0x34;
    cpu.step(&mut bus);
    assert_eq!(bus.mem[0xABCF], 0x34);
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x77, 0xFE]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.a = 0xEE;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x3FFE], cpu.wz, cpu.tstates), (0xEE, 0x3FFE, 19));

    // LD (IX+d),n (DD 36 d n): 19 T, d на t=8, n на t=11, internal(2), запись на t=16
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0x36, 0x02, 0x5A]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x4000;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x4002], cpu.wz, cpu.pc, cpu.tstates, cpu.r, cpu.q),
        (0x5A, 0x4002, 4, 19, 2, false)
    );
    assert_eq!((bus.log[0].t, bus.log[0].kind), (0, Kind::Fetch));
    assert_eq!((bus.log[1].t, bus.log[1].kind), (4, Kind::Fetch));
    assert_eq!(
        (bus.log[2].t, bus.log[2].kind, bus.log[2].addr),
        (8, Kind::Read, 2)
    );
    assert_eq!(
        (bus.log[3].t, bus.log[3].kind, bus.log[3].addr),
        (11, Kind::Read, 3)
    );
    assert_eq!(
        (bus.log[4].t, bus.log[4].kind, bus.log[4].addr),
        (16, Kind::Write, 0x4002)
    );
    // FD 36 FE 77: отрицательное смещение
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xFD, 0x36, 0xFE, 0x77]);
    let mut cpu = Cpu::new();
    cpu.iy = 0x4000;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x3FFE], cpu.wz, cpu.tstates), (0x77, 0x3FFE, 19));
}

#[test]
fn indexed_alu_and_inc_dec_memory_forms() {
    // ALU A,(IX+2): 19 T, WZ=0x4002, q=true; A=0x7F, operand=0x01, F=0
    let cases: &[(u8, u8, u8)] = &[
        (0, 0x80, 0x94), // ADD: S|H|PV
        (1, 0x80, 0x94), // ADC (C=0)
        (2, 0x7E, 0x2A), // SUB: Y|X|N
        (3, 0x7E, 0x2A), // SBC (C=0)
        (4, 0x01, 0x10), // AND: H
        (5, 0x7E, 0x2C), // XOR: Y|X|PV
        (6, 0x7F, 0x28), // OR: Y|X
        (7, 0x7F, 0x02), // CP: N (X/Y из операнда 0x01)
    ];
    for &(alu_op, exp_a, exp_f) in cases {
        let sub = 0x80 | (alu_op << 3) | 6;
        let mut bus = TestBus::new();
        bus.mem[..3].copy_from_slice(&[0xDD, sub, 0x02]);
        bus.mem[0x4002] = 0x01;
        let mut cpu = Cpu::new();
        cpu.a = 0x7F;
        cpu.ix = 0x4000;
        cpu.f = 0;
        cpu.q = true;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.a, cpu.f, cpu.tstates, cpu.q, cpu.wz, cpu.r),
            (exp_a, exp_f, 19, true, 0x4002, 2),
            "alu {alu_op}"
        );
        // d на t=8, internal(5), чтение (IX+d) на t=16
        assert_eq!(
            (
                bus.log[2].t,
                bus.log[2].kind,
                bus.log[2].addr,
                bus.log[3].t,
                bus.log[3].kind,
                bus.log[3].addr,
                bus.log[3].value
            ),
            (8, Kind::Read, 0x0002, 16, Kind::Read, 0x4002, 0x01),
            "alu {alu_op}"
        );
    }
    // ADC/SBC используют старый C
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x8E, 0x02]); // ADC A,(IX+2)
    bus.mem[0x4002] = 0x00;
    let mut cpu = Cpu::new();
    cpu.a = 0x0F;
    cpu.ix = 0x4000;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0x10, FLAG_H, 19));
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x9E, 0x02]); // SBC A,(IX+2)
    bus.mem[0x4002] = 0x00;
    let mut cpu = Cpu::new();
    cpu.a = 0x00;
    cpu.ix = 0x4000;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates), (0xFF, 0xBB, 19));
    // INC/DEC (IX+d): 23 T, C сохраняется, q=true
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x34, 0x05]);
    bus.mem[0x5005] = 0x0F;
    let mut cpu = Cpu::new();
    cpu.ix = 0x5000;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x5005], cpu.f, cpu.tstates, cpu.q, cpu.wz),
        (0x10, FLAG_C | FLAG_H, 23, true, 0x5005)
    );
    // d на t=8, internal(5), чтение на t=16, internal(1), запись на t=20
    assert_eq!(
        (
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[2].addr,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[3].addr,
            bus.log[3].value,
            bus.log[4].t,
            bus.log[4].kind,
            bus.log[4].addr,
            bus.log[4].value
        ),
        (
            8,
            Kind::Read,
            0x0002,
            16,
            Kind::Read,
            0x5005,
            0x0F,
            20,
            Kind::Write,
            0x5005,
            0x10
        )
    );
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFD, 0x35, 0x05]);
    bus.mem[0x5005] = 0x80;
    let mut cpu = Cpu::new();
    cpu.iy = 0x5000;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(
        (bus.mem[0x5005], cpu.f, cpu.tstates, cpu.q, cpu.wz),
        (0x7F, 0x3F, 23, true, 0x5005)
    );
    assert_eq!(
        (
            bus.log[2].t,
            bus.log[2].kind,
            bus.log[3].t,
            bus.log[3].kind,
            bus.log[4].t,
            bus.log[4].kind,
            bus.log[4].value
        ),
        (8, Kind::Read, 16, Kind::Read, 20, Kind::Write, 0x7F)
    );
}

#[test]
fn prefixed_control_flow_and_stack_ops() {
    // DD C3 JP nn: 14 T, R+2, WZ=nn, q=false
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xC3, 0x34, 0x12]);
    let mut cpu = Cpu::new();
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.wz, cpu.tstates, cpu.r, cpu.q),
        (0x1234, 0x1234, 14, 2, false)
    );
    // DD CA JP Z,nn: 14 T в обе ветки, WZ=nn
    for &(f, exp_pc) in &[(FLAG_Z, 0x1234u16), (0, 4u16)] {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCA, 0x34, 0x12]);
        let mut cpu = Cpu::new();
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.wz, cpu.tstates, cpu.r, cpu.q),
            (exp_pc, 0x1234, 14, 2, false),
            "f={f:#04x}"
        );
    }
    // DD CD CALL nn: 21 T, R+2, WZ=nn; возврат 0x0004 на стеке
    let mut bus = TestBus::new();
    bus.mem[..4].copy_from_slice(&[0xDD, 0xCD, 0x00, 0x20]);
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.wz, cpu.tstates, cpu.r, cpu.q),
        (0x2000, 0x3FFE, 0x2000, 21, 2, false)
    );
    assert_eq!((bus.mem[0x3FFF], bus.mem[0x3FFE]), (0x00, 0x04));
    // DD CC CALL Z,nn: взято 21 T / не взято 14 T
    for &(f, exp_pc, exp_sp, exp_t) in &[(FLAG_Z, 0x2000u16, 0x3FFEu16, 21u64), (0, 4, 0x4000, 14)]
    {
        let mut bus = TestBus::new();
        bus.mem[..4].copy_from_slice(&[0xDD, 0xCC, 0x00, 0x20]);
        let mut cpu = Cpu::new();
        cpu.sp = 0x4000;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.r, cpu.q),
            (exp_pc, exp_sp, exp_t, 2, false),
            "f={f:#04x}"
        );
    }
    // DD C9 RET: 14 T, WZ=pc, R+2
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xC9]);
    bus.mem[0x3FFE] = 0x78;
    bus.mem[0x3FFF] = 0x56;
    let mut cpu = Cpu::new();
    cpu.sp = 0x3FFE;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.wz, cpu.tstates, cpu.r, cpu.q),
        (0x5678, 0x4000, 0x5678, 14, 2, false)
    );
    // DD C0 RET NZ: не взято 9 T / взято 15 T
    for &(f, exp_pc, exp_sp, exp_t) in &[(0, 0x5678u16, 0x4000u16, 15u64), (FLAG_Z, 2, 0x3FFE, 9)] {
        let mut bus = TestBus::new();
        bus.mem[..2].copy_from_slice(&[0xDD, 0xC0]);
        bus.mem[0x3FFE] = 0x78;
        bus.mem[0x3FFF] = 0x56;
        let mut cpu = Cpu::new();
        cpu.sp = 0x3FFE;
        cpu.f = f;
        cpu.step(&mut bus);
        assert_eq!(
            (cpu.pc, cpu.sp, cpu.tstates, cpu.r),
            (exp_pc, exp_sp, exp_t, 2),
            "f={f:#04x}"
        );
    }
    // DD FF RST 38: 15 T, pushes 2 (pc после DD FF)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xFF]);
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.wz, bus.mem[0x3FFE], cpu.tstates, cpu.r),
        (0x0038, 0x3FFE, 0x0038, 0x02, 15, 2)
    );
    // DD C5 PUSH BC / DD D1 POP DE: 15 / 14 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xC5]);
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.b = 0x12;
    cpu.c = 0x34;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates, cpu.r), (0x3FFE, 15, 2));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xD1]);
    bus.mem[0x3FFE] = 0x34;
    bus.mem[0x3FFF] = 0x12;
    let mut cpu = Cpu::new();
    cpu.sp = 0x3FFE;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.d, cpu.e, cpu.sp, cpu.tstates),
        (0x12, 0x34, 0x4000, 14)
    );
    // DD F5 PUSH AF / DD F1 POP AF: 15 / 14 T, POP AF грузит все биты F и q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xF5]);
    let mut cpu = Cpu::new();
    cpu.sp = 0x4000;
    cpu.a = 0x42;
    cpu.f = 0xFF;
    cpu.step(&mut bus);
    assert_eq!((cpu.sp, cpu.tstates), (0x3FFE, 15));
    assert_eq!((bus.mem[0x3FFF], bus.mem[0x3FFE]), (0x42, 0xFF));
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xF1]);
    bus.mem[0x3FFE] = 0xAB;
    bus.mem[0x3FFF] = 0xCD;
    let mut cpu = Cpu::new();
    cpu.sp = 0x3FFE;
    cpu.ix = 0x1234;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.ix, cpu.sp, cpu.tstates, cpu.r, cpu.q),
        (0xCD, 0xAB, 0x1234, 0x4000, 14, 2, false)
    );
}

#[test]
fn prefixed_unaffected_instructions_keep_base_semantics() {
    // DD 08 EX AF,AF': 8 T, R+2, q=false
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x08]);
    let mut cpu = Cpu::new();
    cpu.a = 0x11;
    cpu.f = 0x22;
    cpu.a_alt = 0x33;
    cpu.f_alt = 0x44;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.a,
            cpu.f,
            cpu.a_alt,
            cpu.f_alt,
            cpu.tstates,
            cpu.r,
            cpu.q
        ),
        (0x33, 0x44, 0x11, 0x22, 8, 2, false)
    );
    // DD D9 EXX: меняет BC/DE/HL с альтернативными, не IX/IY; 8 T
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xD9]);
    let mut cpu = Cpu::new();
    cpu.ix = 0x9999;
    cpu.h = 0x55;
    cpu.l = 0x66;
    cpu.b_alt = 0x11;
    cpu.c_alt = 0x22;
    cpu.d_alt = 0x33;
    cpu.e_alt = 0x44;
    cpu.h_alt = 0x77;
    cpu.l_alt = 0x88;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l),
        (0x11, 0x22, 0x33, 0x44, 0x77, 0x88)
    );
    assert_eq!(
        (cpu.b_alt, cpu.c_alt, cpu.h_alt, cpu.l_alt),
        (0, 0, 0x55, 0x66)
    );
    assert_eq!((cpu.ix, cpu.tstates, cpu.r, cpu.q), (0x9999, 8, 2, false));
    // DD 0A LD A,(BC): 11 T, WZ=BC+1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x0A]);
    bus.mem[0x4000] = 0x77;
    let mut cpu = Cpu::new();
    cpu.b = 0x40;
    cpu.c = 0x00;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.wz, cpu.tstates, cpu.r), (0x77, 0x4001, 11, 2));
    // DD 02 LD (BC),A: 11 T, WZ=(A<<8)|((BC+1)&0xFF)
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x02]);
    let mut cpu = Cpu::new();
    cpu.b = 0x40;
    cpu.c = 0x00;
    cpu.a = 0x77;
    cpu.step(&mut bus);
    assert_eq!((bus.mem[0x4000], cpu.wz, cpu.tstates), (0x77, 0x7701, 11));
    // DD 07 RLCA: 8 T, q=true, флаги как у RLCA
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x07]);
    let mut cpu = Cpu::new();
    cpu.a = 0x81;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (0x03, FLAG_C, 8, true));
    // DD 2F CPL: 8 T, q=true
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x2F]);
    let mut cpu = Cpu::new();
    cpu.a = 0x0F;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.f, cpu.tstates, cpu.q),
        (0xF0, FLAG_H | FLAG_N | FLAG_Y, 8, true)
    );
    // DD 27 DAA: 8 T, q=true
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x27]);
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (0x12, FLAG_PV, 8, true));
    // DD C6 05 ADD A,5: 11 T, q=true
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0xC6, 0x05]);
    let mut cpu = Cpu::new();
    cpu.a = 0x10;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.f, cpu.tstates, cpu.q), (0x15, 0, 11, true));
    // DD 04 INC B: 8 T, q=true, C сохраняется
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x04]);
    let mut cpu = Cpu::new();
    cpu.b = 0x7F;
    cpu.f = FLAG_C;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.b, cpu.f, cpu.tstates, cpu.q),
        (0x80, FLAG_C | 0x94, 8, true)
    );
    // DD 18 JR e: 16 T (12+4), PC относительный, WZ=новый PC
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0x18, 0x10]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.wz, cpu.tstates, cpu.r, cpu.q),
        (0x0013, 0x0013, 16, 2, false)
    );
    // DD D3 00 OUT (n),A / DD DB 00 IN A,(n): 15 T
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0xD3, 0x00]);
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.step(&mut bus);
    assert_eq!((cpu.tstates, cpu.r, cpu.wz), (15, 2, 0x1201));
    assert_eq!(
        (bus.log[3].kind, bus.log[3].addr, bus.log[3].value),
        (Kind::Out, 0x1200, 0x12)
    );
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0xDB]);
    bus.io_in[0x1200] = 0x5A;
    let mut cpu = Cpu::new();
    cpu.a = 0x12;
    cpu.step(&mut bus);
    assert_eq!((cpu.a, cpu.tstates, cpu.wz), (0x5A, 15, 0x1201));
}

#[test]
fn prefixed_scf_ccf_keep_q_semantics() {
    // DD 37 SCF при q=true, A=0 -> X/Y из A (0), F=0x01, 8 T, q=true, R+2
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x37]);
    let mut cpu = Cpu::new();
    cpu.f = 0x28;
    cpu.a = 0;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q, cpu.r), (0x01, 8, true, 2));
    // DD 37 SCF при q=false: X/Y из F|A (0x28) -> F=0x29
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x37]);
    let mut cpu = Cpu::new();
    cpu.f = 0x28;
    cpu.a = 0;
    cpu.q = false;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q), (0x29, 8, true));
    // DD 3F CCF при q=false, F=0x28, A=0 -> old C=0, X/Y=F|A=0x28 -> F=0x29
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x3F]);
    let mut cpu = Cpu::new();
    cpu.f = 0x28;
    cpu.a = 0;
    cpu.q = false;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q, cpu.r), (0x29, 8, true, 2));
    // DD 3F CCF при q=true, F=0x01, A=0: old C=1 -> H=1, C=0, X/Y=0 -> F=0x10
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x3F]);
    let mut cpu = Cpu::new();
    cpu.f = 0x01;
    cpu.a = 0;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q), (0x10, 8, true));
    // DD 3F CCF при q=true, F=0x28, A=0x08: X/Y из A -> 0x08; old C=0 -> C=1
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xDD, 0x3F]);
    let mut cpu = Cpu::new();
    cpu.f = 0x28;
    cpu.a = 0x08;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q), (0x09, 8, true));
    // Цепочка DD FD 37 сохраняет prev_q через оба префикса: 12 T, R+3
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xDD, 0xFD, 0x37]);
    let mut cpu = Cpu::new();
    cpu.f = 0x28;
    cpu.a = 0;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.tstates, cpu.q, cpu.r), (0x01, 12, true, 3));
}

#[test]
fn im1_interrupt_sequence_timing_and_stack() {
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 100));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 1;
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2, cpu.r),
        (0x0038, 0xFEFE, 13, false, false, 1)
    );
    assert_eq!((bus.mem[0xFEFF], bus.mem[0xFEFE]), (0x12, 0x34));
    assert_eq!(bus.int_polls, vec![0]);
    assert_eq!(
        bus.log,
        vec![
            Access {
                t: 0,
                kind: Kind::IntAck,
                addr: 0,
                value: 0xFF,
                wait: 0
            },
            Access {
                t: 7,
                kind: Kind::Write,
                addr: 0xFEFF,
                value: 0x12,
                wait: 0
            },
            Access {
                t: 10,
                kind: Kind::Write,
                addr: 0xFEFE,
                value: 0x34,
                wait: 0
            },
        ]
    );
    // следующий step исполняет NOP по 0x0038 (INT уже выключен, /INT всё ещё активен)
    bus.mem[0x0038] = 0x00;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.r, bus.int_polls.len()),
        (0x0039, 17, 2, 1)
    );
}

#[test]
fn im2_vector_and_im0() {
    let mut bus = TestBus::new();
    bus.mem[0x10FF] = 0x00;
    bus.mem[0x1100] = 0x80;
    bus.int_windows.push((0, 1));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 2;
    cpu.i = 0x10;
    cpu.iff1 = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2, cpu.r),
        (0x8000, 0xFEFE, 19, false, false, 1)
    );
    assert_eq!(
        bus.log
            .iter()
            .map(|a| (a.t, a.kind, a.addr, a.value))
            .collect::<Vec<_>>(),
        vec![
            (0, Kind::IntAck, 0, 0xFF),
            (7, Kind::Write, 0xFEFF, 0x12),
            (10, Kind::Write, 0xFEFE, 0x34),
            (13, Kind::Read, 0x10FF, 0x00),
            (16, Kind::Read, 0x1100, 0x80),
        ]
    );
    // IM 0: байт шины 0xFF -> RST 38 (13 T)
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 1));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 0;
    cpu.iff1 = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0038, 0xFEFE, 13));
    // IM 0 с байтом 0x00: только ack (7 T), PC и SP не меняются
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 1));
    bus.int_ack_byte = 0x00;
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 0;
    cpu.iff1 = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2),
        (0x1234, 0xFF00, 7, false, false)
    );
}

#[test]
fn im2_sp_overlaps_vector_table() {
    // I=0x10, ack=0xFF -> адрес вектора 0x10FF. SP=0x1101: push пишет 0x12
    // в 0x1100 и 0x34 в 0x10FF; чтения вектора возвращают записанные байты
    // (lo=0x34 из 0x10FF, hi=0x12 из 0x1100) -> PC=0x1234, итого 19 T.
    let mut bus = TestBus::new();
    bus.int_ack_byte = 0xFF;
    bus.int_windows.push((0, 1));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0x1101;
    cpu.im = 2;
    cpu.i = 0x10;
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.sp,
            cpu.tstates,
            cpu.iff1,
            cpu.iff2,
            cpu.r,
            cpu.q
        ),
        (0x1234, 0x10FF, 19, false, false, 1, false)
    );
    assert_eq!((bus.mem[0x10FF], bus.mem[0x1100]), (0x34, 0x12));
    let log: Vec<(u64, Kind, u16, u8)> = bus
        .log
        .iter()
        .map(|a| (a.t, a.kind, a.addr, a.value))
        .collect();
    assert_eq!(
        log,
        vec![
            (0, Kind::IntAck, 0, 0xFF),
            (7, Kind::Write, 0x1100, 0x12),
            (10, Kind::Write, 0x10FF, 0x34),
            (13, Kind::Read, 0x10FF, 0x34),
            (16, Kind::Read, 0x1100, 0x12),
        ]
    );
}

#[test]
fn ei_delay_and_di() {
    // EI; NOP; NOP при активном /INT: INT принимается только после NOP
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFB, 0x00, 0x00]);
    bus.int_windows.push((0, 1000));
    let mut cpu = Cpu::new();
    cpu.im = 1;
    cpu.sp = 0x8000;
    cpu.step(&mut bus); // EI
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.iff1, cpu.iff2, cpu.ei_delay),
        (1, 4, true, true, true)
    );
    cpu.step(&mut bus); // NOP, INT подавлен задержкой EI
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.ei_delay, bus.int_polls.len()),
        (2, 8, false, 0)
    );
    cpu.step(&mut bus); // INT: ack на t=8 (7), push на t=15 и t=18 -> всего 21 T
    assert_eq!((cpu.pc, cpu.tstates, cpu.iff1), (0x0038, 21, false));
    assert_eq!(
        (bus.mem[0x7FFF], bus.mem[0x7FFE], bus.int_polls),
        (0x00, 0x02, vec![8])
    );
    // DI при IFF1=1: опрос на t=0 (INT ещё не активен), DI исполняется и запрещает INT навсегда
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0xF3, 0x00]);
    bus.int_windows.push((5, 1000));
    let mut cpu = Cpu::new();
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.im = 1;
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.iff1,
            cpu.iff2,
            bus.int_polls.clone()
        ),
        (1, 4, false, false, vec![0])
    );
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.tstates, bus.int_polls.clone()),
        (2, 8, vec![0])
    );
}

#[test]
fn halt_idle_cycles_and_interrupt() {
    // HALT (0x76) при IFF1=0: PC уже указывает на следующую инструкцию; idle M1 по 4 T с тем же PC и R++
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x76, 0x3E]);
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.halted, cpu.tstates, cpu.r), (1, true, 4, 1));
    cpu.step(&mut bus);
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.halted, cpu.tstates, cpu.r), (1, true, 12, 3));
    assert_eq!(
        (bus.log[1].t, bus.log[1].addr, bus.log[1].kind),
        (4, 1, Kind::Fetch)
    );
    assert_eq!(bus.log.len(), 3);
    // HALT с INT в окне [8, 16): INT принимается на границе t=8, возврат на адрес после HALT
    let mut bus = TestBus::new();
    bus.mem[0] = 0x76;
    bus.int_windows.push((8, 16));
    let mut cpu = Cpu::new();
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.im = 1;
    cpu.sp = 0x9000;
    cpu.step(&mut bus); // poll t=0 (нет), HALT
    assert_eq!(
        (cpu.halted, cpu.tstates, bus.int_polls.clone()),
        (true, 4, vec![0])
    );
    cpu.step(&mut bus); // poll t=4 (нет), idle M1 -> tstates=8
    assert_eq!((cpu.halted, cpu.tstates, cpu.r), (true, 8, 2));
    cpu.step(&mut bus); // poll t=8 (да) -> IM1, возврат 0x0001
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, bus.int_polls.clone()),
        (0x0038, false, 21, vec![0, 4, 8])
    );
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x00, 0x01));
}

#[test]
fn ei_halt_accepts_interrupt_without_extra_idle() {
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x76, 0x00]);
    bus.int_windows.push((0, 1000));
    let mut cpu = Cpu::new();
    cpu.sp = 0x9000;
    cpu.im = 1;
    cpu.ei_delay = true;
    cpu.iff1 = true;
    cpu.iff2 = true; // как после EI
    cpu.step(&mut bus); // задержка EI подавляет INT; HALT исполняется, PC=1
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, bus.int_polls.len()),
        (1, true, 4, 0)
    );
    cpu.step(&mut bus); // INT сразу после HALT, без idle-цикла: 4 + 13 = 17 T, возврат 0x0001
    assert_eq!((cpu.pc, cpu.halted, cpu.tstates), (0x0038, false, 17));
    assert_eq!(
        (bus.mem[0x8FFF], bus.mem[0x8FFE], bus.int_polls.clone()),
        (0x00, 0x01, vec![4])
    );
}

#[test]
fn nmi_and_retn_restore_iff() {
    let mut bus = TestBus::new();
    bus.mem[0x0066] = 0xED;
    bus.mem[0x0067] = 0x45; // RETN
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.iff1 = true;
    cpu.iff2 = false;
    cpu.r = 5;
    cpu.request_nmi();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2, cpu.r),
        (0x0066, 0xFEFE, 11, false, true, 6)
    );
    assert_eq!((bus.mem[0xFEFF], bus.mem[0xFEFE]), (0x12, 0x34));
    let nmi_log: Vec<(u64, Kind, u16, u8)> = bus
        .log
        .iter()
        .map(|a| (a.t, a.kind, a.addr, a.value))
        .collect();
    assert_eq!(
        nmi_log,
        vec![
            (0, Kind::Fetch, 0x1234, 0x00),
            (5, Kind::Write, 0xFEFF, 0x12),
            (8, Kind::Write, 0xFEFE, 0x34),
        ]
    );
    cpu.step(&mut bus); // RETN: возврат 0x1234, IFF1=IFF2=true, 14 T
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2),
        (0x1234, 0xFF00, 25, true, true)
    );
    // NMI из HALT выходит из HALT
    let mut bus = TestBus::new();
    bus.mem[0] = 0x76;
    let mut cpu = Cpu::new();
    cpu.sp = 0x9000;
    cpu.step(&mut bus); // HALT -> halted, pc=1, tstates=4
    cpu.request_nmi();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, cpu.iff2),
        (0x0066, false, 15, false)
    );
}

#[test]
fn int_ignored_when_iff1_false() {
    // IFF1=false: INT не опрашивается и не принимается, инструкция исполняется
    let mut bus = TestBus::new();
    bus.mem[0] = 0x3C;
    bus.int_windows.push((0, 100)); // INC A
    let mut cpu = Cpu::new();
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.a, cpu.pc, cpu.tstates, cpu.iff1, cpu.iff2),
        (1, 1, 4, false, false)
    );
    assert!(bus.int_polls.is_empty());
    assert_eq!(bus.log.len(), 1);
    // IFF2=true сам по себе не открывает маскируемые прерывания
    let mut bus = TestBus::new();
    bus.mem[0] = 0x00;
    bus.int_windows.push((0, 100));
    let mut cpu = Cpu::new();
    cpu.iff2 = true;
    cpu.im = 1;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.tstates), (1, 4));
    assert!(bus.int_polls.is_empty());
}

#[test]
fn ei_then_di_never_accepts_interrupt() {
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFB, 0xF3, 0x00]);
    bus.int_windows.push((0, 1000));
    let mut cpu = Cpu::new();
    cpu.im = 1;
    cpu.step(&mut bus); // EI
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.iff1, cpu.iff2, cpu.ei_delay),
        (1, 4, true, true, true)
    );
    cpu.step(&mut bus); // DI: задержка EI подавляет опрос, DI сбрасывает IFF1/IFF2
    assert_eq!(
        (
            cpu.pc,
            cpu.tstates,
            cpu.iff1,
            cpu.iff2,
            cpu.ei_delay,
            bus.int_polls.len()
        ),
        (2, 8, false, false, false, 0)
    );
    cpu.step(&mut bus); // NOP: IFF1=false, опросов больше нет
    assert_eq!((cpu.pc, cpu.tstates, bus.int_polls.len()), (3, 12, 0));
    assert!(bus.log.iter().all(|a| a.kind != Kind::IntAck));
}

#[test]
fn halt_idle_waits_on_bus() {
    let mut bus = TestBus::new();
    bus.mem[..2].copy_from_slice(&[0x76, 0x3E]);
    bus.wait = 2;
    let mut cpu = Cpu::new();
    cpu.step(&mut bus); // HALT: fetch 4+2
    assert_eq!((cpu.pc, cpu.halted, cpu.tstates, cpu.r), (1, true, 6, 1));
    bus.log.clear();
    cpu.q = true;
    cpu.step(&mut bus); // idle M1: 4+2, PC не меняется, R++, q=false
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, cpu.r, cpu.q),
        (1, true, 12, 2, false)
    );
    assert_eq!(
        bus.log,
        vec![Access {
            t: 6,
            kind: Kind::Fetch,
            addr: 1,
            value: 0x3E,
            wait: 2
        }]
    );
    cpu.step(&mut bus);
    assert_eq!((cpu.tstates, cpu.r, bus.log.len()), (18, 3, 2));
    assert_eq!((bus.log[1].t, bus.log[1].addr, bus.log[1].wait), (12, 1, 2));
}

#[test]
fn int_wait_on_ack_and_stack_writes() {
    let mut bus = TestBus::new();
    bus.wait = 2;
    bus.int_windows.push((0, 100));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 1;
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.step(&mut bus);
    // ack: 7+2=9 T; запись hi на t=9 (3+2=5 T); запись lo на t=14 (3+2=5 T) -> итого 19 T
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2, cpu.r),
        (0x0038, 0xFEFE, 19, false, false, 1)
    );
    assert_eq!((bus.mem[0xFEFF], bus.mem[0xFEFE]), (0x12, 0x34));
    assert_eq!(
        (bus.log[0].t, bus.log[0].kind, bus.log[0].wait),
        (0, Kind::IntAck, 2)
    );
    assert_eq!(
        (bus.log[1].t, bus.log[1].addr, bus.log[1].wait),
        (9, 0xFEFF, 2)
    );
    assert_eq!(
        (bus.log[2].t, bus.log[2].addr, bus.log[2].wait),
        (14, 0xFEFE, 2)
    );
}

#[test]
fn int_and_nmi_clear_q() {
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 100));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 1;
    cpu.iff1 = true;
    cpu.q = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.q), (0x0038, false));
    // SCF сразу после INT видит q=false: X/Y из F|A (F=0x28, A=0 -> 0x28), C=1
    bus.mem[0x0038] = 0x37;
    cpu.f = 0x28;
    cpu.a = 0;
    cpu.step(&mut bus);
    assert_eq!((cpu.f, cpu.q), (0x29, true));
    let mut bus = TestBus::new();
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.q = true;
    cpu.request_nmi();
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.q), (0x0066, false));
}

#[test]
fn int_accepted_in_halt_after_iff1_set() {
    // HALT при IFF1=0: idle-циклы идут, опросов нет; когда IFF1 становится 1, INT принимается
    let mut bus = TestBus::new();
    bus.mem[0] = 0x76;
    bus.int_windows.push((0, 1000));
    let mut cpu = Cpu::new();
    cpu.sp = 0x9000;
    cpu.im = 1;
    cpu.step(&mut bus); // HALT без опроса
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, bus.int_polls.len()),
        (1, true, 4, 0)
    );
    cpu.step(&mut bus); // idle M1, опроса нет
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, cpu.r, bus.int_polls.len()),
        (1, true, 8, 2, 0)
    );
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.step(&mut bus); // граница t=8: INT принят, возврат на 0x0001
    assert_eq!(
        (
            cpu.pc,
            cpu.halted,
            cpu.tstates,
            cpu.iff1,
            cpu.iff2,
            bus.int_polls.clone()
        ),
        (0x0038, false, 21, false, false, vec![8])
    );
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x00, 0x01));
    // EI; HALT при активном /INT: задержка EI подавляет опрос на границе HALT,
    // затем INT принимается без лишнего idle-цикла, возврат 0x0002
    let mut bus = TestBus::new();
    bus.mem[..3].copy_from_slice(&[0xFB, 0x76, 0x00]);
    bus.int_windows.push((0, 1000));
    let mut cpu = Cpu::new();
    cpu.sp = 0x9000;
    cpu.im = 1;
    cpu.step(&mut bus); // EI
    assert_eq!(
        (cpu.pc, cpu.tstates, cpu.ei_delay, bus.int_polls.len()),
        (1, 4, true, 0)
    );
    cpu.step(&mut bus); // HALT: опрос подавлен, HALT исполняется
    assert_eq!(
        (
            cpu.pc,
            cpu.halted,
            cpu.tstates,
            cpu.ei_delay,
            bus.int_polls.len()
        ),
        (2, true, 8, false, 0)
    );
    cpu.step(&mut bus); // INT на границе t=8, без idle-цикла
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, bus.int_polls.clone()),
        (0x0038, false, 21, vec![8])
    );
    assert_eq!((bus.mem[0x8FFF], bus.mem[0x8FFE]), (0x00, 0x02));
}

#[test]
fn im3_behaves_like_im0() {
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 1));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 3;
    cpu.iff1 = true;
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.sp, cpu.tstates), (0x0038, 0xFEFE, 13));
    assert_eq!((bus.mem[0xFEFF], bus.mem[0xFEFE]), (0x12, 0x34));
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 1));
    bus.int_ack_byte = 0x00;
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 3;
    cpu.iff1 = true;
    cpu.step(&mut bus);
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.iff1, cpu.iff2),
        (0x1234, 0xFF00, 7, false, false)
    );
}

#[test]
fn nmi_priority_over_int_and_keeps_ei_delay() {
    let mut bus = TestBus::new();
    bus.int_windows.push((0, 100));
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.im = 1;
    cpu.iff1 = true;
    cpu.iff2 = true;
    cpu.ei_delay = true;
    cpu.request_nmi();
    cpu.step(&mut bus);
    assert_eq!(
        (
            cpu.pc,
            cpu.sp,
            cpu.tstates,
            cpu.iff1,
            cpu.iff2,
            cpu.ei_delay,
            cpu.nmi_pending,
            bus.int_polls.len()
        ),
        (0x0066, 0xFEFE, 11, false, true, true, false, 0)
    );
    assert_eq!((bus.mem[0xFEFF], bus.mem[0xFEFE]), (0x12, 0x34));
    assert_eq!(
        bus.log
            .iter()
            .map(|a| (a.t, a.kind, a.addr, a.value))
            .collect::<Vec<_>>(),
        vec![
            (0, Kind::Fetch, 0x1234, 0x00),
            (5, Kind::Write, 0xFEFF, 0x12),
            (8, Kind::Write, 0xFEFE, 0x34),
        ]
    );
}

#[test]
fn nmi_fetch_wait_extends_m_cycle() {
    let mut bus = TestBus::new();
    bus.wait = 2;
    let mut cpu = Cpu::new();
    cpu.pc = 0x1234;
    cpu.sp = 0xFF00;
    cpu.r = 0xFF;
    cpu.request_nmi();
    cpu.step(&mut bus);
    // Выборка M1: 4+2=6 T, internal(1) -> t=7; записи 3+2=5 T каждая -> 17 T.
    assert_eq!(
        (cpu.pc, cpu.sp, cpu.tstates, cpu.r),
        (0x0066, 0xFEFE, 17, 0x80)
    );
    let log: Vec<(u64, Kind, u16, u8, u32)> = bus
        .log
        .iter()
        .map(|a| (a.t, a.kind, a.addr, a.value, a.wait))
        .collect();
    assert_eq!(
        log,
        vec![
            (0, Kind::Fetch, 0x1234, 0x00, 2),
            (7, Kind::Write, 0xFEFF, 0x12, 2),
            (12, Kind::Write, 0xFEFE, 0x34, 2),
        ]
    );
}

#[test]
fn smoke_program_across_pages() {
    let mut bus = TestBus::new();
    let prog: &[(u16, &[u8])] = &[
        (0x8000, &[0x31, 0x00, 0x90]),             // LD SP,0x9000      10 T
        (0x8003, &[0x01, 0x00, 0x02]),             // LD BC,0x0200      10
        (0x8006, &[0x21, 0x00, 0x80]),             // LD HL,0x8000      10
        (0x8009, &[0x36, 0x7F]),                   // LD (HL),0x7F      10
        (0x800B, &[0x34]),                         // INC (HL)          11 -> 0x80
        (0x800C, &[0xCD, 0x20, 0x80]),             // CALL 0x8020       17
        (0x800F, &[0xDD, 0x21, 0x00, 0x40]),       // LD IX,0x4000      14
        (0x8013, &[0xDD, 0xCB, 0x01, 0x06]),       // RLC (IX+1)        23
        (0x8017, &[0x76]),                         // HALT               4
        (0x8020, &[0x3E, 0x05, 0xC6, 0x03, 0xC9]), // LD A,5; ADD A,3; RET (7+7+10)
    ];
    for &(addr, bytes) in prog {
        bus.mem[addr as usize..addr as usize + bytes.len()].copy_from_slice(bytes);
    }
    bus.mem[0x4001] = 0x81;
    let mut cpu = Cpu::new();
    cpu.pc = 0x8000;
    for _ in 0..12 {
        cpu.step(&mut bus);
    }
    assert_eq!(
        (cpu.pc, cpu.halted, cpu.tstates, cpu.r),
        (0x8018, true, 133, 14)
    );
    assert_eq!(
        (cpu.sp, bus.mem[0x8000], cpu.a, cpu.ix),
        (0x9000, 0x80, 0x08, 0x4000)
    );
    assert_eq!((bus.mem[0x4001], cpu.f), (0x03, 0x05));
}
