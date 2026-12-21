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
