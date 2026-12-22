use super::{Cpu, FLAG_C, alu};
use crate::bus::Bus;

/// Исполняет CB-инструкцию по уже выбранному второму байту `op`.
/// Префикс 0xCB и его M1-цикл (R+1) выбирает диспетчер `execute`.
pub(super) fn exec_cb<B: Bus + ?Sized>(cpu: &mut Cpu, bus: &mut B, op: u8) {
    let group = op >> 6;
    let y = (op >> 3) & 7;
    let z = op & 7;
    match group {
        // Rotates and shifts: RLC/RRC/RL/RR/SLA/SRA/SLL/SRL r/(HL)
        0 => {
            let kind = match y {
                0 => alu::Rot::Rlc,
                1 => alu::Rot::Rrc,
                2 => alu::Rot::Rl,
                3 => alu::Rot::Rr,
                4 => alu::Rot::Sla,
                5 => alu::Rot::Sra,
                6 => alu::Rot::Sll,
                _ => alu::Rot::Srl,
            };
            let value = cpu.get_reg(bus, z);
            let (res, flags) = alu::rotate(kind, value, cpu.f & FLAG_C != 0);
            if z == 6 {
                let addr = u16::from_be_bytes([cpu.h, cpu.l]);
                cpu.internal(bus, 1, addr);
            }
            cpu.set_reg(bus, z, res);
            cpu.f = flags;
            cpu.q = true;
        }
        // BIT y,r/(HL): no register/memory write; X/Y from operand or WZ high byte
        1 => {
            let value = cpu.get_reg(bus, z);
            let xy_from = if z == 6 { (cpu.wz >> 8) as u8 } else { value };
            cpu.f = alu::bit_flags(value, y, xy_from, cpu.f);
            cpu.q = true;
            if z == 6 {
                let addr = u16::from_be_bytes([cpu.h, cpu.l]);
                cpu.internal(bus, 1, addr);
            }
        }
        // RES/SET y,r/(HL): flags, WZ and q unchanged
        _ => {
            let value = cpu.get_reg(bus, z);
            let mask = 1u8 << y;
            let res = if group == 2 {
                value & !mask
            } else {
                value | mask
            };
            if z == 6 {
                let addr = u16::from_be_bytes([cpu.h, cpu.l]);
                cpu.internal(bus, 1, addr);
            }
            cpu.set_reg(bus, z, res);
            cpu.q = false;
        }
    }
}
