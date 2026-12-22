/// Клавиша Spectrum в порядке развёртки матрицы построчно.
///
/// Варианты объявлены построчно: строка 0 — CapsShift, Z, X, C, V;
/// строка 1 — A, S, D, F, G; строка 2 — Q, W, E, R, T;
/// строка 3 — Num1..Num5; строка 4 — Num0, Num9, Num8, Num7, Num6;
/// строка 5 — P, O, I, U, Y; строка 6 — Enter, L, K, J, H;
/// строка 7 — Space, SymbolShift, M, N, B.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpectrumKey {
    CapsShift,
    Z,
    X,
    C,
    V,
    A,
    S,
    D,
    F,
    G,
    Q,
    W,
    E,
    R,
    T,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num0,
    Num9,
    Num8,
    Num7,
    Num6,
    P,
    O,
    I,
    U,
    Y,
    Enter,
    L,
    K,
    J,
    H,
    Space,
    SymbolShift,
    M,
    N,
    B,
}

impl SpectrumKey {
    /// Возвращает `(полуряд, бит)`: полуряд 0..7 соответствует A8..A15,
    /// бит 0..4 — разряд в полуряде.
    pub fn row_col(self) -> (usize, u8) {
        let idx = self as usize;
        (idx / 5, (idx % 5) as u8)
    }
}

/// Матрица клавиатуры 8x5 (по 5 бит в каждой из 8 строк).
pub struct Keyboard {
    rows: [u8; 8],
}

impl Keyboard {
    /// Создаёт матрицу со всеми отпущенными клавишами.
    pub fn new() -> Self {
        Self { rows: [0; 8] }
    }

    /// Устанавливает состояние клавиши (нажата/отпущена).
    pub fn set_key(&mut self, key: SpectrumKey, pressed: bool) {
        let (row, col) = key.row_col();
        let mask = 1u8 << col;
        if pressed {
            self.rows[row] |= mask;
        } else {
            self.rows[row] &= !mask;
        }
    }

    /// Возвращает `true`, если клавиша нажата.
    pub fn is_pressed(&self, key: SpectrumKey) -> bool {
        let (row, col) = key.row_col();
        self.rows[row] & (1u8 << col) != 0
    }

    /// Читает матрицу по старшему байту адреса порта.
    ///
    /// Биты 0..4 результата — И значений выбранных полурядов (0 = нажата),
    /// старшие биты равны нулю. Полуряд выбран, если соответствующий бит
    /// `high_byte` равен нулю.
    pub fn read(&self, high_byte: u8) -> u8 {
        let mut out = 0x1F;
        for (row, bits) in self.rows.iter().enumerate() {
            if high_byte & (1 << row) == 0 {
                out &= !bits;
            }
        }
        out & 0x1F
    }
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

/// Состояние Kempston-джойстика.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JoystickState {
    pub right: bool,
    pub left: bool,
    pub down: bool,
    pub up: bool,
    pub fire: bool,
}

impl JoystickState {
    /// Возвращает биты порта Kempston:
    /// bit0 right, bit1 left, bit2 down, bit3 up, bit4 fire.
    pub fn kempston_bits(self) -> u8 {
        let mut bits = 0;
        if self.right {
            bits |= 0x01;
        }
        if self.left {
            bits |= 0x02;
        }
        if self.down {
            bits |= 0x04;
        }
        if self.up {
            bits |= 0x08;
        }
        if self.fire {
            bits |= 0x10;
        }
        bits
    }
}

