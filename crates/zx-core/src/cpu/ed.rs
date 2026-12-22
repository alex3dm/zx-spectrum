use super::{Cpu, FLAG_C, FLAG_H, FLAG_N, FLAG_PV, FLAG_S, FLAG_X, FLAG_Y, FLAG_Z, alu};
use crate::bus::Bus;

/// Исполняет ED-инструкцию по уже выбранному второму байту `op`.
/// Префикс 0xED и его M1-цикл (R+1) выбирает диспетчер `execute`.
pub(super) fn exec_ed<B: Bus + ?Sized>(cpu: &mut Cpu, bus: &mut B, op: u8) {
    match op {
        // LD dd,(nn) (4B/5B/6B/7B) и LD (nn),dd (43/53/63/73): 20 T, WZ=nn+1.
        0x4B | 0x5B | 0x6B | 0x7B => {
            let nn = cpu.read_imm16(bus);
            let lo = cpu.read_mem(bus, nn);
            let hi = cpu.read_mem(bus, nn.wrapping_add(1));
            set_pair(cpu, (op >> 4) & 3, u16::from_le_bytes([lo, hi]));
            cpu.wz = nn.wrapping_add(1);
        }
        0x43 | 0x53 | 0x63 | 0x73 => {
            let nn = cpu.read_imm16(bus);
            let [hi, lo] = get_pair(cpu, (op >> 4) & 3).to_be_bytes();
            cpu.write_mem(bus, nn, lo);
            cpu.write_mem(bus, nn.wrapping_add(1), hi);
            cpu.wz = nn.wrapping_add(1);
        }

        // SBC HL,ss (42/52/62/72) и ADC HL,ss (4A/5A/6A/7A): 15 T, WZ=старый HL+1.
        0x42 | 0x52 | 0x62 | 0x72 | 0x4A | 0x5A | 0x6A | 0x7A => {
            let hl = u16::from_be_bytes([cpu.h, cpu.l]);
            let ss = get_pair(cpu, (op >> 4) & 3);
            let (res, f) = adc_sbc16(hl, ss, cpu.f & FLAG_C != 0, op & 0x08 == 0);
            let [hi, lo] = res.to_be_bytes();
            cpu.h = hi;
            cpu.l = lo;
            cpu.f = f;
            cpu.q = true;
            cpu.wz = hl.wrapping_add(1);
            cpu.internal(bus, 7, cpu.ir());
        }

        // NEG и все алиасы: 8 T.
        0x44 | 0x4C | 0x54 | 0x5C | 0x64 | 0x6C | 0x74 | 0x7C => {
            let (res, f) = alu::sub8(0, cpu.a, false);
            cpu.a = res;
            cpu.f = f;
            cpu.q = true;
        }

        // IN r,(C) и IN (C) (70): 12 T, порт читается на t=8.
        op if op & 0xC7 == 0x40 => {
            let port = u16::from_be_bytes([cpu.b, cpu.c]);
            let val = cpu.io_read(bus, port);
            let r = (op >> 3) & 7;
            if r != 6 {
                cpu.set_reg(bus, r, val);
            }
            cpu.f = in_flags(val, cpu.f);
            cpu.wz = port.wrapping_add(1);
            cpu.q = true;
        }
        // OUT (C),r и OUT (C),0 (71): 12 T, порт пишется на t=8.
        op if op & 0xC7 == 0x41 => {
            let port = u16::from_be_bytes([cpu.b, cpu.c]);
            let r = (op >> 3) & 7;
            let val = if r == 6 { 0 } else { cpu.get_reg(bus, r) };
            cpu.io_write(bus, port, val);
            cpu.wz = port.wrapping_add(1);
        }

        // LD I,A / LD R,A: 9 T.
        0x47 => {
            let ir = cpu.ir();
            cpu.internal(bus, 1, ir);
            cpu.i = cpu.a;
        }
        0x4F => {
            let ir = cpu.ir();
            cpu.internal(bus, 1, ir);
            cpu.r = cpu.a;
        }
        // LD A,I / LD A,R: 9 T; P/V=IFF2.
        0x57 | 0x5F => {
            let ir = cpu.ir();
            cpu.internal(bus, 1, ir);
            let val = if op == 0x57 { cpu.i } else { cpu.r };
            cpu.a = val;
            let mut f = (cpu.f & FLAG_C) | (val & (FLAG_S | FLAG_X | FLAG_Y));
            if val == 0 {
                f |= FLAG_Z;
            }
            if cpu.iff2 {
                f |= FLAG_PV;
            }
            cpu.f = f;
            cpu.q = true;
        }

        // RRD / RLD: 18 T (чтение t=8, внутренний такт 4, запись t=15), WZ=HL+1.
        0x67 | 0x6F => {
            let addr = u16::from_be_bytes([cpu.h, cpu.l]);
            let m = cpu.read_mem(bus, addr);
            cpu.internal(bus, 4, addr);
            let a = cpu.a;
            let (new_a, new_m) = if op == 0x67 {
                ((a & 0xF0) | (m & 0x0F), ((a & 0x0F) << 4) | (m >> 4))
            } else {
                ((a & 0xF0) | (m >> 4), ((m & 0x0F) << 4) | (a & 0x0F))
            };
            cpu.a = new_a;
            cpu.write_mem(bus, addr, new_m);
            let mut f = (cpu.f & FLAG_C) | (new_a & (FLAG_S | FLAG_X | FLAG_Y));
            if new_a == 0 {
                f |= FLAG_Z;
            }
            if alu::parity(new_a) {
                f |= FLAG_PV;
            }
            cpu.f = f;
            cpu.q = true;
            cpu.wz = addr.wrapping_add(1);
        }

        // IM 0 / IM 1 / IM 2: 8 T.
        0x46 | 0x4E | 0x66 | 0x6E => cpu.im = 0,
        0x56 | 0x76 => cpu.im = 1,
        0x5E | 0x7E => cpu.im = 2,

        // RETN / RETI: 14 T, IFF1=IFF2, WZ=PC.
        0x45 | 0x4D | 0x55 | 0x5D | 0x65 | 0x6D | 0x75 | 0x7D => {
            cpu.pc = cpu.pop16(bus);
            cpu.iff1 = cpu.iff2;
            cpu.wz = cpu.pc;
        }

        // LDI/LDD/LDIR/LDDR (A0/A8/B0/B8): 16 T (read t=8, write t=11, 2 internal).
        0xA0 | 0xA8 | 0xB0 | 0xB8 => {
            let dec = op & 0x08 != 0;
            let repeat = op & 0x10 != 0;
            let hl = u16::from_be_bytes([cpu.h, cpu.l]);
            let de = u16::from_be_bytes([cpu.d, cpu.e]);
            let byte = cpu.read_mem(bus, hl);
            cpu.write_mem(bus, de, byte);
            cpu.internal(bus, 2, de);
            let delta = if dec { u16::MAX } else { 1 };
            let [h, l] = hl.wrapping_add(delta).to_be_bytes();
            let [d, e] = de.wrapping_add(delta).to_be_bytes();
            cpu.h = h;
            cpu.l = l;
            cpu.d = d;
            cpu.e = e;
            let bc_after = u16::from_be_bytes([cpu.b, cpu.c]).wrapping_sub(1);
            let [b, c] = bc_after.to_be_bytes();
            cpu.b = b;
            cpu.c = c;
            let sum = cpu.a.wrapping_add(byte);
            let mut f = (cpu.f & (FLAG_S | FLAG_Z | FLAG_C)) | (sum & FLAG_X);
            if sum & 0x02 != 0 {
                f |= FLAG_Y;
            }
            if bc_after != 0 {
                f |= FLAG_PV;
            }
            cpu.f = f;
            cpu.q = true;
            if block_repeat(cpu, bus, repeat && bc_after != 0, de) {
                cpu.wz = cpu.pc.wrapping_add(1);
            }
        }

        // CPI/CPD/CPIR/CPDR (A1/A9/B1/B9): 16 T (read t=8, 5 internal), C сохраняется.
        0xA1 | 0xA9 | 0xB1 | 0xB9 => {
            let dec = op & 0x08 != 0;
            let repeat = op & 0x10 != 0;
            let hl = u16::from_be_bytes([cpu.h, cpu.l]);
            let byte = cpu.read_mem(bus, hl);
            cpu.internal(bus, 5, hl);
            let bc_after = u16::from_be_bytes([cpu.b, cpu.c]).wrapping_sub(1);
            let [b, c] = bc_after.to_be_bytes();
            cpu.b = b;
            cpu.c = c;
            let delta = if dec { u16::MAX } else { 1 };
            let [h, l] = hl.wrapping_add(delta).to_be_bytes();
            cpu.h = h;
            cpu.l = l;
            let (_, sub_f) = alu::sub8(cpu.a, byte, false);
            let mut f = (sub_f & (FLAG_S | FLAG_Z | FLAG_H | FLAG_N)) | (cpu.f & FLAG_C);
            if bc_after != 0 {
                f |= FLAG_PV;
            }
            let mut xy = cpu.a.wrapping_sub(byte);
            if sub_f & FLAG_H != 0 {
                xy = xy.wrapping_sub(1);
            }
            f |= xy & FLAG_X;
            if xy & 0x02 != 0 {
                f |= FLAG_Y;
            }
            cpu.f = f;
            cpu.q = true;
            if block_repeat(cpu, bus, repeat && bc_after != 0 && cpu.a != byte, hl) {
                cpu.wz = cpu.pc.wrapping_add(1);
            } else {
                cpu.wz = cpu.wz.wrapping_add(delta);
            }
        }

        // INI/IND/INIR/INDR (A2/AA/B2/BA): 16 T (1 internal t=8..9, In t=9, write t=13).
        0xA2 | 0xAA | 0xB2 | 0xBA => {
            let dec = op & 0x08 != 0;
            let repeat = op & 0x10 != 0;
            let bc_old = u16::from_be_bytes([cpu.b, cpu.c]);
            let hl = u16::from_be_bytes([cpu.h, cpu.l]);
            cpu.internal(bus, 1, cpu.ir());
            let val = cpu.io_read(bus, bc_old);
            cpu.write_mem(bus, hl, val);
            let new_b = cpu.b.wrapping_sub(1);
            cpu.b = new_b;
            let delta = if dec { u16::MAX } else { 1 };
            let [h, l] = hl.wrapping_add(delta).to_be_bytes();
            cpu.h = h;
            cpu.l = l;
            let base = if dec {
                cpu.c.wrapping_sub(1)
            } else {
                cpu.c.wrapping_add(1)
            };
            cpu.f = io_block_flags(base, val, new_b);
            cpu.q = true;
            if block_repeat(cpu, bus, repeat && new_b != 0, hl) {
                cpu.f = io_block_repeat_flags(cpu.pc, base, val, new_b);
                cpu.wz = cpu.pc.wrapping_add(1);
            } else {
                cpu.wz = bc_old.wrapping_add(delta);
            }
        }

        // OUTI/OUTD/OTIR/OTDR (A3/AB/B3/BB): 16 T (1 internal t=8..9, read t=9, Out t=12).
        0xA3 | 0xAB | 0xB3 | 0xBB => {
            let dec = op & 0x08 != 0;
            let repeat = op & 0x10 != 0;
            let hl = u16::from_be_bytes([cpu.h, cpu.l]);
            let port_old = u16::from_be_bytes([cpu.b, cpu.c]);
            cpu.internal(bus, 1, cpu.ir());
            let val = cpu.read_mem(bus, hl);
            cpu.io_write(bus, port_old, val);
            let new_b = cpu.b.wrapping_sub(1);
            cpu.b = new_b;
            let delta = if dec { u16::MAX } else { 1 };
            let [h, l] = hl.wrapping_add(delta).to_be_bytes();
            cpu.h = h;
            cpu.l = l;
            let base = cpu.l;
            cpu.f = io_block_flags(base, val, new_b);
            cpu.q = true;
            let bc_after = u16::from_be_bytes([new_b, cpu.c]);
            if block_repeat(cpu, bus, repeat && new_b != 0, bc_after) {
                cpu.f = io_block_repeat_flags(cpu.pc, base, val, new_b);
                cpu.wz = cpu.pc.wrapping_add(1);
            } else {
                cpu.wz = bc_after.wrapping_add(delta);
            }
        }

        // Любой другой ED-опкод — NOP на 8 T (оба байта уже выбраны как M1).
        _ => {}
    }
}

