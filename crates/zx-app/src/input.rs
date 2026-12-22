use std::collections::HashMap;

use winit::event::ElementState;
use winit::keyboard::{KeyCode, ModifiersState};
use zx_core::input::{JoystickState, SpectrumKey};

/// Команда приложения, вызываемая hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    OpenFile,
    Reset,
    ToggleTape,
    RewindTape,
    ToggleFullscreen,
}

/// Действие ввода для применения к машине или приложению.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    Key { key: SpectrumKey, pressed: bool },
    Kempston(JoystickState),
    Turbo(bool),
    Command(AppCommand),
}

const JOY_RIGHT: usize = 0;
const JOY_LEFT: usize = 1;
const JOY_DOWN: usize = 2;
const JOY_UP: usize = 3;
const JOY_FIRE: usize = 4;
const JOY_BITS: usize = 5;
const KEY_COUNT: usize = 40;

/// Все клавиши Spectrum в порядке дискриминантов `SpectrumKey`.
const ALL_KEYS: [SpectrumKey; KEY_COUNT] = [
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

/// Вклад одной физической клавиши в матрицу и Kempston-джойстик.
#[derive(Debug, Clone, Default)]
struct Binding {
    keys: Vec<SpectrumKey>,
    joystick: [u8; JOY_BITS],
    turbo: bool,
}

fn binding(keys: &[SpectrumKey], joystick: &[usize]) -> Binding {
    let mut binding = Binding {
        keys: keys.to_vec(),
        ..Binding::default()
    };
    for &bit in joystick {
        binding.joystick[bit] = 1;
    }
    binding
}

fn single(key: SpectrumKey) -> Binding {
    binding(&[key], &[])
}

/// Раскладка обычных (без Super) клавиш.
fn map_key(code: KeyCode) -> Binding {
    use KeyCode::*;

    match code {
        KeyA => single(SpectrumKey::A),
        KeyB => single(SpectrumKey::B),
        KeyC => single(SpectrumKey::C),
        KeyD => single(SpectrumKey::D),
        KeyE => single(SpectrumKey::E),
        KeyF => single(SpectrumKey::F),
        KeyG => single(SpectrumKey::G),
        KeyH => single(SpectrumKey::H),
        KeyI => single(SpectrumKey::I),
        KeyJ => single(SpectrumKey::J),
        KeyK => single(SpectrumKey::K),
        KeyL => single(SpectrumKey::L),
        KeyM => single(SpectrumKey::M),
        KeyN => single(SpectrumKey::N),
        KeyO => single(SpectrumKey::O),
        KeyP => single(SpectrumKey::P),
        KeyQ => single(SpectrumKey::Q),
        KeyR => single(SpectrumKey::R),
        KeyS => single(SpectrumKey::S),
        KeyT => single(SpectrumKey::T),
        KeyU => single(SpectrumKey::U),
        KeyV => single(SpectrumKey::V),
        KeyW => single(SpectrumKey::W),
        KeyX => single(SpectrumKey::X),
        KeyY => single(SpectrumKey::Y),
        KeyZ => single(SpectrumKey::Z),
        Digit0 => single(SpectrumKey::Num0),
        Digit1 => single(SpectrumKey::Num1),
        Digit2 => single(SpectrumKey::Num2),
        Digit3 => single(SpectrumKey::Num3),
        Digit4 => single(SpectrumKey::Num4),
        Digit5 => single(SpectrumKey::Num5),
        Digit6 => single(SpectrumKey::Num6),
        Digit7 => single(SpectrumKey::Num7),
        Digit8 => single(SpectrumKey::Num8),
        Digit9 => single(SpectrumKey::Num9),
        ShiftLeft => single(SpectrumKey::CapsShift),
        ShiftRight => single(SpectrumKey::SymbolShift),
        Enter => single(SpectrumKey::Enter),
        Space => binding(&[SpectrumKey::Space], &[JOY_FIRE]),
        ArrowLeft => binding(&[SpectrumKey::Num5], &[JOY_LEFT]),
        ArrowDown => binding(&[SpectrumKey::Num6], &[JOY_DOWN]),
        ArrowUp => binding(&[SpectrumKey::Num7], &[JOY_UP]),
        ArrowRight => binding(&[SpectrumKey::Num8], &[JOY_RIGHT]),
        Backspace => binding(&[SpectrumKey::CapsShift, SpectrumKey::Num0], &[]),
        Escape => binding(&[SpectrumKey::CapsShift, SpectrumKey::Space], &[]),
        Tab => Binding {
            turbo: true,
            ..Binding::default()
        },
        Quote => binding(&[SpectrumKey::SymbolShift, SpectrumKey::P], &[]),
        Comma => binding(&[SpectrumKey::SymbolShift, SpectrumKey::N], &[]),
        Period => binding(&[SpectrumKey::SymbolShift, SpectrumKey::M], &[]),
        Slash => binding(&[SpectrumKey::SymbolShift, SpectrumKey::V], &[]),
        Semicolon => binding(&[SpectrumKey::SymbolShift, SpectrumKey::O], &[]),
        Minus => binding(&[SpectrumKey::SymbolShift, SpectrumKey::D], &[]),
        Backslash => binding(&[SpectrumKey::SymbolShift, SpectrumKey::F], &[]),
        BracketLeft => binding(&[SpectrumKey::SymbolShift, SpectrumKey::Y], &[]),
        BracketRight => binding(&[SpectrumKey::SymbolShift, SpectrumKey::T], &[]),
        _ => Binding::default(),
    }
}

/// Состояние ввода: активные обычные клавиши, счётчики Spectrum/Kempston и турбо.
#[derive(Debug)]
pub struct InputState {
    active: HashMap<KeyCode, Binding>,
    key_counts: [u8; KEY_COUNT],
    joy_counts: [u8; JOY_BITS],
    last_joystick: JoystickState,
    turbo: bool,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            active: HashMap::new(),
            key_counts: [0; KEY_COUNT],
            joy_counts: [0; JOY_BITS],
            last_joystick: JoystickState::default(),
            turbo: false,
        }
    }
}