/// Проверяет, относится ли порт к Kempston-джойстику.
pub fn is_kempston_port(port: u16) -> bool {
    (port & 0x00E1) == 0x0001
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_positions_cover_all_40_keys() {
        assert_eq!(SpectrumKey::CapsShift.row_col(), (0, 0));
        assert_eq!(SpectrumKey::V.row_col(), (0, 4));
        assert_eq!(SpectrumKey::A.row_col(), (1, 0));
        assert_eq!(SpectrumKey::Q.row_col(), (2, 0));
        assert_eq!(SpectrumKey::Num1.row_col(), (3, 0));
        assert_eq!(SpectrumKey::Num5.row_col(), (3, 4));
        assert_eq!(SpectrumKey::Num0.row_col(), (4, 0));
        assert_eq!(SpectrumKey::Num6.row_col(), (4, 4));
        assert_eq!(SpectrumKey::P.row_col(), (5, 0));
        assert_eq!(SpectrumKey::Enter.row_col(), (6, 0));
        assert_eq!(SpectrumKey::Space.row_col(), (7, 0));
        assert_eq!(SpectrumKey::SymbolShift.row_col(), (7, 1));
        assert_eq!(SpectrumKey::B.row_col(), (7, 4));
        let mut seen = std::collections::HashSet::new();
        for k in [
            SpectrumKey::CapsShift,
            SpectrumKey::Z,
            SpectrumKey::X,
            SpectrumKey::C,
            SpectrumKey::V,
            SpectrumKey::A,
            SpectrumKey::S,
            SpectrumKey::D,
            SpectrumKey::F,
            SpectrumKey::G,
            SpectrumKey::Q,
            SpectrumKey::W,
            SpectrumKey::E,
            SpectrumKey::R,
            SpectrumKey::T,
            SpectrumKey::Num1,
            SpectrumKey::Num2,
            SpectrumKey::Num3,
            SpectrumKey::Num4,
            SpectrumKey::Num5,
            SpectrumKey::Num0,
            SpectrumKey::Num9,
            SpectrumKey::Num8,
            SpectrumKey::Num7,
            SpectrumKey::Num6,
            SpectrumKey::P,
            SpectrumKey::O,
            SpectrumKey::I,
            SpectrumKey::U,
            SpectrumKey::Y,
            SpectrumKey::Enter,
            SpectrumKey::L,
            SpectrumKey::K,
            SpectrumKey::J,
            SpectrumKey::H,
            SpectrumKey::Space,
            SpectrumKey::SymbolShift,
            SpectrumKey::M,
            SpectrumKey::N,
            SpectrumKey::B,
        ] {
            assert!(seen.insert(k.row_col()));
        }
        assert_eq!(seen.len(), 40);
    }

    #[test]
    fn keyboard_select_and_and() {
        let mut kb = Keyboard::new();
        assert_eq!(kb.read(0xFE), 0x1F); // строка 0, ничего не нажато
        kb.set_key(SpectrumKey::Z, true); // строка 0, бит 1 -> читается как 0
        assert!(kb.is_pressed(SpectrumKey::Z));
        assert_eq!(kb.read(0xFE), 0x1D);
        assert_eq!(kb.read(0xBF), 0x1F); // строка 6 не выбрана -> Z не виден
        kb.set_key(SpectrumKey::O, true); // строка 5, бит 1
        // Выбраны строки 0 (A8=0) и 5 (A13=0); Z и O оба на бите 1 -> 0x1D.
        assert_eq!(kb.read(0xDE), 0x1D);
        assert_eq!(kb.read(0xFF), 0x1F); // ни одна строка не выбрана
        kb.set_key(SpectrumKey::Z, false);
        assert!(!kb.is_pressed(SpectrumKey::Z));
        assert_eq!(kb.read(0xFE), 0x1F);
        kb.set_key(SpectrumKey::CapsShift, true); // строка 0, бит 0
        assert_eq!(kb.read(0xDE), 0x1C); // O (строка 5, бит 1) и CapsShift (бит 0)
    }

    #[test]
    fn kempston_bits_and_port_decode() {
        let mut j = JoystickState::default();
        assert_eq!(j.kempston_bits(), 0);
        j.right = true;
        assert_eq!(j.kempston_bits(), 0x01);
        j.left = true;
        j.down = true;
        j.up = true;
        j.fire = true;
        assert_eq!(j.kempston_bits(), 0x1F);
        assert!(is_kempston_port(0x001F));
        assert!(is_kempston_port(0x011F));
        assert!(!is_kempston_port(0x00FE));
        assert!(!is_kempston_port(0x00FF));
        assert!(!is_kempston_port(0x003F));
    }
}
