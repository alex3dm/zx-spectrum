use super::{Cpu, FLAG_C, alu};
use crate::bus::Bus;

/// Индексный регистр, выбранный последним префиксом DD/FD.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Index {
    Ix,
    Iy,
}

impl Index {
    pub(super) fn pair(self, cpu: &Cpu) -> u16 {
        match self {
            Index::Ix => cpu.ix,
            Index::Iy => cpu.iy,
        }
    }

    pub(super) fn set_pair(self, cpu: &mut Cpu, val: u16) {
        match self {
            Index::Ix => cpu.ix = val,
            Index::Iy => cpu.iy = val,
        }
    }

    pub(super) fn high(self, cpu: &Cpu) -> u8 {
        (self.pair(cpu) >> 8) as u8
    }

    pub(super) fn low(self, cpu: &Cpu) -> u8 {
        self.pair(cpu) as u8
    }

    pub(super) fn set_high(self, cpu: &mut Cpu, val: u8) {
        let pair = self.pair(cpu);
        self.set_pair(cpu, (pair & 0x00FF) | (u16::from(val) << 8));
    }

    pub(super) fn set_low(self, cpu: &mut Cpu, val: u8) {
        let pair = self.pair(cpu);
        self.set_pair(cpu, (pair & 0xFF00) | u16::from(val));
    }
}

/// Исполняет инструкцию основной страницы с заменой HL↔IX/IY,
/// H/L↔IXH/IXL, (HL)↔(IX+d)/(IY+d). Префикс DD/FD и байт `op`
/// уже выбраны диспетчером (каждый M1-цикл, R+1).
pub(super) fn exec_indexed<B: Bus + ?Sized>(cpu: &mut Cpu, bus: &mut B, index: Index, op: u8) {
    // prev_q нужен только SCF/CCF; диспетчер направляет их в exec_main напрямую.
    cpu.exec_main(bus, op, Some(index), false);
}

/// Исполняет DDCB/FDCB: после выбранного байта CB читает смещение d и
/// подопкод sub (оба — обычные чтения памяти, R растёт только за DD и CB).
/// Раскладка M-циклов: 4+4+3+5+4 (+3 для RMW) = 20/23 T.
pub(super) fn exec_ddcb<B: Bus + ?Sized>(cpu: &mut Cpu, bus: &mut B, index: Index) {
    let d = cpu.read_mem(bus, cpu.pc);
    cpu.pc = cpu.pc.wrapping_add(1);
    let sub = cpu.read_mem(bus, cpu.pc);
    cpu.pc = cpu.pc.wrapping_add(1);
    let addr = index.pair(cpu).wrapping_add(d as i8 as i16 as u16);
    cpu.wz = addr;
    cpu.internal(bus, 2, cpu.pc.wrapping_sub(1));
    let value = cpu.read_mem(bus, addr);
    cpu.internal(bus, 1, addr);

    let group = sub >> 6;
    let y = (sub >> 3) & 7;
    let z = sub & 7;
    match group {
        // RLC/RRC/RL/RR/SLA/SRA/SLL/SRL (IX+d)/(IY+d) с недокументированной
        // копией результата в регистр z (кроме z=6).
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
            let (res, flags) = alu::rotate(kind, value, cpu.f & FLAG_C != 0);
            cpu.f = flags;
            cpu.q = true;
            cpu.write_mem(bus, addr, res);
            if z != 6 {
                cpu.set_reg(bus, z, res);
            }
        }
        // BIT y,(IX+d)/(IY+d): только чтение; X/Y из старшего байта WZ,
        // регистр z никогда не изменяется.
        1 => {
            let xy_from = (addr >> 8) as u8;
            cpu.f = alu::bit_flags(value, y, xy_from, cpu.f);
            cpu.q = true;
        }
        // RES/SET y,(IX+d)/(IY+d): флаги не меняются, q=false,
        // результат дополнительно пишется в регистр z (кроме z=6).
        2 | 3 => {
            let mask = 1u8 << y;
            let res = if group == 2 {
                value & !mask
            } else {
                value | mask
            };
            cpu.write_mem(bus, addr, res);
            if z != 6 {
                cpu.set_reg(bus, z, res);
            }
            cpu.q = false;
        }
        _ => unreachable!(),
    }
}