fn get_pair(cpu: &Cpu, idx: u8) -> u16 {
    match idx {
        0 => u16::from_be_bytes([cpu.b, cpu.c]),
        1 => u16::from_be_bytes([cpu.d, cpu.e]),
        2 => u16::from_be_bytes([cpu.h, cpu.l]),
        _ => cpu.sp,
    }
}

fn set_pair(cpu: &mut Cpu, idx: u8, val: u16) {
    let [hi, lo] = val.to_be_bytes();
    match idx {
        0 => {
            cpu.b = hi;
            cpu.c = lo;
        }
        1 => {
            cpu.d = hi;
            cpu.e = lo;
        }
        2 => {
            cpu.h = hi;
            cpu.l = lo;
        }
        _ => cpu.sp = val,
    }
}

/// ADC/SBC HL,ss: S,Z от 16 бит, H — перенос/заём бита 11, P/V — 16-битный overflow,
/// C — перенос/заём бита 15, X/Y — из старшего байта результата.
fn adc_sbc16(a: u16, b: u16, carry: bool, sub: bool) -> (u16, u8) {
    let cin = u16::from(carry);
    let res = if sub {
        a.wrapping_sub(b).wrapping_sub(cin)
    } else {
        a.wrapping_add(b).wrapping_add(cin)
    };
    let mut f = ((res >> 8) as u8) & (FLAG_X | FLAG_Y);
    if res & 0x8000 != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    if sub {
        f |= FLAG_N;
        if u32::from(a & 0x0FFF) < u32::from(b & 0x0FFF) + u32::from(cin) {
            f |= FLAG_H;
        }
        if u32::from(a) < u32::from(b) + u32::from(cin) {
            f |= FLAG_C;
        }
        if ((a ^ b) & (a ^ res) & 0x8000) != 0 {
            f |= FLAG_PV;
        }
    } else {
        if u32::from(a & 0x0FFF) + u32::from(b & 0x0FFF) + u32::from(cin) > 0x0FFF {
            f |= FLAG_H;
        }
        if u32::from(a) + u32::from(b) + u32::from(cin) > 0xFFFF {
            f |= FLAG_C;
        }
        if (!(a ^ b) & (a ^ res) & 0x8000) != 0 {
            f |= FLAG_PV;
        }
    }
    (res, f)
}

