#[cfg(test)] pub mod test_support;
#[cfg(test)] mod tests;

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

    pub fn step(&mut self, bus: &mut impl Bus) {
        self.q = false;
        let op = self.fetch_opcode(bus);
        self.execute(op, bus);
    }

    pub fn request_nmi(&mut self) {
        self.nmi_pending = true;
    }

    fn execute(&mut self, op: u8, _bus: &mut impl Bus) {
        match op {
            0x00 => {}
            _ => unimplemented!("opcode {op:#04x}"),
        }
    }

    fn fetch_opcode(&mut self, bus: &mut impl Bus) -> u8 {
        let (op, wait) = bus.read_opcode(self.tstates, self.pc);
        self.r = (self.r & 0x80) | (self.r.wrapping_add(1) & 0x7F);
        self.pc = self.pc.wrapping_add(1);
        self.tstates += 4 + u64::from(wait);
        op
    }

    #[allow(dead_code)]
    fn read_mem(&mut self, bus: &mut impl Bus, addr: u16) -> u8 {
        let (val, wait) = bus.read_mem(self.tstates, addr);
        self.tstates += 3 + u64::from(wait);
        val
    }

    #[allow(dead_code)]
    fn write_mem(&mut self, bus: &mut impl Bus, addr: u16, val: u8) {
        let wait = bus.write_mem(self.tstates, addr, val);
        self.tstates += 3 + u64::from(wait);
    }

    #[allow(dead_code)]
    fn io_read(&mut self, bus: &mut impl Bus, port: u16) -> u8 {
        let (val, wait) = bus.io_read(self.tstates, port);
        self.tstates += 4 + u64::from(wait);
        val
    }

    #[allow(dead_code)]
    fn io_write(&mut self, bus: &mut impl Bus, port: u16, val: u8) {
        let wait = bus.io_write(self.tstates, port, val);
        self.tstates += 4 + u64::from(wait);
    }

    #[allow(dead_code)]
    fn internal(&mut self, n: u64) {
        self.tstates += n;
    }
}
