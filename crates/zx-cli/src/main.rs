#![forbid(unsafe_code)]

//! Headless-утилита `zx-cli`: прогон ZX Spectrum 48K, скрипт клавиш и PPM.

mod args;
mod keys;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use zx_core::{Config, Machine, SnapshotFormat};

use args::{Cli, RunArgs, parse_args};
use keys::parse_key_script;

const FRAME_WIDTH: usize = 448;
const FRAME_HEIGHT: usize = 312;
const FRAME_PIXELS: usize = FRAME_WIDTH * FRAME_HEIGHT;
const PPM_HEADER: &[u8] = b"P6\n448 312\n255\n";

const USAGE: &str = "\
Использование:
  zx-cli run --rom <файл> [--tape <файл> [--tape-play-frame N] | --snapshot <файл>]
             [--frames N] [--screenshot <файл.ppm>] [--keys <файл>]
  zx-cli --help

Параметры:
  --rom <файл>            ПЗУ 16 КиБ (обязательно)
  --tape <файл>           лента TAP/TZX; вставляется на паузе
  --tape-play-frame N     нажать Play на кадре N (0-based, требуется --tape)
  --snapshot <файл>       снапшот .sna или .z80 (несовместим с --tape)
  --frames N              число кадров (по умолчанию 50)
  --screenshot <файл.ppm> сохранить последний кадр в PPM P6 448x312
  --keys <файл>           скрипт клавиш: <кадр> <KeyName> <down|up>
  -h, --help              показать эту справку
";

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "zx-cli: {err}");
            ExitCode::FAILURE
        }
    }
}

fn execute() -> Result<(), String> {
    let args = collect_args()?;
    match parse_args(&args)? {
        Cli::Help => print_help(),
        Cli::Run(run_args) => run(run_args),
    }
}

fn collect_args() -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    for (index, arg) in std::env::args_os().skip(1).enumerate() {
        match arg.into_string() {
            Ok(arg) => args.push(arg),
            Err(arg) => {
                return Err(format!(
                    "аргумент #{} не является корректной строкой UTF-8: {}",
                    index + 1,
                    arg.to_string_lossy()
                ));
            }
        }
    }
    Ok(args)
}

fn print_help() -> Result<(), String> {
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(USAGE.as_bytes())
        .map_err(|err| format!("не удалось вывести справку: {err}"))
}

fn run(args: RunArgs) -> Result<(), String> {
    let rom = read_bytes(&args.rom, "файл ПЗУ")?;
    let mut machine = Machine::new(&rom, Config::default())
        .map_err(|err| format!("не удалось создать машину: {err}"))?;

    if let Some(tape_path) = &args.tape {
        let tape = read_bytes(tape_path, "файл ленты")?;
        machine.load_tape(&tape).map_err(|err| {
            format!(
                "не удалось загрузить ленту '{}': {err}",
                tape_path.display()
            )
        })?;
    }

    if let Some(snapshot_path) = &args.snapshot {
        let format = snapshot_format(snapshot_path)?;
        let data = read_bytes(snapshot_path, "файл снапшота")?;
        machine.load_snapshot_as(&data, format).map_err(|err| {
            format!(
                "не удалось загрузить снапшот '{}': {err}",
                snapshot_path.display()
            )
        })?;
    }

    let events = match &args.keys {
        Some(keys_path) => {
            let text = fs::read_to_string(keys_path).map_err(|err| {
                format!(
                    "не удалось прочитать скрипт клавиш '{}': {err}",
                    keys_path.display()
                )
            })?;
            let mut events =
                parse_key_script(&text).map_err(|err| format!("{}: {err}", keys_path.display()))?;
            // Стабильная сортировка сохраняет порядок событий одного кадра.
            events.sort_by_key(|event| event.frame);
            events
        }
        None => Vec::new(),
    };

    let mut audio = Vec::new();
    let mut next_event = 0;
    for frame in 0..args.frames {
        while next_event < events.len() && events[next_event].frame == frame {
            let event = events[next_event];
            machine.set_key(event.key, event.pressed);
            next_event += 1;
        }
        if args.tape_play_frame == Some(frame) {
            machine.tape_play();
        }
        machine.run_frame();
        machine.take_audio(&mut audio);
        audio.clear();
    }

    if let Some(screenshot_path) = &args.screenshot {
        write_ppm(screenshot_path, machine.framebuffer())?;
    }
    Ok(())
}