/// Сумма `base + значение` для блочного I/O; перенос определяется как `sum > 0xFF`.
fn io_block_sum(base: u8, val: u8) -> u16 {
    u16::from(base) + u16::from(val)
}

/// Флаги одиночной итерации блочного I/O (INI/IND/INIR/INDR/OUTI/OUTD/OTIR/OTDR):
/// S,Z,Y,X из нового B; N — бит 7 значения; H=C — перенос от `base + value`;
/// P/V — чётность `(sum & 7) ^ B'`.
/// Для IN* `base` = C+1/C-1; для OUT* `base` = новый L после HL±1.
fn io_block_flags(base: u8, val: u8, new_b: u8) -> u8 {
    let sum = io_block_sum(base, val);
    let mut f = new_b & (FLAG_S | FLAG_X | FLAG_Y);
    if new_b == 0 {
        f |= FLAG_Z;
    }
    if val & 0x80 != 0 {
        f |= FLAG_N;
    }
    if sum > 0xFF {
        f |= FLAG_H | FLAG_C;
    }
    if alu::parity(((sum & 0x07) as u8) ^ new_b) {
        f |= FLAG_PV;
    }
    f
}

/// Флаги повторной (21-T) итерации INIR/INDR/OTIR/OTDR по Banks (2018):
/// X/Y из PC (адрес ED-префикса), S — только бит 7 нового B, Z=0, N — бит 7 значения;
/// H/C/PV — по формуле Banks от `sum`, `new_b` и значения.
fn io_block_repeat_flags(pc: u16, base: u8, val: u8, new_b: u8) -> u8 {
    let sum = io_block_sum(base, val);
    let hcf = sum > 0xFF;
    let p = ((sum & 0x07) as u8) ^ new_b;
    let mut f = (new_b & FLAG_S) | (((pc >> 8) as u8) & (FLAG_X | FLAG_Y));
    if val & 0x80 != 0 {
        f |= FLAG_N;
    }
    if hcf {
        f |= FLAG_C;
        if val & 0x80 != 0 {
            if new_b & 0x0F == 0 {
                f |= FLAG_H;
            }
            if alu::parity(p ^ (new_b.wrapping_sub(1) & 0x07)) {
                f |= FLAG_PV;
            }
        } else {
            if new_b & 0x0F == 0x0F {
                f |= FLAG_H;
            }
            if alu::parity(p ^ (new_b.wrapping_add(1) & 0x07)) {
                f |= FLAG_PV;
            }
        }
    } else if alu::parity(p ^ (new_b & 0x07)) {
        f |= FLAG_PV;
    }
    f
}

