use crate::bus::Bus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Fetch,
    Read,
    Write,
    In,
    Out,
    IntAck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub t: u64,
    pub kind: Kind,
    pub addr: u16,
    pub value: u8,
    pub wait: u32,
}

pub struct TestBus {
    pub mem: Vec<u8>,   // 65536 байт, нули
    pub io_in: Vec<u8>, // 65536 байт, нули
    pub log: Vec<Access>,
    pub wait: u32,                    // ожидания, добавляемые к каждому обращению (0)
    pub int_windows: Vec<(u64, u64)>, // полуинтервалы [from, to), где /INT активен
    pub int_ack_byte: u8,             // байт шины в int_ack (0xFF)
    pub int_polls: Vec<u64>,          // такты, в которые CPU вызвал int_active
}

impl TestBus {
    pub fn new() -> Self {
        Self {
            mem: vec![0; 65536],
            io_in: vec![0; 65536],
            log: Vec::new(),
            wait: 0,
            int_windows: Vec::new(),
            int_ack_byte: 0xFF,
            int_polls: Vec::new(),
        }
    }
}

impl Default for TestBus {
    fn default() -> Self {
        Self::new()
    }
}

impl Bus for TestBus {
    fn read_opcode(&mut self, t: u64, addr: u16) -> (u8, u32) {
        let value = self.mem[addr as usize];
        self.log.push(Access {
            t,
            kind: Kind::Fetch,
            addr,
            value,
            wait: self.wait,
        });
        (value, self.wait)
    }

    fn read_mem(&mut self, t: u64, addr: u16) -> (u8, u32) {
        let value = self.mem[addr as usize];
        self.log.push(Access {
            t,
            kind: Kind::Read,
            addr,
            value,
            wait: self.wait,
        });
        (value, self.wait)
    }

    fn write_mem(&mut self, t: u64, addr: u16, val: u8) -> u32 {
        self.mem[addr as usize] = val;
        self.log.push(Access {
            t,
            kind: Kind::Write,
            addr,
            value: val,
            wait: self.wait,
        });
        self.wait
    }

    fn io_read(&mut self, t: u64, port: u16) -> (u8, u32) {
        let value = self.io_in[port as usize];
        self.log.push(Access {
            t,
            kind: Kind::In,
            addr: port,
            value,
            wait: self.wait,
        });
        (value, self.wait)
    }

    fn io_write(&mut self, t: u64, port: u16, val: u8) -> u32 {
        self.log.push(Access {
            t,
            kind: Kind::Out,
            addr: port,
            value: val,
            wait: self.wait,
        });
        self.wait
    }

    fn int_ack(&mut self, t: u64) -> (u8, u32) {
        let value = self.int_ack_byte;
        self.log.push(Access {
            t,
            kind: Kind::IntAck,
            addr: 0,
            value,
            wait: self.wait,
        });
        (value, self.wait)
    }

    fn int_active(&mut self, t: u64) -> bool {
        self.int_polls.push(t);
        self.int_windows
            .iter()
            .any(|&(from, to)| (from..to).contains(&t))
    }
}
