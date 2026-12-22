use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_zx-cli");
const PPM_HEADER: &[u8] = b"P6\n448 312\n255\n";
const FRAME_WIDTH: usize = 448;
const FRAME_PIXELS: usize = FRAME_WIDTH * 312;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "zx-cli-test-{}-{}-{}-{}",
            std::process::id(),
            nanos,
            id,
            label
        ));
        fs::create_dir_all(&path).expect("создать временную папку");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn zero_rom() -> Vec<u8> {
    vec![0u8; 0x4000]
}

fn tzx_tone(pulse_len: u16, count: u16) -> Vec<u8> {
    let mut tzx = b"ZXTape!\x1A".to_vec();
    tzx.extend_from_slice(&[1, 20]);
    tzx.push(0x12);
    tzx.extend_from_slice(&pulse_len.to_le_bytes());
    tzx.extend_from_slice(&count.to_le_bytes());
    tzx
}

fn sna_with_border(border: u8) -> Vec<u8> {
    let mut data = vec![0u8; 27 + 0xC000];
    data[23..25].copy_from_slice(&0xFF00u16.to_le_bytes()); // SP
    data[25] = 1; // IM 1
    data[26] = border;
    data
}

fn z80_v1_with_border(border: u8) -> Vec<u8> {
    let mut data = vec![0u8; 30 + 0xC000];
    data[6..8].copy_from_slice(&0x8000u16.to_le_bytes()); // PC в ОЗУ
    data[8..10].copy_from_slice(&0x9000u16.to_le_bytes()); // SP
    data[12] = (border << 1) | 0x01; // бордюр, бит 7 R; без сжатия, 48K
    data[29] = 1; // IM 1
    data
}

fn keyboard_border_rom() -> Vec<u8> {
    let mut rom = zero_rom();
    // LD A,0xFE; IN A,(0xFE); AND 1; OUT (0xFE),A; JR $-8
    rom[..10].copy_from_slice(&[0x3E, 0xFE, 0xDB, 0xFE, 0xE6, 0x01, 0xD3, 0xFE, 0x18, 0xF8]);
    rom
}

fn assert_success(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label}: код выхода {:?}, stderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn assert_cli_error(label: &str, command: &mut Command) {
    let output = command.output().expect("запустить zx-cli");
    assert!(
        !output.status.success(),
        "{label}: ожидался ненулевой код выхода"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("zx-cli:"),
        "{label}: stderr без префикса zx-cli: {stderr}"
    );
    assert!(
        !stderr.contains("panicked"),
        "{label}: обнаружена паника: {stderr}"
    );
}

fn ppm_pixel(data: &[u8], index: usize) -> [u8; 3] {
    let start = PPM_HEADER.len() + index * 3;
    [data[start], data[start + 1], data[start + 2]]
}

#[test]
fn run_writes_ppm() {
    let dir = TempDir::new("run-writes-ppm");
    let rom = dir.path().join("rom.bin");
    let ppm = dir.path().join("out.ppm");
    fs::write(&rom, zero_rom()).expect("записать ROM");

    let output = Command::new(BIN)
        .arg("run")
        .arg("--rom")
        .arg(&rom)
        .args(["--frames", "1", "--screenshot"])
        .arg(&ppm)
        .output()
        .expect("запустить zx-cli");
    assert_success(&output, "run_writes_ppm");

    let data = fs::read(&ppm).expect("прочитать PPM");
    assert!(data.starts_with(PPM_HEADER), "заголовок PPM не совпал");
    assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
    assert_eq!(&data[PPM_HEADER.len()..PPM_HEADER.len() + 3], &[0, 0, 0]);
}