/// Завершает итерацию повторяемой блочной инструкции: если `again`, откатывает PC
/// на ED-префикс, добавляет 5 T внутреннего цикла (итого 21 T за итерацию) и
/// переписывает Y/X из битов 13/11 стартового PC (Banks 2018). Для I/O-повторов
/// вызывающий код дополнительно заменяет флаги на `io_block_repeat_flags`.
fn block_repeat<B: Bus + ?Sized>(cpu: &mut Cpu, bus: &mut B, again: bool, addr: u16) -> bool {
    if again {
        cpu.pc = cpu.pc.wrapping_sub(2);
        cpu.internal(bus, 5, addr);
        cpu.f = (cpu.f & !(FLAG_X | FLAG_Y)) | (((cpu.pc >> 8) as u8) & (FLAG_X | FLAG_Y));
    }
    again
}

/// Флаги IN r,(C)/IN (C): S,Z,Y,X,P от значения, H=0, N=0, C сохраняется.
fn in_flags(val: u8, old_f: u8) -> u8 {
    let mut f = (old_f & FLAG_C) | (val & (FLAG_S | FLAG_X | FLAG_Y));
    if val == 0 {
        f |= FLAG_Z;
    }
    if alu::parity(val) {
        f |= FLAG_PV;
    }
    f
}