impl InputState {
    /// Создаёт пустое состояние ввода.
    pub fn new() -> Self {
        Self::default()
    }

    /// Обрабатывает событие клавиши и возвращает действия на переходах состояния.
    ///
    /// `repeat == true` помечает автоповтор нажатия (winit `KeyEvent::repeat`):
    /// такие события игнорируются. Hotkey-клавиши и F11 не запоминаются в
    /// `active`, чтобы потерянный release (например, во время перехода в
    /// полноэкранный режим или при модальном диалоге) не блокировал команду
    /// до следующего нажатия.
    pub fn handle_key(
        &mut self,
        code: KeyCode,
        state: ElementState,
        modifiers: ModifiersState,
        repeat: bool,
    ) -> Vec<InputAction> {
        if repeat && state == ElementState::Pressed {
            return Vec::new();
        }
        match state {
            ElementState::Pressed => {
                if self.active.contains_key(&code) {
                    return Vec::new();
                }
                if code == KeyCode::F11 {
                    return vec![InputAction::Command(AppCommand::ToggleFullscreen)];
                }
                if modifiers.super_key() {
                    let command = match code {
                        KeyCode::KeyO => Some(AppCommand::OpenFile),
                        KeyCode::KeyR => Some(AppCommand::Reset),
                        KeyCode::KeyP => Some(AppCommand::ToggleTape),
                        KeyCode::ArrowLeft => Some(AppCommand::RewindTape),
                        KeyCode::KeyF if modifiers.control_key() => {
                            Some(AppCommand::ToggleFullscreen)
                        }
                        _ => None,
                    };
                    return command
                        .map(|command| vec![InputAction::Command(command)])
                        .unwrap_or_default();
                }
                let binding = map_key(code);
                self.press_binding(code, binding)
            }
            ElementState::Released => self
                .active
                .remove(&code)
                .map(|binding| self.release_binding(binding))
                .unwrap_or_default(),
        }
    }

