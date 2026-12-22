//! Z80 CPU: потактовое исполнение с M-цикловой моделью шины.
//!
//! Контракт с [`Bus`]:
//! - `t` в любом методе шины — абсолютный номер первого T-такта M-цикла,
//!   равный `cpu.tstates` на момент вызова.
//! - `tstates` — число уже прошедших T-тактов; после вызова шины CPU
//!   прибавляет к нему номинал M-цикла (выборка опкода 4, память 3, I/O 4,
//!   подтверждение прерывания 7) и возвращённые шиной ожидания (`wait`).
//! - Возвращённые шиной ожидания удлиняют M-цикл; значение чтения
//!   формируется шиной после ожиданий и возвращается вместе с ними.
//! - `R` инкрементируется на каждом M1-цикле (выборка через `read_opcode`,
//!   подтверждение прерывания, M1 NMI): младшие 7 бит считают, бит 7
//!   сохраняется.
//! - Вся арифметика адресов и счётчиков — wrapping (`wrapping_add` /
//!   `wrapping_sub`).
//! - `q` (история изменения флагов для SCF/CCF) сбрасывается на границе
//!   инструкции, а предыдущее значение захватывается в начале исполнения
//!   инструкции (`execute`) и передаётся в SCF/CCF.
//! - Публичные поля, сигнатуры и контракт [`Bus`] стабильны для плана 2
//!   (машина/ULA): интерфейсы не переименовывать и не менять.

mod alu;
mod cb;
mod ed;
mod ix;
#[cfg(test)]
pub mod test_support;
#[cfg(test)]
mod tests;

use crate::bus::Bus;

pub const FLAG_C: u8 = 0x01;
pub const FLAG_N: u8 = 0x02;
pub const FLAG_PV: u8 = 0x04;
pub const FLAG_X: u8 = 0x08;
pub const FLAG_H: u8 = 0x10;
pub const FLAG_Y: u8 = 0x20;
pub const FLAG_Z: u8 = 0x40;
pub const FLAG_S: u8 = 0x80;

pub struct Cpu {
    pub a: u8,
    pub f: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub e: u8,
    pub h: u8,
    pub l: u8,
    pub a_alt: u8,
    pub f_alt: u8,
    pub b_alt: u8,
    pub c_alt: u8,
    pub d_alt: u8,
    pub e_alt: u8,
    pub h_alt: u8,
    pub l_alt: u8,
    pub ix: u16,
    pub iy: u16,
    pub sp: u16,
    pub pc: u16,
    pub i: u8,
    pub r: u8,
    pub iff1: bool,
    pub iff2: bool,
    pub im: u8,
    pub wz: u16,
    pub halted: bool,
    pub ei_delay: bool,
    pub nmi_pending: bool,
    /// Q: предыдущая инструкция меняла F (используется SCF/CCF, задача 3).
    pub q: bool,
    pub tstates: u64,
}

/// Контекст операндов основной страницы: в индексном режиме заменяет
/// H/L на IXH/IXL (когда нет обращения к памяти) и (HL) на (IX+d)/(IY+d).
#[derive(Clone, Copy)]
struct OpCtx {
    index: Option<ix::Index>,
    /// Адрес (IX+d)/(IY+d), если инструкция использует этот операнд.
    mem: Option<u16>,
}

impl Cpu {
    pub fn new() -> Self {
        Self {
            a: 0,
            f: 0,
            b: 0,
            c: 0,
            d: 0,
            e: 0,
            h: 0,
            l: 0,
            a_alt: 0,
            f_alt: 0,
            b_alt: 0,
            c_alt: 0,
            d_alt: 0,
            e_alt: 0,
            h_alt: 0,
            l_alt: 0,
            ix: 0,
            iy: 0,
            sp: 0xFFFF,
            pc: 0,
            i: 0,
            r: 0,
            iff1: false,
            iff2: false,
            im: 0,
            wz: 0,
            halted: false,
            ei_delay: false,
            nmi_pending: false,
            q: false,
            tstates: 0,
        }
    }

