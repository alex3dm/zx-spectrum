#![forbid(unsafe_code)]

use std::process::ExitCode;

use zx_app::app;
use zx_app::args::{ParsedArgs, parse_args};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