#[test]
fn run_with_tzx_tape_and_play_frame_succeeds() {
    let dir = TempDir::new("tzx-tape");
    let rom = dir.path().join("rom.bin");
    let tape = dir.path().join("tape.tzx");
    let ppm = dir.path().join("out.ppm");
    fs::write(&rom, zero_rom()).expect("записать ROM");
    fs::write(&tape, tzx_tone(100, 10)).expect("записать TZX");

    let output = Command::new(BIN)
        .arg("run")
        .arg("--rom")
        .arg(&rom)
        .args(["--frames", "1", "--tape"])
        .arg(&tape)
        .args(["--tape-play-frame", "0", "--screenshot"])
        .arg(&ppm)
        .output()
        .expect("запустить zx-cli");
    assert_success(&output, "run_with_tzx_tape_and_play_frame_succeeds");

    let data = fs::read(&ppm).expect("прочитать PPM");
    assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
}

#[test]
fn cli_errors_exit_nonzero_without_panic() {
    let dir = TempDir::new("errors");
    let rom = dir.path().join("rom.bin");
    fs::write(&rom, zero_rom()).expect("записать ROM");
    let bad_tape = dir.path().join("bad.tzx");
    fs::write(&bad_tape, b"not a tape").expect("записать битую ленту");
    let bad_snapshot = dir.path().join("file.xyz");
    fs::write(&bad_snapshot, [0u8; 32]).expect("записать неизвестный снапшот");
    let short_rom = dir.path().join("short.rom");
    fs::write(&short_rom, [0u8; 100]).expect("записать короткое ПЗУ");
    let bad_keys = dir.path().join("bad-keys.txt");
    fs::write(&bad_keys, "0 Nope down\n").expect("записать битый скрипт");
    let missing_rom = dir.path().join("missing.rom");
    let missing_keys = dir.path().join("missing-keys.txt");

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&missing_rom)
        .args(["--frames", "1"]);
    assert_cli_error("отсутствующий rom", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&rom)
        .arg("--tape")
        .arg(&bad_tape)
        .args(["--frames", "1"]);
    assert_cli_error("битая лента", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&rom)
        .arg("--tape")
        .arg(&bad_tape)
        .arg("--snapshot")
        .arg(&bad_snapshot);
    assert_cli_error("конфликт --tape и --snapshot", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&rom)
        .arg("--snapshot")
        .arg(&bad_snapshot)
        .args(["--frames", "1"]);
    assert_cli_error("неизвестный формат снапшота", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&rom)
        .arg("--keys")
        .arg(&missing_keys)
        .args(["--frames", "1"]);
    assert_cli_error("отсутствующий скрипт клавиш", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&rom)
        .args(["--frames", "abc"]);
    assert_cli_error("нечисловое число кадров", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&short_rom)
        .args(["--frames", "1"]);
    assert_cli_error("ПЗУ неверного размера", &mut cmd);

    let mut cmd = Command::new(BIN);
    cmd.args(["run", "--rom"])
        .arg(&rom)
        .arg("--keys")
        .arg(&bad_keys)
        .args(["--frames", "1"]);
    assert_cli_error("битый скрипт клавиш", &mut cmd);
}

#[test]
fn zero_frames_writes_blank_screenshot() {
    let dir = TempDir::new("zero-frames");
    let rom = dir.path().join("rom.bin");
    let ppm = dir.path().join("out.ppm");
    fs::write(&rom, zero_rom()).expect("записать ROM");

    let output = Command::new(BIN)
        .args(["run", "--rom"])
        .arg(&rom)
        .args(["--frames", "0", "--screenshot"])
        .arg(&ppm)
        .output()
        .expect("запустить zx-cli");
    assert_success(&output, "zero_frames");

    let data = fs::read(&ppm).expect("прочитать PPM");
    assert!(data.starts_with(PPM_HEADER), "заголовок PPM не совпал");
    assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
    assert!(
        data[PPM_HEADER.len()..].iter().all(|&byte| byte == 0),
        "стартовый кадр должен быть пустым (чёрным)"
    );
}

