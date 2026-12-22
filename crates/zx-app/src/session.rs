//! Сессия загрузки файлов, заголовка и команд ленты/сброса.

use std::fs;
use std::path::Path;

use zx_core::{Config, Error, Machine, SnapshotFormat};

/// Машина, имя последнего загруженного файла и последняя ошибка загрузки.
pub struct Session {
    machine: Machine,
    loaded_name: Option<String>,
    error: Option<String>,
}

impl Session {
    /// Создаёт машину с указанным ПЗУ и частотой дискретизации звука.
    pub fn new(rom: &[u8], sample_rate: u32) -> Result<Self, Error> {
        let machine = Machine::new(rom, Config { sample_rate })?;
        Ok(Self {
            machine,
            loaded_name: None,
            error: None,
        })
    }

    /// Машина только для чтения.
    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// Изменяемая машина для команд и ввода.
    pub fn machine_mut(&mut self) -> &mut Machine {
        &mut self.machine
    }

    /// Читает файл с диска и загружает его по расширению.
    pub fn load_path(&mut self, path: &Path) -> Result<(), String> {
        match fs::read(path) {
            Ok(data) => {
                let name = match path.file_name() {
                    Some(file) => file.to_string_lossy().into_owned(),
                    None => path.to_string_lossy().into_owned(),
                };
                self.load_named_bytes(&name, &data)
            }
            Err(err) => {
                let msg = format!("не удалось прочитать '{}': {err}", path.display());
                self.error = Some(msg.clone());
                Err(msg)
            }
        }
    }

    /// Загружает байты файла, определяя формат по расширению имени.
    pub fn load_named_bytes(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let display_name = basename(name);
        let ext = Path::new(name)
            .extension()
            .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let result = match ext.as_str() {
            "tap" | "tzx" => self.machine.load_tape(data),
            "sna" => self.machine.load_snapshot_as(data, SnapshotFormat::Sna),
            "z80" => self.machine.load_snapshot_as(data, SnapshotFormat::Z80),
            _ => {
                let msg = format!(
                    "неподдерживаемый формат файла '{display_name}': ожидается .tap, .tzx, .sna или .z80"
                );
                self.error = Some(msg.clone());
                return Err(msg);
            }
        };
        match result {
            Ok(()) => {
                self.loaded_name = Some(display_name);
                self.error = None;
                Ok(())
            }
            Err(err) => {
                let msg = format!("не удалось загрузить '{display_name}': {err}");
                self.error = Some(msg.clone());
                Err(msg)
            }
        }
    }

    /// Сбрасывает машину, сохраняя ОЗУ и вставленную ленту на паузе.
    pub fn reset(&mut self) {
        self.machine.reset();
        self.error = None;
    }

    /// Запускает или останавливает воспроизведение вставленной ленты.
    pub fn toggle_tape(&mut self) {
        if !self.machine.has_tape() {
            return;
        }
        if self.machine.tape_playing() {
            self.machine.tape_stop();
        } else {
            self.machine.tape_play();
        }
    }

    /// Перематывает вставленную ленту в начало на паузу.
    pub fn rewind_tape(&mut self) {
        self.machine.tape_rewind();
    }

    /// Заголовок окна с именем файла, лентой и последней ошибкой.
    pub fn title(&self) -> String {
        let mut title = String::from("ZX Spectrum 48K");
        if let Some(name) = &self.loaded_name {
            title.push_str(" — ");
            title.push_str(name);
        }
        if self.machine.has_tape() {
            if self.machine.tape_playing() {
                title.push_str(" [▶]");
            } else {
                title.push_str(" [■]");
            }
        }
        if let Some(err) = &self.error {
            title.push_str(" — ошибка: ");
            title.push_str(err);
        }
        title
    }

