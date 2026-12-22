//! Разбор аргументов командной строки `zx-spectrum`.

use std::path::PathBuf;

const DEFAULT_ROM: &str = "roms/48.rom";

/// Параметры запуска приложения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppArgs {
    /// Путь к 16-КиБ ПЗУ.
    pub rom: PathBuf,
    /// Опциональный файл ленты или снапшота.
    pub file: Option<PathBuf>,
}

/// Результат разбора аргументов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedArgs {
    /// Вывести справку и завершиться с кодом 0.
    Help,
    /// Запустить приложение с параметрами.
    Run(AppArgs),
}

/// Разбирает аргументы без имени программы.
pub fn parse_args(args: &[String]) -> Result<ParsedArgs, String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(ParsedArgs::Help);
    }
    let mut rom: Option<PathBuf> = None;
    let mut file: Option<PathBuf> = None;
    let mut index = 0;
    while let Some(arg) = args.get(index).map(String::as_str) {
        index += 1;
        match arg {
            "--rom" => {
                let value = match args.get(index) {
                    Some(value) if !value.starts_with('-') => value,
                    _ => return Err("для флага --rom не указано значение".to_string()),
                };
                index += 1;
                if rom.is_some() {
                    return Err("флаг --rom указан повторно".to_string());
                }
                rom = Some(PathBuf::from(value));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("неизвестный флаг '{flag}'"));
            }
            path => {
                if file.is_some() {
                    return Err(format!("лишний аргумент '{path}'"));
                }
                file = Some(PathBuf::from(path));
            }
        }
    }
    Ok(ParsedArgs::Run(AppArgs {
        rom: rom.unwrap_or_else(|| PathBuf::from(DEFAULT_ROM)),
        file,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_string()).collect()
    }

    #[test]
    fn default_and_full_args() {
        assert_eq!(
            parse_args(&strings(&[])),
            Ok(ParsedArgs::Run(AppArgs {
                rom: PathBuf::from("roms/48.rom"),
                file: None,
            }))
        );
        assert_eq!(
            parse_args(&strings(&["--rom", "custom.rom"])),
            Ok(ParsedArgs::Run(AppArgs {
                rom: PathBuf::from("custom.rom"),
                file: None,
            }))
        );
        assert_eq!(
            parse_args(&strings(&["game.tap", "--rom", "r"])),
            Ok(ParsedArgs::Run(AppArgs {
                rom: PathBuf::from("r"),
                file: Some(PathBuf::from("game.tap")),
            }))
        );
        assert_eq!(
            parse_args(&strings(&["--rom", "r", "game.tap"])),
            Ok(ParsedArgs::Run(AppArgs {
                rom: PathBuf::from("r"),
                file: Some(PathBuf::from("game.tap")),
            }))
        );
        assert_eq!(
            parse_args(&strings(&["game.tap"])),
            Ok(ParsedArgs::Run(AppArgs {
                rom: PathBuf::from("roms/48.rom"),
                file: Some(PathBuf::from("game.tap")),
            }))
        );

        assert_eq!(parse_args(&strings(&["--help"])), Ok(ParsedArgs::Help));
        assert_eq!(parse_args(&strings(&["-h"])), Ok(ParsedArgs::Help));
        assert_eq!(
            parse_args(&strings(&["--rom", "x", "--help"])),
            Ok(ParsedArgs::Help)
        );
        assert_eq!(
            parse_args(&strings(&["game.tap", "-h"])),
            Ok(ParsedArgs::Help)
        );
    }

    #[test]
    fn arg_errors() {
        let err = parse_args(&strings(&["--rom"])).unwrap_err();
        assert!(err.contains("не указано значение"), "{err}");

        let err = parse_args(&strings(&["--rom", "a", "--rom", "b"])).unwrap_err();
        assert!(err.contains("повторно"), "{err}");

        let err = parse_args(&strings(&["--nope"])).unwrap_err();
        assert!(err.contains("неизвестный флаг '--nope'"), "{err}");

        let err = parse_args(&strings(&["a", "b"])).unwrap_err();
        assert!(err.contains("лишний аргумент 'b'"), "{err}");

        let err = parse_args(&strings(&["--rom", "--foo"])).unwrap_err();
        assert!(err.contains("не указано значение"), "{err}");

        let err = parse_args(&strings(&["--rom", "-x"])).unwrap_err();
        assert!(err.contains("не указано значение"), "{err}");
    }
}
