//! Разбор скрипта клавиш `<кадр> <KeyName> <down|up>`.

use zx_core::input::SpectrumKey;

/// Событие нажатия или отпускания клавиши на кадре.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// Номер кадра (0-based), перед которым применяется событие.
    pub frame: u64,
    /// Клавиша Spectrum.
    pub key: SpectrumKey,
    /// `true` — нажатие, `false` — отпускание.
    pub pressed: bool,
}

/// Разбирает текст скрипта клавиш.
///
/// Пустые строки и строки, начинающиеся с `#`, пропускаются. Номера строк в
/// сообщениях об ошибках начинаются с единицы и учитывают все строки текста.
pub fn parse_key_script(text: &str) -> Result<Vec<KeyEvent>, String> {
    let mut events = Vec::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line_no = index + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(frame_part) = parts.next() else {
            continue;
        };
        let Some(key_part) = parts.next() else {
            return Err(format!(
                "строка {line_no}: ожидается '<кадр> <KeyName> <down|up>'"
            ));
        };
        let Some(state_part) = parts.next() else {
            return Err(format!(
                "строка {line_no}: ожидается '<кадр> <KeyName> <down|up>'"
            ));
        };
        if parts.next().is_some() {
            return Err(format!(
                "строка {line_no}: лишние токены (ожидается '<кадр> <KeyName> <down|up>')"
            ));
        }
        let frame = frame_part
            .parse::<u64>()
            .map_err(|_| format!("строка {line_no}: некорректный номер кадра '{frame_part}'"))?;
        let Some(key) = parse_key_name(key_part) else {
            return Err(format!(
                "строка {line_no}: неизвестная клавиша '{key_part}'"
            ));
        };
        let pressed = match state_part {
            "down" => true,
            "up" => false,
            other => {
                return Err(format!(
                    "строка {line_no}: неизвестное состояние '{other}' (ожидается down или up)"
                ));
            }
        };
        events.push(KeyEvent {
            frame,
            key,
            pressed,
        });
    }
    Ok(events)
}

fn parse_key_name(name: &str) -> Option<SpectrumKey> {
    Some(match name {
        "CapsShift" => SpectrumKey::CapsShift,
        "Z" => SpectrumKey::Z,
        "X" => SpectrumKey::X,
        "C" => SpectrumKey::C,
        "V" => SpectrumKey::V,
        "A" => SpectrumKey::A,
        "S" => SpectrumKey::S,
        "D" => SpectrumKey::D,
        "F" => SpectrumKey::F,
        "G" => SpectrumKey::G,
        "Q" => SpectrumKey::Q,
        "W" => SpectrumKey::W,
        "E" => SpectrumKey::E,
        "R" => SpectrumKey::R,
        "T" => SpectrumKey::T,
        "Num1" => SpectrumKey::Num1,
        "Num2" => SpectrumKey::Num2,
        "Num3" => SpectrumKey::Num3,
        "Num4" => SpectrumKey::Num4,
        "Num5" => SpectrumKey::Num5,
        "Num0" => SpectrumKey::Num0,
        "Num9" => SpectrumKey::Num9,
        "Num8" => SpectrumKey::Num8,
        "Num7" => SpectrumKey::Num7,
        "Num6" => SpectrumKey::Num6,
        "P" => SpectrumKey::P,
        "O" => SpectrumKey::O,
        "I" => SpectrumKey::I,
        "U" => SpectrumKey::U,
        "Y" => SpectrumKey::Y,
        "Enter" => SpectrumKey::Enter,
        "L" => SpectrumKey::L,
        "K" => SpectrumKey::K,
        "J" => SpectrumKey::J,
        "H" => SpectrumKey::H,
        "Space" => SpectrumKey::Space,
        "SymbolShift" => SpectrumKey::SymbolShift,
        "M" => SpectrumKey::M,
        "N" => SpectrumKey::N,
        "B" => SpectrumKey::B,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_key_script_comments_and_events() {
        let script = "# c\n300 L down\n304 L up\n380 Space down\n380 SymbolShift down\n";
        let events = parse_key_script(script).expect("разобрать скрипт");
        assert_eq!(
            events,
            vec![
                KeyEvent {
                    frame: 300,
                    key: SpectrumKey::L,
                    pressed: true,
                },
                KeyEvent {
                    frame: 304,
                    key: SpectrumKey::L,
                    pressed: false,
                },
                KeyEvent {
                    frame: 380,
                    key: SpectrumKey::Space,
                    pressed: true,
                },
                KeyEvent {
                    frame: 380,
                    key: SpectrumKey::SymbolShift,
                    pressed: true,
                },
            ]
        );

        // Пустые строки, пробелы и комментарии с отступом игнорируются.
        let script = "\n   # комментарий\n   \n0 Enter down\r\n1 Num0 up\n";
        let events = parse_key_script(script).expect("разобрать скрипт с пустыми строками");
        assert_eq!(
            events,
            vec![
                KeyEvent {
                    frame: 0,
                    key: SpectrumKey::Enter,
                    pressed: true,
                },
                KeyEvent {
                    frame: 1,
                    key: SpectrumKey::Num0,
                    pressed: false,
                },
            ]
        );
        assert!(parse_key_script("").expect("пустой скрипт").is_empty());
        assert!(
            parse_key_script("# только комментарий\n\n")
                .expect("скрипт из комментариев")
                .is_empty()
        );
    }

    #[test]
    fn key_script_errors_include_line() {
        let cases = [
            ("300 Nope down", 1),
            ("300 L press", 1),
            ("x L down", 1),
            ("300 L", 1),
            ("300 L down extra", 1),
            ("# комментарий\n\n300 Nope down\n", 3),
            ("300 L down\n304 L up\nx L down\n", 3),
            ("-1 L down", 1),
            ("300 L Down", 1),
            ("300 space down", 1),
        ];
        for (script, line) in cases {
            let err = parse_key_script(script).expect_err("ожидалась ошибка");
            let expected = format!("строка {line}");
            assert!(err.contains(&expected), "скрипт {script:?}: {err:?}");
        }
    }

    #[test]
    fn all_spectrum_key_names_parse() {
        let keys: [SpectrumKey; 40] = [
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
        ];
        for key in keys {
            let name = format!("{key:?}");
            assert_eq!(parse_key_name(&name), Some(key), "имя {name}");
        }
    }
}