    /// Последняя ошибка загрузки, если была.
    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

fn basename(name: &str) -> String {
    match Path::new(name).file_name() {
        Some(file) => file.to_string_lossy().into_owned(),
        None => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use zx_core::Error;

    const ROM_SIZE: usize = 0x4000;
    const SNA_LEN: usize = 27 + 0xC000;
    const Z80_V1_LEN: usize = 30 + 0xC000;

    fn rom() -> [u8; ROM_SIZE] {
        [0u8; ROM_SIZE]
    }

    fn tap_bytes() -> Vec<u8> {
        // Один TAP-блок: длина 1, данные [0].
        vec![0x01, 0x00, 0x00]
    }

    fn tzx_tone(pulse_len: u16, count: u16) -> Vec<u8> {
        let mut tzx = b"ZXTape!\x1A\x01\x14".to_vec();
        tzx.push(0x12);
        tzx.extend_from_slice(&pulse_len.to_le_bytes());
        tzx.extend_from_slice(&count.to_le_bytes());
        tzx
    }

    fn sna_bytes(a: u8, border: u8, pc: u16, sp: u16) -> Vec<u8> {
        let mut data = vec![0u8; SNA_LEN];
        data[21] = 0; // F
        data[22] = a;
        data[23..25].copy_from_slice(&sp.to_le_bytes());
        data[25] = 1; // IM 1
        data[26] = border;
        let stack = 27 + (sp as usize - 0x4000);
        data[stack..stack + 2].copy_from_slice(&pc.to_le_bytes());
        data
    }

    fn z80_v1_bytes(code: &[u8], pc: u16) -> Vec<u8> {
        let mut data = vec![0u8; Z80_V1_LEN];
        data[6..8].copy_from_slice(&pc.to_le_bytes());
        data[8..10].copy_from_slice(&0x9000u16.to_le_bytes()); // SP
        data[12] = 0; // без сжатия, border=0
        data[27] = 0; // IFF1 выключен
        data[28] = 0; // IFF2
        data[29] = 1; // IM 1
        let offset = 30 + (pc as usize - 0x4000);
        data[offset..offset + code.len()].copy_from_slice(code);
        data
    }

    #[test]
    fn tap_and_tzx_load_into_paused_tape_and_title() {
        let mut session = Session::new(&rom(), 44_100).unwrap();
        assert_eq!(session.title(), "ZX Spectrum 48K");
        assert_eq!(session.last_error(), None);

        let tap = tap_bytes();
        session.load_named_bytes("My Game.tap", &tap).unwrap();
        assert!(session.machine().has_tape());
        assert!(!session.machine().tape_playing());
        assert_eq!(session.title(), "ZX Spectrum 48K — My Game.tap [■]");
        assert_eq!(session.last_error(), None);

        session.toggle_tape();
        assert!(session.machine().tape_playing());
        assert_eq!(session.title(), "ZX Spectrum 48K — My Game.tap [▶]");

        session.toggle_tape();
        assert!(!session.machine().tape_playing());
        assert_eq!(session.title(), "ZX Spectrum 48K — My Game.tap [■]");

        session.toggle_tape();
        assert!(session.machine().tape_playing());
        session.rewind_tape();
        assert!(session.machine().has_tape());
        assert!(!session.machine().tape_playing());
        assert_eq!(session.title(), "ZX Spectrum 48K — My Game.tap [■]");

        let tzx = tzx_tone(100, 2);
        session.load_named_bytes("tone.tzx", &tzx).unwrap();
        assert!(session.machine().has_tape());
        assert!(!session.machine().tape_playing());
        assert_eq!(session.title(), "ZX Spectrum 48K — tone.tzx [■]");

        session.load_named_bytes("UPPER.TAP", &tap).unwrap();
        assert_eq!(session.title(), "ZX Spectrum 48K — UPPER.TAP [■]");
    }

    #[test]
    fn snapshots_replace_machine_and_eject_tape() {
        let mut session = Session::new(&rom(), 44_100).unwrap();
        session.load_named_bytes("game.tap", &tap_bytes()).unwrap();
        assert!(session.machine().has_tape());

        let sna = sna_bytes(0x42, 2, 0x8000, 0x9000);
        session.load_named_bytes("snap.sna", &sna).unwrap();
        assert!(!session.machine().has_tape());
        assert_eq!(session.machine().cpu().a, 0x42);
        assert_eq!(session.machine().cpu().pc, 0x8000);
        assert_eq!(session.title(), "ZX Spectrum 48K — snap.sna");
        assert_eq!(session.last_error(), None);
        session.machine_mut().run_frame();
        assert_eq!(session.machine().framebuffer()[0], 0xD70000);

        session.load_named_bytes("loop.tap", &tap_bytes()).unwrap();
        assert!(session.machine().has_tape());
        let z80 = z80_v1_bytes(&[0x04, 0x18, 0xFE], 0x8000); // INC B; JR $
        session.load_named_bytes("game.z80", &z80).unwrap();
        assert!(!session.machine().has_tape());
        assert_eq!(session.machine().cpu().pc, 0x8000);
        assert_eq!(session.title(), "ZX Spectrum 48K — game.z80");
        let before_b = session.machine().cpu().b;
        session.machine_mut().run_frame();
        assert_ne!(session.machine().cpu().b, before_b);
        assert!(session.machine().tstates() > 0);
    }

    #[test]
    fn load_errors_are_atomic_and_visible_in_title() {
        let mut session = Session::new(&rom(), 44_100).unwrap();
        session.load_named_bytes("game.tap", &tap_bytes()).unwrap();
        let good_title = "ZX Spectrum 48K — game.tap [■]";
        assert_eq!(session.title(), good_title);

        let err = session.load_named_bytes("bad.tap", &[0x01]).unwrap_err();
        assert!(err.starts_with("не удалось загрузить 'bad.tap': "), "{err}");
        assert!(err.contains("ошибка ленты"), "{err}");
        assert_eq!(session.last_error(), Some(err.as_str()));
        assert!(session.machine().has_tape());
        assert!(!session.machine().tape_playing());
        assert!(session.title().starts_with(good_title));
        assert!(session.title().contains(" — ошибка: "));
        assert!(session.title().contains(&err));

        let err = session.load_named_bytes("x.rom", &tap_bytes()).unwrap_err();
        assert_eq!(
            err,
            "неподдерживаемый формат файла 'x.rom': ожидается .tap, .tzx, .sna или .z80"
        );
        assert_eq!(session.last_error(), Some(err.as_str()));
        assert!(session.machine().has_tape());
        assert!(session.title().starts_with(good_title));
        assert!(
            session
                .title()
                .contains("— ошибка: неподдерживаемый формат файла 'x.rom'")
        );

        let missing =
            std::env::temp_dir().join(format!("zx-app-session-missing-{}.tap", std::process::id()));
        let _ = fs::remove_file(&missing);
        let err = session.load_path(&missing).unwrap_err();
        assert!(
            err.starts_with(&format!("не удалось прочитать '{}': ", missing.display())),
            "{err}"
        );
        assert_eq!(session.last_error(), Some(err.as_str()));
        assert!(session.machine().has_tape());
        assert!(session.title().contains("— ошибка: не удалось прочитать"));
        assert_eq!(session.title().matches("game.tap").count(), 1);

        session.load_named_bytes("good.tap", &tap_bytes()).unwrap();
        assert_eq!(session.last_error(), None);
        assert_eq!(session.title(), "ZX Spectrum 48K — good.tap [■]");

        session
            .load_named_bytes("bad.noext", &tap_bytes())
            .unwrap_err();
        assert!(session.last_error().is_some());
        session.reset();
        assert_eq!(session.last_error(), None);
        assert_eq!(session.title(), "ZX Spectrum 48K — good.tap [■]");
    }

    #[test]
    fn load_path_reads_file_and_uses_basename() {
        let mut session = Session::new(&rom(), 44_100).unwrap();
        let dir = std::env::temp_dir().join(format!("zx-app-session-ok-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Loaded Game.tap");
        fs::write(&path, tap_bytes()).unwrap();
        session.load_path(&path).unwrap();
        let title = session.title();
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        assert!(session.machine().has_tape());
        assert_eq!(title, "ZX Spectrum 48K — Loaded Game.tap [■]");
        assert_eq!(session.last_error(), None);
    }

    #[test]
    fn reset_keeps_ram_and_rewinds_tape() {
        let mut session = Session::new(&rom(), 44_100).unwrap();
        session.machine_mut().poke_mem(0x8000, 0x99);
        session.load_named_bytes("game.tap", &tap_bytes()).unwrap();
        session.toggle_tape();
        assert!(session.machine().tape_playing());
        session.machine_mut().run_frame();
        assert!(session.machine().tstates() > 0);
        session
            .load_named_bytes("bad.rom", &tap_bytes())
            .unwrap_err();
        assert!(session.last_error().is_some());

        session.reset();
        assert_eq!(session.machine().tstates(), 0);
        assert_eq!(session.machine().peek_mem(0x8000), 0x99);
        assert!(session.machine().has_tape());
        assert!(!session.machine().tape_playing());
        assert_eq!(session.title(), "ZX Spectrum 48K — game.tap [■]");
        assert_eq!(session.last_error(), None);
    }

    #[test]
    fn session_new_rejects_bad_rom_and_sample_rate() {
        let small = [0u8; ROM_SIZE - 1];
        let large = [0u8; ROM_SIZE + 1];
        assert_eq!(
            Session::new(&small, 44_100).err(),
            Some(Error::InvalidRomSize { got: ROM_SIZE - 1 })
        );
        assert_eq!(
            Session::new(&large, 44_100).err(),
            Some(Error::InvalidRomSize { got: ROM_SIZE + 1 })
        );
        assert_eq!(
            Session::new(&rom(), 0).err(),
            Some(Error::InvalidSampleRate)
        );
        let session = Session::new(&rom(), 48_000).unwrap();
        assert_eq!(session.title(), "ZX Spectrum 48K");
        assert_eq!(session.last_error(), None);
    }
}