    pub fn step<B: Bus + ?Sized>(&mut self, bus: &mut B) {
        // Граница инструкции: сначала NMI (приоритетнее INT и не тратит EI-задержку),
        // затем маскируемое прерывание (EI подавляет опрос на одну границу).
        if self.nmi_pending {
            self.nmi_pending = false;
            self.service_nmi(bus);
            return;
        }
        if self.ei_delay {
            self.ei_delay = false;
        } else if self.iff1 && bus.int_active(self.tstates) {
            self.service_int(bus);
            return;
        }
        if self.halted {
            // Idle M1: PC не меняется, но R инкрементируется как при выборке.
            let (_v, wait) = bus.read_opcode(self.tstates, self.pc);
            self.inc_r();
            self.tstates += 4 + u64::from(wait);
            self.q = false;
            return;
        }
        let op = self.fetch_opcode(bus);
        self.execute(op, bus);
    }

    fn service_int<B: Bus + ?Sized>(&mut self, bus: &mut B) {
        self.q = false;
        self.halted = false;
        let (byte, wait) = bus.int_ack(self.tstates);
        self.tstates += 7 + u64::from(wait);
        self.inc_r();
        self.iff1 = false;
        self.iff2 = false;
        match self.im {
            // IM 2: вектор (I<<8)|byte; сначала PC в стек (t=7/10), затем
            // lo/hi вектора (t=13/16), затем PC = вектор.
            2 => {
                let pc = self.pc;
                self.push16_raw(bus, pc);
                let vector = (u16::from(self.i) << 8) | u16::from(byte);
                let lo = self.read_mem(bus, vector);
                let hi = self.read_mem(bus, vector.wrapping_add(1));
                self.pc = u16::from_le_bytes([lo, hi]);
            }
            // IM 1: RST 38.
            1 => {
                let pc = self.pc;
                self.push16_raw(bus, pc);
                self.pc = 0x0038;
            }
            // IM 0 (и im >= 3): байт 0xFF — RST 38, иначе только ack.
            _ => {
                if byte == 0xFF {
                    let pc = self.pc;
                    self.push16_raw(bus, pc);
                    self.pc = 0x0038;
                }
            }
        }
    }

