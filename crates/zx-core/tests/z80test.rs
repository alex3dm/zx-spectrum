use std::path::PathBuf;

use zx_core::input::SpectrumKey;
use zx_core::{Config, Machine};

fn rom_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../roms/48.rom")
}

fn tap_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/z80test")
        .join(format!("{name}.tap"))
}

/// Декодирует знакоместа экрана 32×24 по 8-байтовым глифам шрифта ПЗУ
/// (адрес 0x3D00, символы 0x20..=0x7F). Неизвестный глиф — `'?'`.
fn decode_screen(m: &Machine, rom: &[u8]) -> Vec<String> {
    let mut lines = Vec::with_capacity(24);
    for row in 0..24u16 {
        let mut line = String::with_capacity(32);
        for col in 0..32u16 {
            let mut glyph = [0u8; 8];
            for (scanline, byte) in glyph.iter_mut().enumerate() {
                let y = row * 8 + scanline as u16;
                let addr =
                    0x4000u16 | ((y & 0xC0) << 5) | ((y & 0x07) << 8) | ((y & 0x38) << 2) | col;
                *byte = m.peek_mem(addr);
            }
            let mut decoded = '?';
            for ch in 0x20u8..=0x7F {
                let offset = 0x3D00 + usize::from(ch - 0x20) * 8;
                if rom[offset..offset + 8] == glyph {
                    decoded = char::from(ch);
                    break;
                }
            }
            line.push(decoded);
        }
        lines.push(line);
    }
    lines
}

fn press_key(m: &mut Machine, key: SpectrumKey) {
    m.set_key(key, true);
    for _ in 0..4 {
        m.run_frame();
    }
    m.set_key(key, false);
    for _ in 0..4 {
        m.run_frame();
    }
}

fn load_and_run_tap(tap: &[u8], rom: &[u8]) -> Vec<String> {
    let mut m = Machine::new(rom, Config::default()).expect("создать машину 48K");
    m.load_tape(tap).expect("загрузить TAP");
    for _ in 0..300 {
        m.run_frame();
    }
    // Real 48K BASIC: J вводит ключевое слово LOAD, кавычка — SymbolShift+P
    // (нужны две кавычки: LOAD "").
    press_key(&mut m, SpectrumKey::J);
    m.set_key(SpectrumKey::SymbolShift, true);
    press_key(&mut m, SpectrumKey::P);
    press_key(&mut m, SpectrumKey::P);
    m.set_key(SpectrumKey::SymbolShift, false);
    press_key(&mut m, SpectrumKey::Enter);
    // 20 кадров из брифа + 28 кадров сдвига после сжатия ввода LOAD "":
    // лента стартует на кадре 380, синхронно с testdata/scripts/load.scr.
    for _ in 0..48 {
        m.run_frame();
    }
    m.tape_play();

    let mut frames = 0u64;
    loop {
        for _ in 0..10 {
            m.run_frame();
        }
        frames += 10;
        let screen = decode_screen(&m, rom);
        let text = screen.join("\n");
        if text.contains("all tests passed.") || text.contains("tests failed.") {
            return screen;
        }
        // ROM печатает "scroll?" при заполнении нижней части экрана и ждёт
        // любую клавишу (Space в этот момент трактуется как BREAK).
        if text.contains("scroll?") {
            press_key(&mut m, SpectrumKey::Enter);
            frames += 8;
        }
        if frames >= 1_000_000 {
            panic!("z80test timeout; screen:\n{text}");
        }
    }
}

fn run_z80test(name: &str) {
    let path = rom_path();
    let Ok(rom) = std::fs::read(&path) else {
        eprintln!("skipping z80test {name}: {} not found", path.display());
        return;
    };
    assert_eq!(rom.len(), 16_384);
    let tap_file = tap_path(name);
    let tap = std::fs::read(&tap_file)
        .unwrap_or_else(|err| panic!("не удалось прочитать {}: {err}", tap_file.display()));
    let screen = load_and_run_tap(&tap, &rom);
    let text = screen.join("\n");
    assert!(
        text.contains("all tests passed."),
        "{name}: ожидалось 'all tests passed.', экран:\n{text}"
    );
    assert!(
        !text.contains("tests failed."),
        "{name}: найдено 'tests failed.', экран:\n{text}"
    );
}

#[test]
#[ignore = "long: runs z80test TAP in release"]
fn z80doc_tap_all_tests_passed() {
    run_z80test("z80doc");
}

#[test]
#[ignore = "long: runs z80test TAP in release"]
fn z80full_tap_all_tests_passed() {
    run_z80test("z80full");
}

#[test]
#[ignore = "long: runs z80test TAP in release"]
fn z80flags_tap_all_tests_passed() {
    run_z80test("z80flags");
}

#[test]
#[ignore = "long: runs z80test TAP in release"]
fn z80docflags_tap_all_tests_passed() {
    run_z80test("z80docflags");
}

#[test]
#[ignore = "long: runs z80test TAP in release"]
fn z80ccf_tap_all_tests_passed() {
    run_z80test("z80ccf");
}

#[test]
#[ignore = "long: runs z80test TAP in release"]
fn z80memptr_tap_all_tests_passed() {
    run_z80test("z80memptr");
}