#[test]
fn help_prints_usage_and_exits_zero() {
    for args in [vec!["--help"], vec!["-h"], vec!["run", "--help"]] {
        let output = Command::new(BIN)
            .args(&args)
            .output()
            .expect("запустить zx-cli");
        assert!(
            output.status.success(),
            "help {args:?}: код выхода {:?}",
            output.status.code()
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("zx-cli run --rom"), "stdout: {stdout}");
        assert!(
            output.stderr.is_empty(),
            "help {args:?}: stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn run_with_keys_script_applies_input() {
    let dir = TempDir::new("keys");
    let rom = dir.path().join("rom.bin");
    fs::write(&rom, keyboard_border_rom()).expect("записать ROM");

    let pixel_index = 300 * FRAME_WIDTH + 224;
    let run_case = |name: &str, script: Option<&str>| -> Vec<u8> {
        let ppm = dir.path().join(format!("{name}.ppm"));
        let mut cmd = Command::new(BIN);
        cmd.args(["run", "--rom"])
            .arg(&rom)
            .args(["--frames", "2", "--screenshot"])
            .arg(&ppm);
        if let Some(script) = script {
            let keys_path = dir.path().join(format!("{name}.keys"));
            fs::write(&keys_path, script).expect("записать скрипт клавиш");
            cmd.arg("--keys").arg(&keys_path);
        }
        let output = cmd.output().expect("запустить zx-cli");
        assert_success(&output, name);
        let data = fs::read(&ppm).expect("прочитать PPM");
        assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
        data
    };

    // Без нажатой CapsShift читается бит 0 = 1 -> бордюр 1 (синий).
    let no_keys = run_case("none", None);
    assert_eq!(ppm_pixel(&no_keys, pixel_index), [0x00, 0x00, 0xD7]);

    // CapsShift удерживается оба кадра -> бит 0 = 0 -> бордюр 0 (чёрный).
    let held = run_case("held", Some("0 CapsShift down\n"));
    assert_eq!(ppm_pixel(&held, pixel_index), [0x00, 0x00, 0x00]);

    // Отпускание на кадре 1 возвращает бордюр 1 (синий).
    let released = run_case(
        "released",
        Some("# комментарий\n\n0 CapsShift down\n1 CapsShift up\n"),
    );
    assert_eq!(ppm_pixel(&released, pixel_index), [0x00, 0x00, 0xD7]);

    // Два события одного кадра применяются в порядке файла: последним идёт up.
    let ordered = run_case("ordered", Some("0 CapsShift down\n0 CapsShift up\n"));
    assert_eq!(ppm_pixel(&ordered, pixel_index), [0x00, 0x00, 0xD7]);
}

#[test]
fn run_with_snapshots_succeeds() {
    let dir = TempDir::new("snapshots");
    let rom = dir.path().join("rom.bin");
    fs::write(&rom, zero_rom()).expect("записать ROM");
    let pixel_index = 300 * FRAME_WIDTH + 224;

    let sna = dir.path().join("game.sna");
    fs::write(&sna, sna_with_border(2)).expect("записать SNA");
    let ppm_sna = dir.path().join("sna.ppm");
    let output = Command::new(BIN)
        .args(["run", "--rom"])
        .arg(&rom)
        .arg("--snapshot")
        .arg(&sna)
        .args(["--frames", "1", "--screenshot"])
        .arg(&ppm_sna)
        .output()
        .expect("запустить zx-cli");
    assert_success(&output, "sna");
    let data = fs::read(&ppm_sna).expect("прочитать PPM SNA");
    assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
    assert_eq!(ppm_pixel(&data, pixel_index), [0xD7, 0x00, 0x00]);

    let z80 = dir.path().join("game.z80");
    fs::write(&z80, z80_v1_with_border(1)).expect("записать Z80");
    let ppm_z80 = dir.path().join("z80.ppm");
    let output = Command::new(BIN)
        .args(["run", "--rom"])
        .arg(&rom)
        .arg("--snapshot")
        .arg(&z80)
        .args(["--frames", "1", "--screenshot"])
        .arg(&ppm_z80)
        .output()
        .expect("запустить zx-cli");
    assert_success(&output, "z80");
    let data = fs::read(&ppm_z80).expect("прочитать PPM Z80");
    assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
    assert_eq!(ppm_pixel(&data, pixel_index), [0x00, 0x00, 0xD7]);
}
