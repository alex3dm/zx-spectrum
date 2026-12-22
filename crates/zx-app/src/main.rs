#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::process::ExitCode;

use zx_app::app;
use zx_app::args::{ParsedArgs, parse_args};

fn main() -> ExitCode {
    let args = match collect_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("zx-spectrum: {err}");
            return ExitCode::from(1);
        }
    };
    match parse_args(&args) {
        Ok(ParsedArgs::Help) => {
            print_usage();
            ExitCode::SUCCESS
        }
        Ok(ParsedArgs::Run(args)) => match app::run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("zx-spectrum: {err}");
                ExitCode::from(1)
            }
        },
        Err(err) => {
            eprintln!("zx-spectrum: {err}");
            ExitCode::from(1)
        }
    }
}

fn collect_args() -> Result<Vec<String>, String> {
    collect_args_from(std::env::args_os().skip(1))
}

fn collect_args_from<I>(args: I) -> Result<Vec<String>, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut result = Vec::new();
    for (index, arg) in args.into_iter().enumerate() {
        match arg.into_string() {
            Ok(arg) => result.push(arg),
            Err(arg) => {
                return Err(format!(
                    "аргумент #{} не является корректной строкой UTF-8: {}",
                    index + 1,
                    arg.to_string_lossy()
                ));
            }
        }
    }
    Ok(result)
}

fn print_usage() {
    println!("Использование: zx-spectrum [--rom <path>] [file]");
    println!();
    println!("  --rom <path>  путь к 16-КиБ ПЗУ (по умолчанию roms/48.rom)");
    println!("  file          опциональный файл .tap, .tzx, .sna или .z80");
    println!();
    println!("Управление:");
    println!("  стрелки       Kempston-джойстик и Num5..Num8");
    println!("  Space         Space и Kempston fire");
    println!("  Tab (удерж.)  турбо");
    println!("  F11           полноэкранный режим");
    println!("  Super+O       открыть файл");
    println!("  Super+R       сброс");
    println!("  Super+P       пуск/пауза ленты");
    println!("  Super+←       перемотка ленты в начало");
    println!("  Super+Ctrl+F  полноэкранный режим");
    println!("  перетаскивание файла в окно — загрузка .tap/.tzx/.sna/.z80");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_args_accepts_utf8_and_rejects_non_utf8() {
        let args = vec![OsString::from("--rom"), OsString::from("roms/48.rom")];
        assert_eq!(
            collect_args_from(args),
            Ok(vec!["--rom".to_string(), "roms/48.rom".to_string()])
        );

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let bad = OsString::from_vec(vec![b'g', b'a', b'm', b'e', 0xFF]);
            let err = collect_args_from(vec![OsString::from("--rom"), bad]).unwrap_err();
            assert!(err.contains("аргумент #2"), "{err}");
            assert!(
                err.contains("не является корректной строкой UTF-8"),
                "{err}"
            );
        }
    }
}
