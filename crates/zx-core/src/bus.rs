pub trait Bus {
    /// M1-цикл выборки опкода, номинал 4 T. R инкрементирует CPU.
    fn read_opcode(&mut self, t: u64, addr: u16) -> (u8, u32);
    /// Чтение памяти, номинал 3 T.
    fn read_mem(&mut self, t: u64, addr: u16) -> (u8, u32);
    /// Запись памяти, номинал 3 T.
    fn write_mem(&mut self, t: u64, addr: u16, val: u8) -> u32;
    /// Чтение порта, номинал 4 T.
    fn io_read(&mut self, t: u64, port: u16) -> (u8, u32);
    /// Запись порта, номинал 4 T.
    fn io_write(&mut self, t: u64, port: u16, val: u8) -> u32;
    /// Цикл подтверждения прерывания (M1 с /IORQ), номинал 7 T.
    /// Возвращает байт шины данных (на 48K — 0xFF) и ожидания.
    fn int_ack(&mut self, t: u64) -> (u8, u32);
    /// Уровень /INT на границе инструкции в такте `t` (шина сама продвигает ULA до t).
    fn int_active(&mut self, t: u64) -> bool;
}