    fn service_nmi<B: Bus + ?Sized>(&mut self, bus: &mut B) {
        self.q = false;
        self.halted = false;
        self.iff2 = self.iff1;
        self.iff1 = false;
        // M1 NMI: выборка по PC без инкремента PC (R+1, 4 T + wait), затем
        // 1 internal T и две записи PC в стек (итого 11 T без ожиданий).
        let (_op, wait) = bus.read_opcode(self.tstates, self.pc);
        self.tstates += 4 + u64::from(wait);
        self.inc_r();
        // Лишний такт M1 NMI (5 T) не образует отдельного MREQ-цикла.
        self.tstates += 1;
        let pc = self.pc;
        self.push16_raw(bus, pc);
        self.pc = 0x0066;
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
            // DD/FD: каждый префикс — отдельный M1 (4 T, R+1); действует
            // последний из цепочки DD/FD. ED после них игнорирует префикс
            // по смыслу, CB после них — всегда DDCB/FDCB.
            0xDD | 0xFD => {
                let mut index = if op == 0xDD {
                    ix::Index::Ix
                } else {
                    ix::Index::Iy
                };
                loop {
                    let next = self.fetch_opcode(bus);
                    match next {
                        0xDD => index = ix::Index::Ix,
                        0xFD => index = ix::Index::Iy,
                        0xCB => {
                            ix::exec_ddcb(self, bus, index);
                            break;
                        }
                        0xED => {
                            let ed_op = self.fetch_opcode(bus);
                            ed::exec_ed(self, bus, ed_op);
                            break;
                        }
                        // SCF/CCF не зависят от индекса, но потребляют Q
                        // предыдущей инструкции (до цепочки префиксов).
                        0x37 | 0x3F => {
                            self.exec_main(bus, next, Some(index), prev_q);
                            break;
                        }
                        _ => {
                            ix::exec_indexed(self, bus, index, next);
                            break;
                        }
                    }
                }
            }
            _ => self.exec_main(bus, op, None, prev_q),
        }
    }

    /// Исполняет инструкцию основной страницы. `index = Some(..)` включает
    /// подстановки DD/FD: HL↔IX/IY, H/L↔IXH/IXL, (HL)↔(IX+d)/(IY+d).
    fn exec_main<B: Bus + ?Sized>(
        &mut self,
        bus: &mut B,
        op: u8,
        index: Option<ix::Index>,
        prev_q: bool,
    ) {
        match op {
            0x00 => {}
            // HALT: PC уже указывает на следующую инструкцию; idle-циклы в step.
            0x76 => {
                self.halted = true;
            }
            // DI / EI: EI взводит задержку, подавляющую INT на одну границу.
            0xF3 => {
                self.iff1 = false;
                self.iff2 = false;
            }
            0xFB => {
                self.iff1 = true;
                self.iff2 = true;
                self.ei_delay = true;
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
                let ctx = self.operand_ctx(bus, index, dst == 6 || src == 6);
                if ctx.mem.is_some() {
                    self.internal(bus, 5, self.pc.wrapping_sub(1));
                }
                let val = self.get_reg_ctx(bus, src, ctx);
                self.set_reg_ctx(bus, dst, val, ctx);
            }

            // LD r,n
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x3E => {
                let val = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.set_reg_ctx(bus, (op >> 3) & 7, val, OpCtx { index, mem: None });
            }
            // LD (HL),n / LD (IX+d),n
            0x36 => {
                let ctx = self.operand_ctx(bus, index, true);
                let val = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                if ctx.mem.is_some() {
                    self.internal(bus, 2, self.pc.wrapping_sub(1));
                }
                self.set_reg_ctx(bus, 6, val, ctx);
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

            // LD dd,nn (dd=HL под DD/FD — это IX/IY)
            0x01 | 0x11 | 0x21 | 0x31 => {
                let val = self.read_imm16(bus);
                self.write_pair((op >> 4) & 3, val, index);
            }
            // LD (nn),HL / LD HL,(nn) (под DD/FD — IX/IY)
            0x22 => {
                let addr = self.read_imm16(bus);
                let val = self.read_pair(2, index);
                let [hi, lo] = val.to_be_bytes();
                self.write_mem(bus, addr, lo);
                self.write_mem(bus, addr.wrapping_add(1), hi);
                self.wz = addr.wrapping_add(1);
            }
            0x2A => {
                let addr = self.read_imm16(bus);
                let lo = self.read_mem(bus, addr);
                let hi = self.read_mem(bus, addr.wrapping_add(1));
                self.write_pair(2, u16::from_le_bytes([lo, hi]), index);
                self.wz = addr.wrapping_add(1);
            }
            // LD SP,HL (под DD/FD — LD SP,IX/IY)
            0xF9 => {
                self.sp = self.read_pair(2, index);
                self.internal(bus, 2, self.ir());
            }

            // INC rr / DEC rr (rr=HL под DD/FD — IX/IY), 6 T (10 T с префиксом)
            0x03 | 0x0B | 0x13 | 0x1B | 0x23 | 0x2B | 0x33 | 0x3B => {
                let target = (op >> 4) & 3;
                let val = self.read_pair(target, index);
                let new = if op & 0x08 != 0 {
                    val.wrapping_sub(1)
                } else {
                    val.wrapping_add(1)
                };
                self.write_pair(target, new, index);
                self.internal(bus, 2, self.ir());
            }
            // ADD HL,ss (под DD/FD — ADD IX/IY,ss), 11 T (15 T с префиксом).
            // S,Z,P/V сохраняются, H/C — переносы битов 11/15, N=0,
            // X/Y — из старшего байта результата, WZ = старый HL/IX/IY + 1.
            0x09 | 0x19 | 0x29 | 0x39 => {
                let hl = self.read_pair(2, index);
                let ss = self.read_pair((op >> 4) & 3, index);
                let res = hl.wrapping_add(ss);
                let mut f = self.f & (FLAG_S | FLAG_Z | FLAG_PV);
                f |= ((res >> 8) as u8) & (FLAG_X | FLAG_Y);
                if u32::from(hl & 0x0FFF) + u32::from(ss & 0x0FFF) > 0x0FFF {
                    f |= FLAG_H;
                }
                if u32::from(hl) + u32::from(ss) > 0xFFFF {
                    f |= FLAG_C;
                }
                self.write_pair(2, res, index);
                self.f = f;
                self.q = true;
                self.wz = hl.wrapping_add(1);
                self.internal(bus, 7, self.ir());
            }

            // PUSH BC/DE/HL/AF (HL под DD/FD — IX/IY)
            0xC5 | 0xD5 | 0xE5 | 0xF5 => {
                let val = match op {
                    0xC5 => self.read_pair(0, index),
                    0xD5 => self.read_pair(1, index),
                    0xE5 => self.read_pair(2, index),
                    _ => u16::from_be_bytes([self.a, self.f]),
                };
                self.push16(bus, val, self.ir());
            }
            // POP BC/DE/HL/AF (HL под DD/FD — IX/IY; POP AF не затрагивается)
            0xC1 | 0xD1 | 0xE1 | 0xF1 => {
                let val = self.pop16(bus);
                match op {
                    0xC1 => self.write_pair(0, val, index),
                    0xD1 => self.write_pair(1, val, index),
                    0xE1 => self.write_pair(2, val, index),
                    _ => {
                        let [hi, lo] = val.to_be_bytes();
                        self.a = hi;
                        self.f = lo;
                    }
                }
            }

            // EX DE,HL (префикс DD/FD не меняет смысл)
            0xEB => {
                std::mem::swap(&mut self.d, &mut self.h);
                std::mem::swap(&mut self.e, &mut self.l);
            }
            // EX AF,AF'
            0x08 => {
                std::mem::swap(&mut self.a, &mut self.a_alt);
                std::mem::swap(&mut self.f, &mut self.f_alt);
            }
            // EXX (префикс DD/FD не меняет смысл)
            0xD9 => {
                std::mem::swap(&mut self.b, &mut self.b_alt);
                std::mem::swap(&mut self.c, &mut self.c_alt);
                std::mem::swap(&mut self.d, &mut self.d_alt);
                std::mem::swap(&mut self.e, &mut self.e_alt);
                std::mem::swap(&mut self.h, &mut self.h_alt);
                std::mem::swap(&mut self.l, &mut self.l_alt);
            }
            // EX (SP),HL (под DD/FD — EX (SP),IX/IY)
            // WZ = значение, прочитанное со стека (новый HL/IX/IY).
            0xE3 => {
                let sp = self.sp;
                let lo = self.read_mem(bus, sp);
                let hi = self.read_mem(bus, sp.wrapping_add(1));
                self.internal(bus, 1, sp.wrapping_add(1));
                let old = self.read_pair(2, index);
                let [h, l] = old.to_be_bytes();
                self.write_mem(bus, sp.wrapping_add(1), h);
                self.write_mem(bus, sp, l);
                let val = u16::from_le_bytes([lo, hi]);
                self.write_pair(2, val, index);
                self.internal(bus, 2, sp);
                self.wz = val;
            }

            // ALU A,r / ALU A,(HL) (под DD/FD — ALU A,(IX+d)/(IY+d))
            0x80..=0xBF => {
                let src = op & 7;
                let ctx = self.operand_ctx(bus, index, src == 6);
                if ctx.mem.is_some() {
                    self.internal(bus, 5, self.pc.wrapping_sub(1));
                }
                let val = self.get_reg_ctx(bus, src, ctx);
                self.alu_op((op >> 3) & 7, val);
            }
            // ALU A,n
            0xC6 | 0xCE | 0xD6 | 0xDE | 0xE6 | 0xEE | 0xF6 | 0xFE => {
                let val = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.alu_op((op >> 3) & 7, val);
            }
            // INC r / INC (HL) / INC (IX+d)
            op if op & 0xC7 == 0x04 => {
                let idx = (op >> 3) & 7;
                let ctx = self.operand_ctx(bus, index, idx == 6);
                if ctx.mem.is_some() {
                    self.internal(bus, 5, self.pc.wrapping_sub(1));
                }
                let val = self.get_reg_ctx(bus, idx, ctx);
                let (res, flags) = alu::inc8(val);
                if idx == 6 {
                    let addr = ctx
                        .mem
                        .unwrap_or_else(|| u16::from_be_bytes([self.h, self.l]));
                    self.internal(bus, 1, addr);
                }
                self.set_reg_ctx(bus, idx, res, ctx);
                self.f = (self.f & FLAG_C) | flags;
                self.q = true;
            }
            // DEC r / DEC (HL) / DEC (IX+d)
            op if op & 0xC7 == 0x05 => {
                let idx = (op >> 3) & 7;
                let ctx = self.operand_ctx(bus, index, idx == 6);
                if ctx.mem.is_some() {
                    self.internal(bus, 5, self.pc.wrapping_sub(1));
                }
                let val = self.get_reg_ctx(bus, idx, ctx);
                let (res, flags) = alu::dec8(val);
                if idx == 6 {
                    let addr = ctx
                        .mem
                        .unwrap_or_else(|| u16::from_be_bytes([self.h, self.l]));
                    self.internal(bus, 1, addr);
                }
                self.set_reg_ctx(bus, idx, res, ctx);
                self.f = (self.f & FLAG_C) | flags;
                self.q = true;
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
                    | FLAG_H
                    | FLAG_N
                    | (self.a & (FLAG_X | FLAG_Y));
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
            // JP (HL) (под DD/FD — JP (IX)/(IY))
            0xE9 => {
                self.pc = self.read_pair(2, index);
            }
            // JR e
            0x18 => {
                let e = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.internal(bus, 5, self.pc.wrapping_sub(1));
                self.pc = self.pc.wrapping_add(e as i8 as u16);
                self.wz = self.pc;
            }
            // JR cc,e
            0x20 | 0x28 | 0x30 | 0x38 => {
                let e = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                if self.cond((op >> 3) & 3) {
                    self.internal(bus, 5, self.pc.wrapping_sub(1));
                    self.pc = self.pc.wrapping_add(e as i8 as u16);
                    self.wz = self.pc;
                }
            }
            // DJNZ e
            0x10 => {
                self.internal(bus, 1, self.ir());
                let e = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.b = self.b.wrapping_sub(1);
                if self.b != 0 {
                    self.internal(bus, 5, self.pc.wrapping_sub(1));
                    self.pc = self.pc.wrapping_add(e as i8 as u16);
                    self.wz = self.pc;
                }
            }
            // CALL nn
            0xCD => {
                let nn = self.read_imm16(bus);
                self.wz = nn;
                self.push16(bus, self.pc, self.pc.wrapping_sub(1));
                self.pc = nn;
            }
            // CALL cc,nn
            0xC4 | 0xCC | 0xD4 | 0xDC | 0xE4 | 0xEC | 0xF4 | 0xFC => {
                let nn = self.read_imm16(bus);
                self.wz = nn;
                if self.cond((op >> 3) & 7) {
                    self.push16(bus, self.pc, self.pc.wrapping_sub(1));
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
                self.internal(bus, 1, self.ir());
                if self.cond((op >> 3) & 7) {
                    self.pc = self.pop16(bus);
                    self.wz = self.pc;
                }
            }
            // RST p
            0xC7 | 0xCF | 0xD7 | 0xDF | 0xE7 | 0xEF | 0xF7 | 0xFF => {
                self.push16(bus, self.pc, self.ir());
                self.pc = u16::from(op & 0x38);
                self.wz = self.pc;
            }

            // Все 256 опкодов основной страницы покрыты выше; CB/ED/DD/FD
            // перехватываются в execute до вызова exec_main.
            _ => unreachable!("opcode {op:#04x}"),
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
        if self.f & FLAG_H != 0 || (old_a & 0x0F) > 9 {
            correction |= 0x06;
        }
        let high = self.f & FLAG_C != 0 || old_a > 0x99;
        if high {
            correction |= 0x60;
        }
        let res = if n {
            old_a.wrapping_sub(correction)
        } else {
            old_a.wrapping_add(correction)
        };
        let mut f = self.f & FLAG_N;
        if res & FLAG_S != 0 {
            f |= FLAG_S;
        }
        if res == 0 {
            f |= FLAG_Z;
        }
        f |= res & (FLAG_X | FLAG_Y);
        if (old_a ^ res) & FLAG_H != 0 {
            f |= FLAG_H;
        }
        if alu::parity(res) {
            f |= FLAG_PV;
        }
        if high {
            f |= FLAG_C;
        }
        self.a = res;
        self.f = f;
        self.q = true;
    }

    /// Подготавливает контекст операнда: для индексной формы с (IX+d)/(IY+d)
    /// читает знаковый байт d сразу после опкода, вычисляет адрес и WZ.
    fn operand_ctx<B: Bus + ?Sized>(
        &mut self,
        bus: &mut B,
        index: Option<ix::Index>,
        uses_mem: bool,
    ) -> OpCtx {
        match (index, uses_mem) {
            (Some(ix), true) => {
                let d = self.read_mem(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                let addr = ix.pair(self).wrapping_add(d as i8 as i16 as u16);
                self.wz = addr;
                OpCtx {
                    index: Some(ix),
                    mem: Some(addr),
                }
            }
            _ => OpCtx { index, mem: None },
        }
    }

    fn read_imm16<B: Bus + ?Sized>(&mut self, bus: &mut B) -> u16 {
        let lo = self.read_mem(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        let hi = self.read_mem(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }

    fn push16<B: Bus + ?Sized>(&mut self, bus: &mut B, val: u16, contend_addr: u16) {
        self.internal(bus, 1, contend_addr);
        self.push16_raw(bus, val);
    }

    /// Две записи 16-битного значения в стек без internal-тактов (прерывания/NMI):
    /// старший байт по sp-1, младший по sp-2, затем sp -= 2.
    fn push16_raw<B: Bus + ?Sized>(&mut self, bus: &mut B, val: u16) {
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

    /// Чтение 16-битной пары rr: BC/DE/HL(IX/IY)/SP.
    fn read_pair(&self, idx: u8, index: Option<ix::Index>) -> u16 {
        match idx {
            0 => u16::from_be_bytes([self.b, self.c]),
            1 => u16::from_be_bytes([self.d, self.e]),
            2 => match index {
                Some(ix) => ix.pair(self),
                None => u16::from_be_bytes([self.h, self.l]),
            },
            _ => self.sp,
        }
    }

    /// Запись 16-битной пары rr: BC/DE/HL(IX/IY)/SP.
    fn write_pair(&mut self, idx: u8, val: u16, index: Option<ix::Index>) {
        let [hi, lo] = val.to_be_bytes();
        match idx {
            0 => {
                self.b = hi;
                self.c = lo;
            }
            1 => {
                self.d = hi;
                self.e = lo;
            }
            2 => match index {
                Some(ix) => ix.set_pair(self, val),
                None => {
                    self.h = hi;
                    self.l = lo;
                }
            },
            _ => self.sp = val,
        }
    }

    fn get_reg<B: Bus + ?Sized>(&mut self, bus: &mut B, idx: u8) -> u8 {
        self.get_reg_ctx(
            bus,
            idx,
            OpCtx {
                index: None,
                mem: None,
            },
        )
    }

    fn set_reg<B: Bus + ?Sized>(&mut self, bus: &mut B, idx: u8, val: u8) {
        self.set_reg_ctx(
            bus,
            idx,
            val,
            OpCtx {
                index: None,
                mem: None,
            },
        );
    }

    /// Чтение 8-битного операнда r с учётом индексного контекста:
    /// без обращения к памяти H/L — это IXH/IXL (IYH/IYL), а в форме
    /// с (IX+d)/(IY+d) H/L остаются обычными H/L.
    fn get_reg_ctx<B: Bus + ?Sized>(&mut self, bus: &mut B, idx: u8, ctx: OpCtx) -> u8 {
        match idx {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => match (ctx.index, ctx.mem) {
                (Some(ix), None) => ix.high(self),
                _ => self.h,
            },
            5 => match (ctx.index, ctx.mem) {
                (Some(ix), None) => ix.low(self),
                _ => self.l,
            },
            6 => {
                let addr = match ctx.mem {
                    Some(addr) => addr,
                    None => u16::from_be_bytes([self.h, self.l]),
                };
                self.read_mem(bus, addr)
            }
            7 => self.a,
            _ => unreachable!(),
        }
    }

    fn set_reg_ctx<B: Bus + ?Sized>(&mut self, bus: &mut B, idx: u8, val: u8, ctx: OpCtx) {
        match idx {
            0 => self.b = val,
            1 => self.c = val,
            2 => self.d = val,
            3 => self.e = val,
            4 => match (ctx.index, ctx.mem) {
                (Some(ix), None) => ix.set_high(self, val),
                _ => self.h = val,
            },
            5 => match (ctx.index, ctx.mem) {
                (Some(ix), None) => ix.set_low(self, val),
                _ => self.l = val,
            },
            6 => {
                let addr = match ctx.mem {
                    Some(addr) => addr,
                    None => u16::from_be_bytes([self.h, self.l]),
                };
                self.write_mem(bus, addr, val);
            }
            7 => self.a = val,
            _ => unreachable!(),
        }
    }

    fn fetch_opcode<B: Bus + ?Sized>(&mut self, bus: &mut B) -> u8 {
        let (op, wait) = bus.read_opcode(self.tstates, self.pc);
        self.inc_r();
        self.pc = self.pc.wrapping_add(1);
        self.tstates += 4 + u64::from(wait);
        op
    }

    /// Инкремент R по правилу M1-цикла: бит 7 сохраняется, младшие 7 бит считают.
    fn inc_r(&mut self) {
        self.r = (self.r & 0x80) | (self.r.wrapping_add(1) & 0x7F);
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

    fn internal<B: Bus + ?Sized>(&mut self, bus: &mut B, n: u64, addr: u16) {
        let wait = bus.contend_internal(self.tstates, addr, n as u32);
        self.tstates += n + u64::from(wait);
    }

    fn ir(&self) -> u16 {
        (u16::from(self.i) << 8) | u16::from(self.r)
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}
