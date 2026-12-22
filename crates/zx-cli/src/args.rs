//! Разбор аргументов командной строки `zx-cli`.

use std::path::PathBuf;

/// Число кадров по умолчанию для команды `run`.
pub const DEFAULT_FRAMES: u64 = 50;

/// Параметры команды `run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunArgs {
    /// Путь к 16-КиБ ПЗУ.
    pub rom: PathBuf,
    /// Путь к ленте TAP/TZX.
    pub tape: Option<PathBuf>,
    /// Путь к снапшоту `.sna`/`.z80`.
    pub snapshot: Option<PathBuf>,
    /// Кадр, на котором запустить воспроизведение ленты.
    pub tape_play_frame: Option<u64>,
    /// Число кадров для выполнения.
    pub frames: u64,
    /// Путь к выходному PPM-снимку экрана.
    pub screenshot: Option<PathBuf>,
    /// Путь к скрипту клавиш.
    pub keys: Option<PathBuf>,
}

/// Разобранная команда CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    /// Вывести справку.
    Help,
    /// Выполнить прогон машины.
    Run(RunArgs),
}

/// Разбирает аргументы без имени программы.
pub fn parse_args(args: &[String]) -> Result<Cli, String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(Cli::Help);
    }
    let Some(command) = args.first() else {
        return Err("не указана команда; ожидается run".to_string());
    };
    if command != "run" {
        return Err(format!("неизвестная команда '{command}'; ожидается run"));
    }

    let mut rom: Option<PathBuf> = None;
    let mut tape: Option<PathBuf> = None;
    let mut snapshot: Option<PathBuf> = None;
    let mut tape_play_frame: Option<u64> = None;
    let mut frames: Option<u64> = None;
    let mut screenshot: Option<PathBuf> = None;
    let mut keys: Option<PathBuf> = None;

    let mut index = 1;
    while let Some(flag) = args.get(index).map(String::as_str) {
        index += 1;
        if !flag.starts_with('-') {
            return Err(format!("лишний аргумент '{flag}'"));
        }
        match flag {
            "--rom" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut rom, flag, PathBuf::from(value))?;
            }
            "--tape" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut tape, flag, PathBuf::from(value))?;
            }
            "--snapshot" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut snapshot, flag, PathBuf::from(value))?;
            }
            "--tape-play-frame" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut tape_play_frame, flag, parse_u64(flag, value)?)?;
            }
            "--frames" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut frames, flag, parse_u64(flag, value)?)?;
            }
            "--screenshot" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut screenshot, flag, PathBuf::from(value))?;
            }
            "--keys" => {
                let value = take_value(args, &mut index, flag)?;
                set_once(&mut keys, flag, PathBuf::from(value))?;
            }
            _ => return Err(format!("неизвестный флаг '{flag}'")),
        }
    }

    let Some(rom) = rom else {
        return Err("не указан обязательный флаг --rom".to_string());
    };
    if tape.is_some() && snapshot.is_some() {
        return Err("флаги --tape и --snapshot несовместимы".to_string());
    }
    if tape_play_frame.is_some() && tape.is_none() {
        return Err("флаг --tape-play-frame требует --tape".to_string());
    }
    Ok(Cli::Run(RunArgs {
        rom,
        tape,
        snapshot,
        tape_play_frame,
        frames: frames.unwrap_or(DEFAULT_FRAMES),
        screenshot,
        keys,
    }))
}

fn take_value<'a>(args: &'a [String], index: &mut usize, flag: &str) -> Result<&'a str, String> {
    match args.get(*index) {
        Some(value) if !value.starts_with("--") => {
            *index += 1;
            Ok(value.as_str())
        }
        _ => Err(format!("для флага {flag} не указано значение")),
    }
}

fn set_once<T>(slot: &mut Option<T>, flag: &str, value: T) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("флаг {flag} указан повторно"));
    }
    *slot = Some(value);
    Ok(())
}