    /// Отпускает все удерживаемые клавиши/Kempston и выключает турбо при потере фокуса.
    pub fn focus_lost(&mut self) -> Vec<InputAction> {
        let mut actions = Vec::new();
        for (idx, count) in self.key_counts.iter_mut().enumerate() {
            if *count > 0 {
                *count = 0;
                actions.push(InputAction::Key {
                    key: ALL_KEYS[idx],
                    pressed: false,
                });
            }
        }
        self.joy_counts.fill(0);
        let default = JoystickState::default();
        if self.last_joystick != default {
            self.last_joystick = default;
            actions.push(InputAction::Kempston(default));
        }
        if self.turbo {
            self.turbo = false;
            actions.push(InputAction::Turbo(false));
        }
        self.active.clear();
        actions
    }

    /// Возвращает `true`, если удерживается турбо (Tab).
    pub fn turbo(&self) -> bool {
        self.turbo
    }

    fn press_binding(&mut self, code: KeyCode, binding: Binding) -> Vec<InputAction> {
        let mut actions = Vec::new();
        for &key in &binding.keys {
            let count = &mut self.key_counts[key as usize];
            if *count == 0 {
                actions.push(InputAction::Key { key, pressed: true });
            }
            *count = count.saturating_add(1);
        }
        for (bit, &amount) in binding.joystick.iter().enumerate() {
            if amount > 0 {
                self.joy_counts[bit] = self.joy_counts[bit].saturating_add(amount);
            }
        }
        self.emit_joystick_if_changed(&mut actions);
        if binding.turbo && !self.turbo {
            self.turbo = true;
            actions.push(InputAction::Turbo(true));
        }
        self.active.insert(code, binding);
        actions
    }

    fn release_binding(&mut self, binding: Binding) -> Vec<InputAction> {
        let mut actions = Vec::new();
        for &key in &binding.keys {
            let count = &mut self.key_counts[key as usize];
            if *count > 0 {
                *count -= 1;
                if *count == 0 {
                    actions.push(InputAction::Key {
                        key,
                        pressed: false,
                    });
                }
            }
        }
        for (bit, &amount) in binding.joystick.iter().enumerate() {
            if amount > 0 {
                self.joy_counts[bit] = self.joy_counts[bit].saturating_sub(amount);
            }
        }
        self.emit_joystick_if_changed(&mut actions);
        if binding.turbo && self.turbo {
            self.turbo = false;
            actions.push(InputAction::Turbo(false));
        }
        actions
    }

    fn joystick_state(&self) -> JoystickState {
        JoystickState {
            right: self.joy_counts[JOY_RIGHT] > 0,
            left: self.joy_counts[JOY_LEFT] > 0,
            down: self.joy_counts[JOY_DOWN] > 0,
            up: self.joy_counts[JOY_UP] > 0,
            fire: self.joy_counts[JOY_FIRE] > 0,
        }
    }

