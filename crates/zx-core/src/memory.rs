/// Размер ПЗУ Spectrum 48K.
pub const ROM_SIZE: usize = 0x4000;
/// Размер ОЗУ Spectrum 48K.
pub const RAM_SIZE: usize = 0xC000;

/// Память Spectrum 48K: ПЗУ 0x0000..0x3FFF и ОЗУ 0x4000..0xFFFF.
pub struct Memory {
    rom: [u8; ROM_SIZE],
    ram: [u8; RAM_SIZE],
}

impl Memory {
    /// Создаёт память с копией переданного ПЗУ и ОЗУ, заполненной нулями.
    pub fn new(rom: &[u8; ROM_SIZE]) -> Self {
        Self {
            rom: *rom,
            ram: [0; RAM_SIZE],
        }
    }

    /// Читает байт по адресу `addr`.
    pub fn read(&self, addr: u16) -> u8 {
        if addr < 0x4000 {
            self.rom[addr as usize]
        } else {
            self.ram[addr as usize - 0x4000]
        }
    }

    /// Возвращает ПЗУ машины.
    pub fn rom(&self) -> &[u8; ROM_SIZE] {
        &self.rom
    }

    /// Заменяет содержимое ОЗУ целиком.
    pub fn load_ram(&mut self, ram: &[u8; RAM_SIZE]) {
        self.ram = *ram;
    }

    /// Записывает байт в ОЗУ; запись в ПЗУ (`addr < 0x4000`) игнорируется.
    pub fn write(&mut self, addr: u16, val: u8) {
        if addr >= 0x4000 {
            self.ram[addr as usize - 0x4000] = val;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rom_ram_mapping_and_write_protection() {
        let mut rom = [0u8; ROM_SIZE];
        rom[0] = 0xF3;
        rom[0x3FFF] = 0xAA;
        let mut m = Memory::new(&rom);
        assert_eq!(m.read(0x0000), 0xF3);
        assert_eq!(m.read(0x3FFF), 0xAA);
        m.write(0x0000, 0x00);
        m.write(0x3FFF, 0x55);
        assert_eq!(m.read(0x0000), 0xF3); // ROM защищён от записи
        assert_eq!(m.read(0x3FFF), 0xAA);
        m.write(0x4000, 0x12);
        m.write(0xFFFF, 0x34);
        m.write(0x8000, 0x56);
        assert_eq!(
            (m.read(0x4000), m.read(0xFFFF), m.read(0x8000)),
            (0x12, 0x34, 0x56)
        );
        assert_eq!(m.read(0x5555), 0x00); // RAM инициализирована нулями
    }
}