fn read_bytes(path: &Path, description: &str) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|err| {
        format!(
            "не удалось прочитать {description} '{}': {err}",
            path.display()
        )
    })
}

fn snapshot_format(path: &Path) -> Result<SnapshotFormat, String> {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("sna") => Ok(SnapshotFormat::Sna),
        Some("z80") => Ok(SnapshotFormat::Z80),
        _ => Err(format!(
            "неподдерживаемый формат снапшота '{}': ожидается расширение .sna или .z80",
            path.display()
        )),
    }
}

fn write_ppm(path: &Path, framebuffer: &[u32]) -> Result<(), String> {
    let data = encode_ppm(framebuffer)?;
    fs::write(path, data)
        .map_err(|err| format!("не удалось записать PPM '{}': {err}", path.display()))
}

fn encode_ppm(framebuffer: &[u32]) -> Result<Vec<u8>, String> {
    if framebuffer.len() != FRAME_PIXELS {
        return Err(format!(
            "некорректный размер кадра: ожидается {FRAME_PIXELS} пикселей, получено {}",
            framebuffer.len()
        ));
    }
    let mut out = Vec::with_capacity(PPM_HEADER.len() + FRAME_PIXELS * 3);
    out.extend_from_slice(PPM_HEADER);
    for &pixel in framebuffer {
        out.push(((pixel >> 16) & 0xFF) as u8);
        out.push(((pixel >> 8) & 0xFF) as u8);
        out.push((pixel & 0xFF) as u8);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn ppm_header_and_pixels() {
        let mut framebuffer = vec![0u32; FRAME_PIXELS];
        framebuffer[0] = 0x0012_3456;
        framebuffer[1] = 0x00AB_CDEF;
        framebuffer[FRAME_PIXELS - 1] = 0x00FF_8040;
        let data = encode_ppm(&framebuffer).expect("закодировать PPM");
        assert_eq!(&data[..PPM_HEADER.len()], b"P6\n448 312\n255\n");
        assert_eq!(data.len(), PPM_HEADER.len() + FRAME_PIXELS * 3);
        assert_eq!(
            &data[PPM_HEADER.len()..PPM_HEADER.len() + 6],
            &[0x12, 0x34, 0x56, 0xAB, 0xCD, 0xEF]
        );
        let tail = data.len() - 3;
        assert_eq!(&data[tail..], &[0xFF, 0x80, 0x40]);
    }

    #[test]
    fn ppm_rejects_wrong_framebuffer_size() {
        let too_short = vec![0u32; FRAME_PIXELS - 1];
        assert!(encode_ppm(&too_short).is_err());
        let too_long = vec![0u32; FRAME_PIXELS + 1];
        assert!(encode_ppm(&too_long).is_err());
    }

    #[test]
    fn snapshot_format_by_extension() {
        assert_eq!(
            snapshot_format(Path::new("game.sna")),
            Ok(SnapshotFormat::Sna)
        );
        assert_eq!(
            snapshot_format(Path::new("dir/game.z80")),
            Ok(SnapshotFormat::Z80)
        );
        assert_eq!(
            snapshot_format(Path::new("dir/game.Z80")),
            Ok(SnapshotFormat::Z80)
        );
        assert!(snapshot_format(Path::new("game.xyz")).is_err());
        assert!(snapshot_format(Path::new("game")).is_err());
    }
}