    fn emit_joystick_if_changed(&mut self, actions: &mut Vec<InputAction>) {
        let state = self.joystick_state();
        if state != self.last_joystick {
            self.last_joystick = state;
            actions.push(InputAction::Kempston(state));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::{KeyCode, ModifiersState};
    use zx_core::input::{JoystickState, SpectrumKey};

    fn none() -> ModifiersState {
        ModifiersState::empty()
    }

    fn press(input: &mut InputState, code: KeyCode, mods: ModifiersState) -> Vec<InputAction> {
        input.handle_key(code, Pressed, mods, false)
    }

    fn press_repeat(
        input: &mut InputState,
        code: KeyCode,
        mods: ModifiersState,
    ) -> Vec<InputAction> {
        input.handle_key(code, Pressed, mods, true)
    }

    fn release(input: &mut InputState, code: KeyCode, mods: ModifiersState) -> Vec<InputAction> {
        input.handle_key(code, Released, mods, false)
    }

    fn key(key: SpectrumKey, pressed: bool) -> InputAction {
        InputAction::Key { key, pressed }
    }

    #[test]
    fn all_keys_match_spectrum_key_discriminants() {
        assert_eq!(KEY_COUNT, 40);
        assert_eq!(ALL_KEYS.len(), KEY_COUNT);
        for (index, &key) in ALL_KEYS.iter().enumerate() {
            assert_eq!(key as usize, index, "{key:?}");
        }
    }

    #[test]
    fn letters_digits_shifts_space_enter() {
        let mut input = InputState::new();
        let m = none();

        assert_eq!(
            press(&mut input, KeyCode::KeyA, m),
            vec![key(SpectrumKey::A, true)]
        );
        assert!(press(&mut input, KeyCode::KeyA, m).is_empty());
        assert!(press(&mut input, KeyCode::KeyA, m).is_empty());
        assert_eq!(
            release(&mut input, KeyCode::KeyA, m),
            vec![key(SpectrumKey::A, false)]
        );
        assert!(release(&mut input, KeyCode::KeyA, m).is_empty());

        let letters = [
            (KeyCode::KeyA, SpectrumKey::A),
            (KeyCode::KeyB, SpectrumKey::B),
            (KeyCode::KeyC, SpectrumKey::C),
            (KeyCode::KeyD, SpectrumKey::D),
            (KeyCode::KeyE, SpectrumKey::E),
            (KeyCode::KeyF, SpectrumKey::F),
            (KeyCode::KeyG, SpectrumKey::G),
            (KeyCode::KeyH, SpectrumKey::H),
            (KeyCode::KeyI, SpectrumKey::I),
            (KeyCode::KeyJ, SpectrumKey::J),
            (KeyCode::KeyK, SpectrumKey::K),
            (KeyCode::KeyL, SpectrumKey::L),
            (KeyCode::KeyM, SpectrumKey::M),
            (KeyCode::KeyN, SpectrumKey::N),
            (KeyCode::KeyO, SpectrumKey::O),
            (KeyCode::KeyP, SpectrumKey::P),
            (KeyCode::KeyQ, SpectrumKey::Q),
            (KeyCode::KeyR, SpectrumKey::R),
            (KeyCode::KeyS, SpectrumKey::S),
            (KeyCode::KeyT, SpectrumKey::T),
            (KeyCode::KeyU, SpectrumKey::U),
            (KeyCode::KeyV, SpectrumKey::V),
            (KeyCode::KeyW, SpectrumKey::W),
            (KeyCode::KeyX, SpectrumKey::X),
            (KeyCode::KeyY, SpectrumKey::Y),
            (KeyCode::KeyZ, SpectrumKey::Z),
        ];
        for (code, spectrum) in letters {
            assert_eq!(
                press(&mut input, code, m),
                vec![key(spectrum, true)],
                "{code:?}"
            );
            assert_eq!(
                release(&mut input, code, m),
                vec![key(spectrum, false)],
                "{code:?}"
            );
        }

        let digits = [
            (KeyCode::Digit0, SpectrumKey::Num0),
            (KeyCode::Digit1, SpectrumKey::Num1),
            (KeyCode::Digit2, SpectrumKey::Num2),
            (KeyCode::Digit3, SpectrumKey::Num3),
            (KeyCode::Digit4, SpectrumKey::Num4),
            (KeyCode::Digit5, SpectrumKey::Num5),
            (KeyCode::Digit6, SpectrumKey::Num6),
            (KeyCode::Digit7, SpectrumKey::Num7),
            (KeyCode::Digit8, SpectrumKey::Num8),
            (KeyCode::Digit9, SpectrumKey::Num9),
        ];
        for (code, spectrum) in digits {
            assert_eq!(
                press(&mut input, code, m),
                vec![key(spectrum, true)],
                "{code:?}"
            );
            assert_eq!(
                release(&mut input, code, m),
                vec![key(spectrum, false)],
                "{code:?}"
            );
        }

        for (code, spectrum) in [
            (KeyCode::ShiftLeft, SpectrumKey::CapsShift),
            (KeyCode::ShiftRight, SpectrumKey::SymbolShift),
            (KeyCode::Enter, SpectrumKey::Enter),
        ] {
            assert_eq!(
                press(&mut input, code, m),
                vec![key(spectrum, true)],
                "{code:?}"
            );
            assert_eq!(
                release(&mut input, code, m),
                vec![key(spectrum, false)],
                "{code:?}"
            );
        }

        assert_eq!(
            press(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, true),
                InputAction::Kempston(JoystickState {
                    fire: true,
                    ..Default::default()
                }),
            ]
        );
        assert!(press(&mut input, KeyCode::Space, m).is_empty());
        assert_eq!(
            release(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, false),
                InputAction::Kempston(JoystickState::default()),
            ]
        );
        assert!(release(&mut input, KeyCode::Space, m).is_empty());
    }

