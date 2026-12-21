#[cfg(test)] pub mod test_support;
#[cfg(test)] mod tests;
mod alu;
mod cb;
mod ed;

use crate::bus::Bus;

pub const FLAG_C: u8 = 0x01; pub const FLAG_N: u8 = 0x02; pub const FLAG_PV: u8 = 0x04;
pub const FLAG_X: u8 = 0x08; pub const FLAG_H: u8 = 0x10; pub const FLAG_Y: u8 = 0x20;
pub const FLAG_Z: u8 = 0x40; pub const FLAG_S: u8 = 0x80;

pub struct Cpu {
    pub a: u8, pub f: u8, pub b: u8, pub c: u8, pub d: u8, pub e: u8, pub h: u8, pub l: u8,
    pub a_alt: u8, pub f_alt: u8, pub b_alt: u8, pub c_alt: u8, pub d_alt: u8, pub e_alt: u8, pub h_alt: u8, pub l_alt: u8,
    pub ix: u16, pub iy: u16, pub sp: u16, pub pc: u16,
    pub i: u8, pub r: u8,
    pub iff1: bool, pub iff2: bool, pub im: u8,
    pub wz: u16,
    pub halted: bool,
    pub ei_delay: bool,
    pub nmi_pending: bool,
    /// Q: предыдущая инструкция меняла F (используется SCF/CCF, задача 3).
    pub q: bool,
    pub tstates: u64,
}

impl Cpu {
    pub fn new() -> Self {
        Self {
            a: 0, f: 0, b: 0, c: 0, d: 0, e: 0, h: 0, l: 0,
            a_alt: 0, f_alt: 0, b_alt: 0, c_alt: 0, d_alt: 0, e_alt: 0, h_alt: 0, l_alt: 0,
            ix: 0, iy: 0, sp: 0xFFFF, pc: 0,
            i: 0, r: 0,
            iff1: false, iff2: false, im: 0,
            wz: 0,
            halted: false,
            ei_delay: false,
            nmi_pending: false,
            q: false,
            tstates: 0,
        }
    }

    pub fn step<B: Bus + ?Sized>(&mut self, bus: &mut B) {
        let op = self.fetch_opcode(bus);
        self.execute(op, bus);
    }

    pub fn request_nmi(&mut self) {
        self.nmi_pending = true;
    }