fn parse_u64(flag: &str, value: &str) -> Result<u64, String> {
    value.parse::<u64>().map_err(|_| {
        format!(
            "некорректное значение флага {flag}: '{value}' (ожидается целое число не меньше нуля)"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_string()).collect()
    }

    #[test]
    fn parses_minimal_and_all_flags_with_defaults() {
        assert_eq!(DEFAULT_FRAMES, 50);

        let parsed = parse_args(&strings(&["run", "--rom", "rom.bin"]));
        assert_eq!(
            parsed,
            Ok(Cli::Run(RunArgs {
                rom: PathBuf::from("rom.bin"),
                tape: None,
                snapshot: None,
                tape_play_frame: None,
                frames: 50,
                screenshot: None,
                keys: None,
            }))
        );

        let parsed = parse_args(&strings(&[
            "run",
            "--keys",
            "keys.txt",
            "--frames",
            "380",
            "--screenshot",
            "out.ppm",
            "--tape",
            "game.tzx",
            "--tape-play-frame",
            "20",
            "--rom",
            "rom.bin",
        ]));
        assert_eq!(
            parsed,
            Ok(Cli::Run(RunArgs {
                rom: PathBuf::from("rom.bin"),
                tape: Some(PathBuf::from("game.tzx")),
                snapshot: None,
                tape_play_frame: Some(20),
                frames: 380,
                screenshot: Some(PathBuf::from("out.ppm")),
                keys: Some(PathBuf::from("keys.txt")),
            }))
        );

        let parsed = parse_args(&strings(&[
            "run",
            "--snapshot",
            "game.sna",
            "--rom",
            "rom.bin",
            "--frames",
            "0",
        ]));
        assert_eq!(
            parsed,
            Ok(Cli::Run(RunArgs {
                rom: PathBuf::from("rom.bin"),
                tape: None,
                snapshot: Some(PathBuf::from("game.sna")),
                tape_play_frame: None,
                frames: 0,
                screenshot: None,
                keys: None,
            }))
        );

        // Ноль для `--tape-play-frame` — допустимое значение.
        let parsed = parse_args(&strings(&[
            "run",
            "--rom",
            "rom.bin",
            "--tape",
            "a.tap",
            "--tape-play-frame",
            "0",
        ]));
        assert!(matches!(
            parsed,
            Ok(Cli::Run(RunArgs {
                tape_play_frame: Some(0),
                ..
            }))
        ));

        for help in [
            vec!["--help"],
            vec!["-h"],
            vec!["run", "--help"],
            vec!["run", "--rom", "rom.bin", "-h"],
        ] {
            assert_eq!(parse_args(&strings(&help)), Ok(Cli::Help), "help: {help:?}");
        }
    }

    #[test]
    fn rejects_bad_arguments() {
        let bad_cases: &[(&str, &[&str])] = &[
            ("пустые аргументы", &[]),
            ("нет команды run", &["--rom", "rom.bin"]),
            ("неизвестная команда", &["play", "--rom", "rom.bin"]),
            ("нет --rom", &["run"]),
            ("нет --rom с флагами", &["run", "--frames", "1"]),
            (
                "--tape и --snapshot вместе",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--tape",
                    "a.tap",
                    "--snapshot",
                    "a.sna",
                ],
            ),
            (
                "--tape-play-frame без --tape",
                &["run", "--rom", "rom.bin", "--tape-play-frame", "1"],
            ),
            (
                "--tape-play-frame без --tape, но со снапшотом",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--snapshot",
                    "a.sna",
                    "--tape-play-frame",
                    "1",
                ],
            ),
            (
                "--frames не число",
                &["run", "--rom", "rom.bin", "--frames", "abc"],
            ),
            (
                "--frames отрицательный",
                &["run", "--rom", "rom.bin", "--frames", "-1"],
            ),
            (
                "--frames дробный",
                &["run", "--rom", "rom.bin", "--frames", "1.5"],
            ),
            (
                "--tape-play-frame не число",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--tape",
                    "a.tap",
                    "--tape-play-frame",
                    "abc",
                ],
            ),
            (
                "--tape-play-frame отрицательный",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--tape",
                    "a.tap",
                    "--tape-play-frame",
                    "-1",
                ],
            ),
            (
                "неизвестный флаг",
                &["run", "--rom", "rom.bin", "--unknown"],
            ),
            (
                "неизвестный короткий флаг",
                &["run", "--rom", "rom.bin", "-x"],
            ),
            (
                "лишний позиционный аргумент",
                &["run", "--rom", "rom.bin", "extra"],
            ),
            (
                "дубль --frames",
                &["run", "--rom", "rom.bin", "--frames", "1", "--frames", "2"],
            ),
            ("дубль --rom", &["run", "--rom", "a.bin", "--rom", "b.bin"]),
            (
                "дубль --tape",
                &[
                    "run", "--rom", "rom.bin", "--tape", "a.tap", "--tape", "b.tap",
                ],
            ),
            (
                "дубль --screenshot",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--screenshot",
                    "a.ppm",
                    "--screenshot",
                    "b.ppm",
                ],
            ),
            (
                "дубль --keys",
                &[
                    "run", "--rom", "rom.bin", "--keys", "a.txt", "--keys", "b.txt",
                ],
            ),
            (
                "дубль --tape-play-frame",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--tape",
                    "a.tap",
                    "--tape-play-frame",
                    "1",
                    "--tape-play-frame",
                    "2",
                ],
            ),
            ("нет значения --rom", &["run", "--rom"]),
            (
                "нет значения --frames",
                &["run", "--rom", "rom.bin", "--frames"],
            ),
            (
                "нет значения --tape",
                &["run", "--rom", "rom.bin", "--tape"],
            ),
            (
                "нет значения --screenshot",
                &["run", "--rom", "rom.bin", "--screenshot"],
            ),
            (
                "нет значения --keys",
                &["run", "--rom", "rom.bin", "--keys"],
            ),
            (
                "нет значения --tape-play-frame",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--tape",
                    "a.tap",
                    "--tape-play-frame",
                ],
            ),
            (
                "значение похоже на флаг",
                &[
                    "run",
                    "--rom",
                    "rom.bin",
                    "--frames",
                    "--screenshot",
                    "out.ppm",
                ],
            ),
            (
                "значение --rom похоже на флаг",
                &["run", "--rom", "--tape", "a.tap"],
            ),
        ];

        for (label, args) in bad_cases {
            let result = parse_args(&strings(args));
            assert!(
                result.is_err(),
                "{label}: ожидалась ошибка, получено {result:?}"
            );
            let err = result.err().unwrap_or_default();
            assert!(!err.is_empty(), "{label}: пустой текст ошибки");
        }

        let err = parse_args(&strings(&["run", "--rom", "rom.bin", "--unknown"]))
            .err()
            .unwrap_or_default();
        assert!(err.contains("--unknown"), "ошибка без имени флага: {err}");
    }
}