    #[test]
    fn arrows_and_composites_refcount_overlaps() {
        let mut input = InputState::new();
        let m = none();

        let left = JoystickState {
            left: true,
            ..Default::default()
        };
        assert_eq!(
            press(&mut input, KeyCode::ArrowLeft, m),
            vec![key(SpectrumKey::Num5, true), InputAction::Kempston(left)]
        );
        assert!(press(&mut input, KeyCode::Digit5, m).is_empty());
        assert_eq!(
            release(&mut input, KeyCode::ArrowLeft, m),
            vec![InputAction::Kempston(JoystickState::default())]
        );
        assert_eq!(
            release(&mut input, KeyCode::Digit5, m),
            vec![key(SpectrumKey::Num5, false)]
        );

        for (code, num, joy) in [
            (
                KeyCode::ArrowDown,
                SpectrumKey::Num6,
                JoystickState {
                    down: true,
                    ..Default::default()
                },
            ),
            (
                KeyCode::ArrowUp,
                SpectrumKey::Num7,
                JoystickState {
                    up: true,
                    ..Default::default()
                },
            ),
            (
                KeyCode::ArrowRight,
                SpectrumKey::Num8,
                JoystickState {
                    right: true,
                    ..Default::default()
                },
            ),
        ] {
            assert_eq!(
                press(&mut input, code, m),
                vec![key(num, true), InputAction::Kempston(joy)],
                "{code:?}"
            );
            assert_eq!(
                release(&mut input, code, m),
                vec![
                    key(num, false),
                    InputAction::Kempston(JoystickState::default()),
                ],
                "{code:?}"
            );
        }

        // Backspace -> CapsShift + Num0; удерживаемый LeftShift держит CapsShift.
        assert_eq!(
            press(&mut input, KeyCode::ShiftLeft, m),
            vec![key(SpectrumKey::CapsShift, true)]
        );
        assert_eq!(
            press(&mut input, KeyCode::Backspace, m),
            vec![key(SpectrumKey::Num0, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Backspace, m),
            vec![key(SpectrumKey::Num0, false)]
        );
        assert_eq!(
            release(&mut input, KeyCode::ShiftLeft, m),
            vec![key(SpectrumKey::CapsShift, false)]
        );

        // Backspace без перекрытия даёт обе клавиши.
        assert_eq!(
            press(&mut input, KeyCode::Backspace, m),
            vec![
                key(SpectrumKey::CapsShift, true),
                key(SpectrumKey::Num0, true),
            ]
        );
        assert_eq!(
            release(&mut input, KeyCode::Backspace, m),
            vec![
                key(SpectrumKey::CapsShift, false),
                key(SpectrumKey::Num0, false),
            ]
        );

        // Escape -> CapsShift + Space, без Kempston fire.
        assert_eq!(
            press(&mut input, KeyCode::Escape, m),
            vec![
                key(SpectrumKey::CapsShift, true),
                key(SpectrumKey::Space, true),
            ]
        );
        assert_eq!(
            release(&mut input, KeyCode::Escape, m),
            vec![
                key(SpectrumKey::CapsShift, false),
                key(SpectrumKey::Space, false),
            ]
        );

        // Удерживаемый Space не отпускается при release Escape.
        assert_eq!(
            press(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, true),
                InputAction::Kempston(JoystickState {
                    fire: true,
                    ..Default::default()
                }),
            ]
        );
        assert_eq!(
            press(&mut input, KeyCode::Escape, m),
            vec![key(SpectrumKey::CapsShift, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Escape, m),
            vec![key(SpectrumKey::CapsShift, false)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, false),
                InputAction::Kempston(JoystickState::default()),
            ]
        );
    }

