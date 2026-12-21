use super::{FLAG_C, FLAG_H, FLAG_N, FLAG_PV, FLAG_S, FLAG_X, FLAG_Y, FLAG_Z};

pub(super) fn add8(a: u8, b: u8, carry: bool) -> (u8, u8) {
    let cin = u8::from(carry);
    let res = a.wrapping_add(b).wrapping_add(cin);
    let mut f = 0u8;
    if res & FLAG_S != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    f |= res & (FLAG_X | FLAG_Y);
    if u16::from(a & 0x0F) + u16::from(b & 0x0F) + u16::from(cin) > 0x0F {
        f |= FLAG_H;
    }
    if u16::from(a) + u16::from(b) + u16::from(cin) > 0xFF {
        f |= FLAG_C;
    }
    if (!(a ^ b) & (a ^ res) & FLAG_S) != 0 {
        f |= FLAG_PV;
    }
    (res, f)
}

pub(super) fn sub8(a: u8, b: u8, borrow: bool) -> (u8, u8) {
    let bin = u8::from(borrow);
    let res = a.wrapping_sub(b).wrapping_sub(bin);
    let mut f = FLAG_N;
    if res & FLAG_S != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    f |= res & (FLAG_X | FLAG_Y);
    if u16::from(a & 0x0F) < u16::from(b & 0x0F) + u16::from(bin) {
        f |= FLAG_H;
    }
    if u16::from(a) < u16::from(b) + u16::from(bin) {
        f |= FLAG_C;
    }
    if ((a ^ b) & (a ^ res) & FLAG_S) != 0 {
        f |= FLAG_PV;
    }
    (res, f)
}

fn logic_flags(res: u8, half_carry: bool) -> u8 {
    let mut f = res & (FLAG_X | FLAG_Y);
    if half_carry {
        f |= FLAG_H;
    }
    if res & FLAG_S != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    if parity(res) {
        f |= FLAG_PV;
    }
    f
}

pub(super) fn and8(a: u8, b: u8) -> (u8, u8) {
    let res = a & b;
    (res, logic_flags(res, true))
}

pub(super) fn or8(a: u8, b: u8) -> (u8, u8) {
    let res = a | b;
    (res, logic_flags(res, false))
}

pub(super) fn xor8(a: u8, b: u8) -> (u8, u8) {
    let res = a ^ b;
    (res, logic_flags(res, false))
}

pub(super) fn inc8(v: u8) -> (u8, u8) {
    let res = v.wrapping_add(1);
    let mut f = res & (FLAG_X | FLAG_Y);
    if res & FLAG_S != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    if v & 0x0F == 0x0F {
        f |= FLAG_H;
    }
    if v == 0x7F {
        f |= FLAG_PV;
    }
    (res, f)
}

pub(super) fn dec8(v: u8) -> (u8, u8) {
    let res = v.wrapping_sub(1);
    let mut f = FLAG_N | (res & (FLAG_X | FLAG_Y));
    if res & FLAG_S != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    if v & 0x0F == 0 {
        f |= FLAG_H;
    }
    if v == 0x80 {
        f |= FLAG_PV;
    }
    (res, f)
}

pub(super) fn parity(v: u8) -> bool {
    v.count_ones() & 1 == 0
}

#[derive(Clone, Copy)]
pub(super) enum Rot {
    Rlc,
    Rrc,
    Rl,
    Rr,
    Sla,
    Sra,
    Sll,
    Srl,
}

/// Вращение/сдвиг `v`; `carry_in` используется только для `Rot::Rl` и
/// `Rot::Rr`, остальные виды его игнорируют.
pub(super) fn rotate(kind: Rot, v: u8, carry_in: bool) -> (u8, u8) {
    let (res, carry) = match kind {
        Rot::Rlc => {
            let c = v >> 7;
            ((v << 1) | c, c != 0)
        }
        Rot::Rrc => {
            let c = v & 1;
            ((v >> 1) | (c << 7), c != 0)
        }
        Rot::Rl => {
            let c = v >> 7;
            ((v << 1) | u8::from(carry_in), c != 0)
        }
        Rot::Rr => {
            let c = v & 1;
            ((v >> 1) | (u8::from(carry_in) << 7), c != 0)
        }
        Rot::Sla => (v << 1, v & 0x80 != 0),
        Rot::Sra => ((v >> 1) | (v & 0x80), v & 1 != 0),
        Rot::Sll => ((v << 1) | 1, v & 0x80 != 0),
        Rot::Srl => (v >> 1, v & 1 != 0),
    };
    let mut f = res & (FLAG_X | FLAG_Y);
    if res & FLAG_S != 0 {
        f |= FLAG_S;
    }
    if res == 0 {
        f |= FLAG_Z;
    }
    if parity(res) {
        f |= FLAG_PV;
    }
    if carry {
        f |= FLAG_C;
    }
    (res, f)
}

pub(super) fn bit_flags(value: u8, bit: u8, xy_from: u8, old_f: u8) -> u8 {
    (old_f & FLAG_C)
        | FLAG_H
        | (xy_from & (FLAG_X | FLAG_Y))
        | if value & (1u8 << bit) == 0 {
            FLAG_Z | FLAG_PV
        } else {
            0
        }
        | if bit == 7 && value & 0x80 != 0 {
            FLAG_S
        } else {
            0
        }
}