    fn execute<B: Bus + ?Sized>(&mut self, op: u8, bus: &mut B) {
        // Q предыдущей инструкции нужен SCF/CCF; для текущей инструкции q
        // сбрасывается и выставляется только операциями, меняющими F.
        let prev_q = self.q;
        self.q = false;
        match op {
            0x00 => {}
            // CB-префикс: второй байт — M1-цикл (R+1), исполнение в cb::exec_cb
            0xCB => {
                let op = self.fetch_opcode(bus);
                cb::exec_cb(self, bus, op);
            }
            // ED-префикс: второй байт — M1-цикл (R+1), исполнение в ed::exec_ed
            0xED => {
                let op = self.fetch_opcode(bus);
                ed::exec_ed(self, bus, op);
            }
            // OUT (n),A / IN A,(n)
            0xD3 => {
                let n = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                let port = (u16::from(self.a) << 8) | u16::from(n);
                self.io_write(bus, port, self.a);
                self.wz = (u16::from(self.a) << 8) | u16::from(n.wrapping_add(1));
            }
            0xDB => {
                let n = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                let port = (u16::from(self.a) << 8) | u16::from(n);
                self.a = self.io_read(bus, port);
                self.wz = port.wrapping_add(1);
            }

            // LD r,r' (0x76 = HALT исключён и реализуется в задаче 9)
            0x40..=0x7F if op != 0x76 => {
                let dst = (op >> 3) & 7;
                let src = op & 7;
                let val = self.get_reg(bus, src);
                self.set_reg(bus, dst, val);
            }

            // LD r,n
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x3E => {
                let val = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.set_reg(bus, (op >> 3) & 7, val);
            }
            // LD (HL),n
            0x36 => {
                let val = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.set_reg(bus, 6, val);
            }

            // LD A,(BC) / LD A,(DE)
            0x0A => {
                let addr = u16::from_be_bytes([self.b, self.c]);
                self.a = self.read_mem(bus, addr);
                self.wz = addr.wrapping_add(1);
            }
            0x1A => {
                let addr = u16::from_be_bytes([self.d, self.e]);
                self.a = self.read_mem(bus, addr);
                self.wz = addr.wrapping_add(1);
            }
            // LD (BC),A / LD (DE),A
            0x02 => {
                let addr = u16::from_be_bytes([self.b, self.c]);
                self.write_mem(bus, addr, self.a);
                self.wz = (u16::from(self.a) << 8) | (addr.wrapping_add(1) & 0xFF);
            }
            0x12 => {
                let addr = u16::from_be_bytes([self.d, self.e]);
                self.write_mem(bus, addr, self.a);
                self.wz = (u16::from(self.a) << 8) | (addr.wrapping_add(1) & 0xFF);
            }

            // LD A,(nn) / LD (nn),A
            0x3A => {
                let addr = self.read_imm16(bus);
                self.a = self.read_mem(bus, addr);
                self.wz = addr.wrapping_add(1);
            }
            0x32 => {
                let addr = self.read_imm16(bus);
                self.write_mem(bus, addr, self.a);
                self.wz = (u16::from(self.a) << 8) | (addr.wrapping_add(1) & 0xFF);
            }

            // LD dd,nn
            0x01 | 0x11 | 0x21 | 0x31 => {
                let val = self.read_imm16(bus);
                let [hi, lo] = val.to_be_bytes();
                match op {
                    0x01 => { self.b = hi; self.c = lo; }
                    0x11 => { self.d = hi; self.e = lo; }
                    0x21 => { self.h = hi; self.l = lo; }
                    _ => self.sp = val,
                }
            }
            // LD (nn),HL / LD HL,(nn)
            0x22 => {
                let addr = self.read_imm16(bus);
                self.write_mem(bus, addr, self.l);
                self.write_mem(bus, addr.wrapping_add(1), self.h);
                self.wz = addr.wrapping_add(1);
            }
            0x2A => {
                let addr = self.read_imm16(bus);
                self.l = self.read_mem(bus, addr);
                self.h = self.read_mem(bus, addr.wrapping_add(1));
                self.wz = addr.wrapping_add(1);
            }
            // LD SP,HL
            0xF9 => {
                self.sp = u16::from_be_bytes([self.h, self.l]);
                self.internal(2);
            }

            // PUSH BC/DE/HL/AF
            0xC5 | 0xD5 | 0xE5 | 0xF5 => {
                let val = match op {
                    0xC5 => u16::from_be_bytes([self.b, self.c]),
                    0xD5 => u16::from_be_bytes([self.d, self.e]),
                    0xE5 => u16::from_be_bytes([self.h, self.l]),
                    _ => u16::from_be_bytes([self.a, self.f]),
                };
                self.push16(bus, val);
            }
            // POP BC/DE/HL/AF
            0xC1 | 0xD1 | 0xE1 | 0xF1 => {
                let val = self.pop16(bus);
                let [hi, lo] = val.to_be_bytes();
                match op {
                    0xC1 => { self.b = hi; self.c = lo; }
                    0xD1 => { self.d = hi; self.e = lo; }
                    0xE1 => { self.h = hi; self.l = lo; }
                    _ => { self.a = hi; self.f = lo; }
                }
            }

            // EX DE,HL
            0xEB => {
                std::mem::swap(&mut self.d, &mut self.h);
                std::mem::swap(&mut self.e, &mut self.l);
            }
            // EX AF,AF'
            0x08 => {
                std::mem::swap(&mut self.a, &mut self.a_alt);
                std::mem::swap(&mut self.f, &mut self.f_alt);
            }
            // EXX
            0xD9 => {
                std::mem::swap(&mut self.b, &mut self.b_alt);
                std::mem::swap(&mut self.c, &mut self.c_alt);
                std::mem::swap(&mut self.d, &mut self.d_alt);
                std::mem::swap(&mut self.e, &mut self.e_alt);
                std::mem::swap(&mut self.h, &mut self.h_alt);
                std::mem::swap(&mut self.l, &mut self.l_alt);
            }
            // EX (SP),HL
            0xE3 => {
                let sp = self.sp;
                let lo = self.read_mem(bus, sp);
                let hi = self.read_mem(bus, sp.wrapping_add(1));
                self.internal(1);
                self.write_mem(bus, sp.wrapping_add(1), self.h);
                self.write_mem(bus, sp, self.l);
                self.h = hi;
                self.l = lo;
                self.internal(2);
                self.wz = sp;
            }

            // ALU A,r / ALU A,(HL)
            0x80..=0xBF => {
                let val = self.get_reg(bus, op & 7);
                self.alu_op((op >> 3) & 7, val);
            }
            // ALU A,n
            0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let val = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.alu_op((op >> 3) & 7, val);
            }
            // INC r / INC (HL)
            op if op & 0xC7 == 0x04 => {
                let idx = (op >> 3) & 7;
                let val = self.get_reg(bus, idx);
                let (res, flags) = alu::inc8(val);
                self.set_reg(bus, idx, res);
                self.f = (self.f & FLAG_C) | flags;
                self.q = true;
                if idx == 6 { self.internal(1); }
            }
            // DEC r / DEC (HL)
            op if op & 0xC7 == 0x05 => {
                let idx = (op >> 3) & 7;
                let val = self.get_reg(bus, idx);
                let (res, flags) = alu::dec8(val);
                self.set_reg(bus, idx, res);
                self.f = (self.f & FLAG_C) | flags;
                self.q = true;
                if idx == 6 { self.internal(1); }
            }

            // RLCA / RRCA / RLA / RRA
            0x07 | 0x0F | 0x17 | 0x1F => {
                let old_c = self.f & FLAG_C != 0;
                let (res, carry) = match op {
                    0x07 => {
                        let c = self.a >> 7;
                        ((self.a << 1) | c, c != 0)
                    }
                    0x0F => {
                        let c = self.a & 1;
                        ((self.a >> 1) | (c << 7), c != 0)
                    }
                    0x17 => {
                        let c = self.a >> 7;
                        ((self.a << 1) | u8::from(old_c), c != 0)
                    }
                    _ => {
                        let c = self.a & 1;
                        ((self.a >> 1) | (u8::from(old_c) << 7), c != 0)
                    }
                };
                self.a = res;
                self.f = (self.f & (FLAG_S | FLAG_Z | FLAG_PV))
                    | (res & (FLAG_X | FLAG_Y))
                    | if carry { FLAG_C } else { 0 };
                self.q = true;
            }

            // DAA
            0x27 => {
                self.daa();
            }
            // CPL
            0x2F => {
                self.a = !self.a;
                self.f = (self.f & (FLAG_S | FLAG_Z | FLAG_PV | FLAG_C))
                    | FLAG_H | FLAG_N | (self.a & (FLAG_X | FLAG_Y));
                self.q = true;
            }
            // SCF
            0x37 => {
                let xy = (if prev_q { self.a } else { self.f | self.a }) & (FLAG_X | FLAG_Y);
                self.f = (self.f & (FLAG_S | FLAG_Z | FLAG_PV)) | xy | FLAG_C;
                self.q = true;
            }
            // CCF
            0x3F => {
                let old_c = self.f & FLAG_C != 0;
                let xy = (if prev_q { self.a } else { self.f | self.a }) & (FLAG_X | FLAG_Y);
                self.f = (self.f & (FLAG_S | FLAG_Z | FLAG_PV))
                    | xy
                    | if old_c { FLAG_H } else { 0 }
                    | if old_c { 0 } else { FLAG_C };
                self.q = true;
            }

            // JP nn / JP cc,nn
            0xC3 => {
                let nn = self.read_imm16(bus);
                self.wz = nn;
                self.pc = nn;
            }
            0xC2 | 0xCA | 0xD2 | 0xDA | 0xE2 | 0xEA | 0xF2 | 0xFA => {
                let nn = self.read_imm16(bus);
                self.wz = nn;
                if self.cond((op >> 3) & 7) {
                    self.pc = nn;
                }
            }
            // JP (HL)
            0xE9 => {
                self.pc = u16::from_be_bytes([self.h, self.l]);
            }
            // JR e
            0x18 => {
                let e = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.internal(5);
                self.pc = self.pc.wrapping_add(e as i8 as u16);
                self.wz = self.pc;
            }
            // JR cc,e
            0x20 | 0x28 | 0x30 | 0x38 => {
                let e = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                if self.cond((op >> 3) & 3) {
                    self.internal(5);
                    self.pc = self.pc.wrapping_add(e as i8 as u16);
                    self.wz = self.pc;
                }
            }
            // DJNZ e
            0x10 => {
                let e = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.b = self.b.wrapping_sub(1);
                if self.b != 0 {
                    self.internal(6);
                    self.pc = self.pc.wrapping_add(e as i8 as u16);
                    self.wz = self.pc;
                } else {
                    self.internal(1);
                }
            }
            // CALL nn
            0xCD => {
                let nn = self.read_imm16(bus);
                self.wz = nn;
                self.push16(bus, self.pc);
                self.pc = nn;
            }
            // CALL cc,nn
            0xC4 | 0xCC | 0xD4 | 0xDC | 0xE4 | 0xEC | 0xF4 | 0xFC => {
                let nn = self.read_imm16(bus);
                self.wz = nn;
                if self.cond((op >> 3) & 7) {
                    self.push16(bus, self.pc);
                    self.pc = nn;
                }
            }
            // RET
            0xC9 => {
                self.pc = self.pop16(bus);
                self.wz = self.pc;
            }
            // RET cc
            0xC0 | 0xC8 | 0xD0 | 0xD8 | 0xE0 | 0xE8 | 0xF0 | 0xF8 => {
                self.internal(1);
                if self.cond((op >> 3) & 7) {
                    self.pc = self.pop16(bus);
                    self.wz = self.pc;
                }
            }
            // RST p
            0xC7 | 0xCF | 0xD7 | 0xDF | 0xE7 | 0xEF | 0xF7 | 0xFF => {
                self.push16(bus, self.pc);
                self.pc = u16::from(op & 0x38);
                self.wz = self.pc;
            }

            _ => unimplemented!("opcode {op:#04x}"),
        }
    }

    fn cond(&self, cc: u8) -> bool {
        let flag = match cc >> 1 {
            0 => FLAG_Z,
            1 => FLAG_C,
            2 => FLAG_PV,
            _ => FLAG_S,
        };
        (self.f & flag != 0) == (cc & 1 != 0)
    }

    fn alu_op(&mut self, which: u8, operand: u8) {
        let a = self.a;
        let (res, flags) = match which {
            0 => alu::add8(a, operand, false),
            1 => alu::add8(a, operand, self.f & FLAG_C != 0),
            2 => alu::sub8(a, operand, false),
            3 => alu::sub8(a, operand, self.f & FLAG_C != 0),
            4 => alu::and8(a, operand),
            5 => alu::xor8(a, operand),
            6 => alu::or8(a, operand),
            _ => {
                let (_, flags) = alu::sub8(a, operand, false);
                self.f = (flags & !(FLAG_X | FLAG_Y)) | (operand & (FLAG_X | FLAG_Y));
                self.q = true;
                return;
            }
        };
        self.a = res;
        self.f = flags;
        self.q = true;
    }

    fn daa(&mut self) {
        let old_a = self.a;
        let n = self.f & FLAG_N != 0;
        let mut correction = 0u8;
        if self.f & FLAG_H != 0 || (old_a & 0x0F) > 9 { correction |= 0x06; }
        let high = self.f & FLAG_C != 0 || old_a > 0x99;
        if high { correction |= 0x60; }
        let res = if n { old_a.wrapping_sub(correction) } else { old_a.wrapping_add(correction) };
        let mut f = self.f & FLAG_N;
        if res & FLAG_S != 0 { f |= FLAG_S; }
        if res == 0 { f |= FLAG_Z; }
        f |= res & (FLAG_X | FLAG_Y);
        if (old_a ^ res) & FLAG_H != 0 { f |= FLAG_H; }
        if alu::parity(res) { f |= FLAG_PV; }
        if high { f |= FLAG_C; }
        self.a = res;
        self.f = f;
        self.q = true;
    }

    fn read_imm16<B: Bus + ?Sized>(&mut self, bus: &mut B) -> u16 {
        let lo = self.read_mem(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        let hi = self.read_mem(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }

    fn push16<B: Bus + ?Sized>(&mut self, bus: &mut B, val: u16) {
        self.internal(1);
        let sp = self.sp;
        self.write_mem(bus, sp.wrapping_sub(1), (val >> 8) as u8);
        self.write_mem(bus, sp.wrapping_sub(2), val as u8);
        self.sp = sp.wrapping_sub(2);
    }

    fn pop16<B: Bus + ?Sized>(&mut self, bus: &mut B) -> u16 {
        let sp = self.sp;
        let lo = self.read_mem(bus, sp);
        let hi = self.read_mem(bus, sp.wrapping_add(1));
        self.sp = sp.wrapping_add(2);
        u16::from_le_bytes([lo, hi])
    }

    fn get_reg<B: Bus + ?Sized>(&mut self, bus: &mut B, idx: u8) -> u8 {
        match idx {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => self.h,
            5 => self.l,
            6 => {
                let addr = u16::from_be_bytes([self.h, self.l]);
                self.read_mem(bus, addr)
            }
            7 => self.a,
            _ => unreachable!(),
        }
    }

    fn set_reg<B: Bus + ?Sized>(&mut self, bus: &mut B, idx: u8, val: u8) {
        match idx {
            0 => self.b = val,
            1 => self.c = val,
            2 => self.d = val,
            3 => self.e = val,
            4 => self.h = val,
            5 => self.l = val,
            6 => {
                let addr = u16::from_be_bytes([self.h, self.l]);
                self.write_mem(bus, addr, val);
            }
            7 => self.a = val,
            _ => unreachable!(),
        }
    }

    fn fetch_opcode<B: Bus + ?Sized>(&mut self, bus: &mut B) -> u8 {
        let (op, wait) = bus.read_opcode(self.tstates, self.pc);
        self.r = (self.r & 0x80) | (self.r.wrapping_add(1) & 0x7F);
        self.pc = self.pc.wrapping_add(1);
        self.tstates += 4 + u64::from(wait);
        op
    }

    fn read_mem<B: Bus + ?Sized>(&mut self, bus: &mut B, addr: u16) -> u8 {
        let (val, wait) = bus.read_mem(self.tstates, addr);
        self.tstates += 3 + u64::from(wait);
        val
    }

    fn write_mem<B: Bus + ?Sized>(&mut self, bus: &mut B, addr: u16, val: u8) {
        let wait = bus.write_mem(self.tstates, addr, val);
        self.tstates += 3 + u64::from(wait);
    }

    fn io_read<B: Bus + ?Sized>(&mut self, bus: &mut B, port: u16) -> u8 {
        let (val, wait) = bus.io_read(self.tstates, port);
        self.tstates += 4 + u64::from(wait);
        val
    }

    fn io_write<B: Bus + ?Sized>(&mut self, bus: &mut B, port: u16, val: u8) {
        let wait = bus.io_write(self.tstates, port, val);
        self.tstates += 4 + u64::from(wait);
    }

    fn internal(&mut self, n: u64) {
        self.tstates += n;
    }
}