    #[test]
    fn symbols_map_to_shift_combinations() {
        let m = none();
        let pairs = [
            (KeyCode::Quote, SpectrumKey::P),
            (KeyCode::Comma, SpectrumKey::N),
            (KeyCode::Period, SpectrumKey::M),
            (KeyCode::Slash, SpectrumKey::V),
            (KeyCode::Semicolon, SpectrumKey::O),
            (KeyCode::Minus, SpectrumKey::D),
            (KeyCode::Backslash, SpectrumKey::F),
            (KeyCode::BracketLeft, SpectrumKey::Y),
            (KeyCode::BracketRight, SpectrumKey::T),
        ];
        for (code, letter) in pairs {
            let mut input = InputState::new();
            assert_eq!(
                press(&mut input, code, m),
                vec![key(SpectrumKey::SymbolShift, true), key(letter, true)],
                "{code:?}"
            );
            assert_eq!(
                release(&mut input, code, m),
                vec![key(SpectrumKey::SymbolShift, false), key(letter, false)],
                "{code:?}"
            );
            assert!(release(&mut input, code, m).is_empty(), "{code:?}");
        }

        // ShiftRight уже держит SymbolShift: символ добавляет только букву.
        let mut input = InputState::new();
        assert_eq!(
            press(&mut input, KeyCode::ShiftRight, m),
            vec![key(SpectrumKey::SymbolShift, true)]
        );
        assert_eq!(
            press(&mut input, KeyCode::Quote, m),
            vec![key(SpectrumKey::P, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Quote, m),
            vec![key(SpectrumKey::P, false)]
        );
        assert_eq!(
            release(&mut input, KeyCode::ShiftRight, m),
            vec![key(SpectrumKey::SymbolShift, false)]
        );

        // Два символа одновременно делят SymbolShift по refcount.
        let mut input = InputState::new();
        assert_eq!(
            press(&mut input, KeyCode::Quote, m),
            vec![
                key(SpectrumKey::SymbolShift, true),
                key(SpectrumKey::P, true),
            ]
        );
        assert_eq!(
            press(&mut input, KeyCode::Comma, m),
            vec![key(SpectrumKey::N, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Quote, m),
            vec![key(SpectrumKey::P, false)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Comma, m),
            vec![
                key(SpectrumKey::SymbolShift, false),
                key(SpectrumKey::N, false),
            ]
        );
    }

    #[test]
    fn hotkeys_and_super_swallow_keys() {
        let super_key = ModifiersState::SUPER;
        let super_control = ModifiersState::SUPER | ModifiersState::CONTROL;
        let m = none();

        for (code, command) in [
            (KeyCode::KeyO, AppCommand::OpenFile),
            (KeyCode::KeyR, AppCommand::Reset),
            (KeyCode::KeyP, AppCommand::ToggleTape),
            (KeyCode::ArrowLeft, AppCommand::RewindTape),
        ] {
            let mut input = InputState::new();
            assert_eq!(
                press(&mut input, code, super_key),
                vec![InputAction::Command(command)],
                "{code:?}"
            );
            assert!(
                press_repeat(&mut input, code, super_key).is_empty(),
                "{code:?} repeat"
            );
            assert!(
                release(&mut input, code, super_key).is_empty(),
                "{code:?} release"
            );
        }

        let mut input = InputState::new();
        assert_eq!(
            press(&mut input, KeyCode::KeyF, super_control),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert!(press_repeat(&mut input, KeyCode::KeyF, super_control).is_empty());
        assert!(release(&mut input, KeyCode::KeyF, super_control).is_empty());

        // KeyF с Super, но без Control — вне списка hotkeys.
        assert!(press(&mut input, KeyCode::KeyF, super_key).is_empty());
        assert!(release(&mut input, KeyCode::KeyF, super_key).is_empty());

        // F11 работает без Super и с ним.
        assert_eq!(
            press(&mut input, KeyCode::F11, m),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert!(press_repeat(&mut input, KeyCode::F11, m).is_empty());
        assert!(release(&mut input, KeyCode::F11, m).is_empty());
        assert_eq!(
            press(&mut input, KeyCode::F11, super_key),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert!(release(&mut input, KeyCode::F11, super_key).is_empty());

        // Super-сочетания вне списка проглатываются целиком.
        let mut input = InputState::new();
        assert!(press(&mut input, KeyCode::KeyA, super_key).is_empty());
        assert!(release(&mut input, KeyCode::KeyA, super_key).is_empty());
        assert!(press(&mut input, KeyCode::ArrowRight, super_key).is_empty());
        assert!(release(&mut input, KeyCode::ArrowRight, super_key).is_empty());

        // После проглоченного Super+ArrowRight обычное нажатие снова работает.
        assert_eq!(
            press(&mut input, KeyCode::ArrowRight, m),
            vec![
                key(SpectrumKey::Num8, true),
                InputAction::Kempston(JoystickState {
                    right: true,
                    ..Default::default()
                }),
            ]
        );
        assert_eq!(
            release(&mut input, KeyCode::ArrowRight, m),
            vec![
                key(SpectrumKey::Num8, false),
                InputAction::Kempston(JoystickState::default()),
            ]
        );
    }

    #[test]
    fn lost_release_of_hotkeys_and_repeat_events() {
        let m = none();
        let super_key = ModifiersState::SUPER;
        let super_control = ModifiersState::SUPER | ModifiersState::CONTROL;

        // Быстрый тап F11: release теряется во время перехода в полноэкранный
        // режим, следующее нажатие должно снова переключать режим.
        let mut input = InputState::new();
        assert_eq!(
            press(&mut input, KeyCode::F11, m),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert_eq!(
            press(&mut input, KeyCode::F11, m),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert!(release(&mut input, KeyCode::F11, m).is_empty());

        // Cmd+O с модальным диалогом и Cmd+Ctrl+F с переходом fullscreen:
        // потерянный release не блокирует повторную команду.
        assert_eq!(
            press(&mut input, KeyCode::KeyO, super_key),
            vec![InputAction::Command(AppCommand::OpenFile)]
        );
        assert_eq!(
            press(&mut input, KeyCode::KeyO, super_key),
            vec![InputAction::Command(AppCommand::OpenFile)]
        );
        assert!(release(&mut input, KeyCode::KeyO, super_key).is_empty());
        assert_eq!(
            press(&mut input, KeyCode::KeyF, super_control),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert_eq!(
            press(&mut input, KeyCode::KeyF, super_control),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert!(release(&mut input, KeyCode::KeyF, super_control).is_empty());

        // Автоповтор (repeat=true) игнорируется и для hotkey, и для обычных клавиш,
        // в том числе после отпускания/потери release.
        let mut input = InputState::new();
        assert!(press_repeat(&mut input, KeyCode::F11, m).is_empty());
        assert!(press_repeat(&mut input, KeyCode::KeyO, super_key).is_empty());
        assert!(press_repeat(&mut input, KeyCode::KeyA, m).is_empty());

        assert_eq!(
            press(&mut input, KeyCode::KeyA, m),
            vec![key(SpectrumKey::A, true)]
        );
        assert!(press_repeat(&mut input, KeyCode::KeyA, m).is_empty());
        assert_eq!(
            release(&mut input, KeyCode::KeyA, m),
            vec![key(SpectrumKey::A, false)]
        );
        assert!(press_repeat(&mut input, KeyCode::KeyA, m).is_empty());
        assert_eq!(
            press(&mut input, KeyCode::KeyA, m),
            vec![key(SpectrumKey::A, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::KeyA, m),
            vec![key(SpectrumKey::A, false)]
        );
    }

    #[test]
    fn tab_turbo_and_focus_lost() {
        let mut input = InputState::new();
        let m = none();

        assert!(!input.turbo());
        assert_eq!(
            press(&mut input, KeyCode::Tab, m),
            vec![InputAction::Turbo(true)]
        );
        assert!(input.turbo());
        assert!(press(&mut input, KeyCode::Tab, m).is_empty());
        assert!(input.turbo());
        assert_eq!(
            release(&mut input, KeyCode::Tab, m),
            vec![InputAction::Turbo(false)]
        );
        assert!(!input.turbo());
        assert!(release(&mut input, KeyCode::Tab, m).is_empty());

        // Зажимаем Space, LeftShift, Backspace, Tab и ArrowLeft.
        assert_eq!(
            press(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, true),
                InputAction::Kempston(JoystickState {
                    fire: true,
                    ..Default::default()
                }),
            ]
        );
        assert_eq!(
            press(&mut input, KeyCode::ShiftLeft, m),
            vec![key(SpectrumKey::CapsShift, true)]
        );
        assert_eq!(
            press(&mut input, KeyCode::Backspace, m),
            vec![key(SpectrumKey::Num0, true)]
        );
        assert_eq!(
            press(&mut input, KeyCode::Tab, m),
            vec![InputAction::Turbo(true)]
        );
        assert_eq!(
            press(&mut input, KeyCode::ArrowLeft, m),
            vec![
                key(SpectrumKey::Num5, true),
                InputAction::Kempston(JoystickState {
                    left: true,
                    fire: true,
                    ..Default::default()
                }),
            ]
        );
        assert!(input.turbo());

        assert_eq!(
            input.focus_lost(),
            vec![
                key(SpectrumKey::CapsShift, false),
                key(SpectrumKey::Num5, false),
                key(SpectrumKey::Num0, false),
                key(SpectrumKey::Space, false),
                InputAction::Kempston(JoystickState::default()),
                InputAction::Turbo(false),
            ]
        );
        assert!(!input.turbo());

        // Состояние очищено: повторный focus_lost пуст, старые release пусты,
        // новые нажатия снова работают.
        assert!(input.focus_lost().is_empty());
        assert!(release(&mut input, KeyCode::Space, m).is_empty());
        assert_eq!(
            press(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, true),
                InputAction::Kempston(JoystickState {
                    fire: true,
                    ..Default::default()
                }),
            ]
        );
        assert_eq!(
            release(&mut input, KeyCode::Space, m),
            vec![
                key(SpectrumKey::Space, false),
                InputAction::Kempston(JoystickState::default()),
            ]
        );
        assert_eq!(
            press(&mut input, KeyCode::Tab, m),
            vec![InputAction::Turbo(true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::Tab, m),
            vec![InputAction::Turbo(false)]
        );
    }

    #[test]
    fn modifiers_checked_from_argument() {
        let mut input = InputState::new();

        for mods in [
            ModifiersState::empty(),
            ModifiersState::SHIFT,
            ModifiersState::CONTROL,
            ModifiersState::SHIFT | ModifiersState::CONTROL,
        ] {
            assert_eq!(
                press(&mut input, KeyCode::KeyP, mods),
                vec![key(SpectrumKey::P, true)],
                "{mods:?}"
            );
            assert_eq!(
                release(&mut input, KeyCode::KeyP, mods),
                vec![key(SpectrumKey::P, false)],
                "{mods:?}"
            );
        }

        assert_eq!(
            press(&mut input, KeyCode::KeyP, ModifiersState::SUPER),
            vec![InputAction::Command(AppCommand::ToggleTape)]
        );
        assert!(release(&mut input, KeyCode::KeyP, ModifiersState::SUPER).is_empty());

        assert_eq!(
            press(&mut input, KeyCode::KeyF, ModifiersState::CONTROL),
            vec![key(SpectrumKey::F, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::KeyF, ModifiersState::CONTROL),
            vec![key(SpectrumKey::F, false)]
        );
        assert_eq!(
            press(
                &mut input,
                KeyCode::KeyF,
                ModifiersState::SUPER | ModifiersState::CONTROL
            ),
            vec![InputAction::Command(AppCommand::ToggleFullscreen)]
        );
        assert!(
            release(
                &mut input,
                KeyCode::KeyF,
                ModifiersState::SUPER | ModifiersState::CONTROL
            )
            .is_empty()
        );

        // Release использует привязку, сохранённую при нажатии, а не текущие модификаторы.
        assert_eq!(
            press(&mut input, KeyCode::KeyP, ModifiersState::empty()),
            vec![key(SpectrumKey::P, true)]
        );
        assert_eq!(
            release(&mut input, KeyCode::KeyP, ModifiersState::SUPER),
            vec![key(SpectrumKey::P, false)]
        );
    }
}
