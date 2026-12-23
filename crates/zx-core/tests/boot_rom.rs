use std::path::PathBuf;
use zx_core::{Config, Machine};

fn rom_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../roms/48.rom")
}

#[test]
fn boots_real_48k_rom_to_basic() {
    let path = rom_path();
    let Ok(rom) = std::fs::read(&path) else {
        eprintln!("skipping boot test: {} not found", path.display());
        return;
    };
    assert_eq!(rom.len(), 16_384);
    let mut m = Machine::new(&rom, Config::default()).unwrap();
    for _ in 0..200 {
        m.run_frame();
    }
    // ROM дошёл до BASIC: прерывания включены, PC в ROM, экран отрисован
    assert!(m.cpu().iff1);
    assert_eq!(m.cpu().im, 1);
    assert!(m.cpu().pc < 0x4000);
    let screen_nonzero = (0x4000u16..0x5800).filter(|&a| m.peek_mem(a) != 0).count();
    assert!(
        screen_nonzero > 50,
        "экран пуст: {screen_nonzero} ненулевых байт"
    );
    let fb = m.framebuffer();
    let white = fb.iter().filter(|&&p| p == 0xD7D7D7).count();
    // Настоящий стартовый экран 48K — чёрный текст (© 1982 Sinclair Research
    // Ltd) на белом фоне (все атрибуты 0x38), поэтому иных цветов в экране нет.
    let black_in_screen: usize = (64..256)
        .map(|line| {
            let row = &fb[line * 448 + 96..line * 448 + 352];
            row.iter().filter(|&&p| p == 0x000000).count()
        })
        .sum();
    assert!(white > 20_000, "нет белого поля BASIC: {white}");
    assert!(
        black_in_screen > 100,
        "нет текста BASIC в экране: {black_in_screen} чёрных пикселей"
    );
    // аудио-буфер наполняется и опустошается
    let mut audio = Vec::new();
    m.take_audio(&mut audio);
    assert!(!audio.is_empty());
    let mut again = Vec::new();
    m.take_audio(&mut again);
    assert!(again.is_empty());
}
