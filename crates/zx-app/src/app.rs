//! Окно winit, вывод через softbuffer, ввод и главный цикл приложения.

use std::fs;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use rfd::FileDialog;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::args::AppArgs;
use crate::audio::AudioOutput;
use crate::input::{AppCommand, InputAction, InputState};
use crate::pacing::{PaceStep, Pacer};
use crate::render;
use crate::session::Session;

/// Запускает окно и главный цикл приложения.
pub fn run(args: AppArgs) -> Result<(), String> {
    let (audio, sample_rate) = match AudioOutput::start() {
        Ok(audio) => {
            let sample_rate = audio.sample_rate();
            (Some(audio), sample_rate)
        }
        Err(err) => {
            eprintln!("аудио недоступно, используется таймер 50.08 Гц: {err}");
            (None, 44_100)
        }
    };

    let rom = fs::read(&args.rom)
        .map_err(|err| format!("не удалось прочитать ROM '{}': {err}", args.rom.display()))?;
    let mut session = Session::new(&rom, sample_rate)
        .map_err(|err| format!("не удалось создать машину: {err}"))?;
    if let Some(path) = &args.file
        && let Err(err) = session.load_path(path)
    {
        eprintln!("{err}");
    }

    let audio_enabled = audio.is_some();
    let mut app = App {
        session,
        audio,
        input: InputState::new(),
        modifiers: ModifiersState::empty(),
        start: Instant::now(),
        pacer: Pacer::new(audio_enabled),
        scratch: Vec::new(),
        surface: None,
        _context: None,
        window: None,
        last_title: String::new(),
        presented: PresentTracker::new(),
        fatal_error: None,
    };

    let event_loop =
        EventLoop::new().map_err(|err| format!("не удалось создать цикл событий: {err}"))?;
    event_loop
        .run_app(&mut app)
        .map_err(|err| format!("ошибка цикла событий: {err}"))?;
    if let Some(err) = app.fatal_error.take() {
        return Err(err);
    }
    Ok(())
}

/// Последний успешно показанный кадр и размер поверхности.
///
/// Позволяет не запрашивать перерисовку из `about_to_wait`, если содержимое
/// кадра и размер окна не изменились; события ОС (`RedrawRequested`, resize)
/// по-прежнему рисуют безусловно.
struct PresentTracker {
    frame: Vec<u32>,
    size: Option<(u32, u32)>,
}

impl PresentTracker {
    fn new() -> Self {
        Self {
            frame: vec![0; render::FRAME_PIXELS],
            size: None,
        }
    }

    fn invalidate(&mut self) {
        self.size = None;
    }

    fn needs_redraw(&self, frame: &[u32], size: (u32, u32)) -> bool {
        self.size != Some(size) || self.frame.as_slice() != frame
    }

    fn mark_presented(&mut self, frame: &[u32], size: (u32, u32)) {
        if self.frame.len() == frame.len() {
            self.frame.copy_from_slice(frame);
        } else {
            self.frame = frame.to_vec();
        }
        self.size = Some(size);
    }
}

struct App {
    session: Session,
    audio: Option<AudioOutput>,
    input: InputState,
    modifiers: ModifiersState,
    start: Instant,
    pacer: Pacer,
    scratch: Vec<f32>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    _context: Option<Context<Arc<Window>>>,
    window: Option<Arc<Window>>,
    last_title: String,
    presented: PresentTracker,
    fatal_error: Option<String>,
}

impl App {
    fn sync_title(&mut self) {
        let title = self.session.title();
        if title == self.last_title {
            return;
        }
        if let Some(window) = &self.window {
            window.set_title(&title);
        }
        self.last_title = title;
    }

    fn load_path(&mut self, path: &Path) {
        if let Err(err) = self.session.load_path(path) {
            eprintln!("{err}");
        }
        self.sync_title();
    }

    fn toggle_fullscreen(&self) {
        if let Some(window) = &self.window {
            let fullscreen = if window.fullscreen().is_some() {
                None
            } else {
                Some(Fullscreen::Borderless(None))
            };
            window.set_fullscreen(fullscreen);
        }
    }

    fn apply_actions(&mut self, actions: Vec<InputAction>) {
        for action in actions {
            match action {
                InputAction::Key { key, pressed } => {
                    self.session.machine_mut().set_key(key, pressed);
                }
                InputAction::Kempston(joystick) => {
                    self.session.machine_mut().set_kempston(joystick);
                }
                InputAction::Turbo(enabled) => {
                    if let Some(audio) = &self.audio {
                        if enabled {
                            if let Err(err) = audio.set_paused(true) {
                                eprintln!("{err}");
                            }
                            audio.buffer().clear();
                        } else if let Err(err) = audio.set_paused(false) {
                            eprintln!("{err}");
                        }
                    }
                }
                InputAction::Command(command) => match command {
                    AppCommand::OpenFile => {
                        if let Some(path) = FileDialog::new()
                            .add_filter("ZX Spectrum", &["tap", "tzx", "sna", "z80"])
                            .pick_file()
                        {
                            self.load_path(&path);
                        }
                    }
                    AppCommand::Reset => {
                        self.session.reset();
                    }
                    AppCommand::ToggleTape => {
                        self.session.toggle_tape();
                    }
                    AppCommand::RewindTape => {
                        self.session.rewind_tape();
                    }
                    AppCommand::ToggleFullscreen => {
                        self.toggle_fullscreen();
                    }
                },
            }
        }
        self.sync_title();
    }

    fn redraw(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let size = window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        if let Err(err) = surface.resize(width, height) {
            eprintln!("ошибка изменения размера поверхности: {err}");
            self.presented.invalidate();
            return;
        }
        let frame = self.session.machine().framebuffer();
        match surface.buffer_mut() {
            Ok(mut buffer) => {
                if let Err(err) = render::scale_frame(
                    frame,
                    &mut buffer,
                    size.width as usize,
                    size.height as usize,
                ) {
                    eprintln!("ошибка отрисовки кадра: {err}");
                    self.presented.invalidate();
                    return;
                }
                if let Err(err) = buffer.present() {
                    eprintln!("ошибка показа кадра: {err}");
                    self.presented.invalidate();
                } else {
                    self.presented
                        .mark_presented(frame, (size.width, size.height));
                }
            }
            Err(err) => {
                eprintln!("ошибка получения буфера поверхности: {err}");
                self.presented.invalidate();
            }
        }
    }

    fn request_redraw_if_changed(&self) {
        let Some(window) = &self.window else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if self.presented.needs_redraw(
            self.session.machine().framebuffer(),
            (size.width, size.height),
        ) {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            self.presented.invalidate();
            window.request_redraw();
            return;
        }

        let title = self.session.title();
        let attributes = Window::default_attributes()
            .with_title(title.clone())
            .with_inner_size(LogicalSize::new(896.0, 624.0))
            .with_min_inner_size(LogicalSize::new(448.0, 312.0));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                self.fatal_error = Some(format!("не удалось создать окно: {err}"));
                event_loop.exit();
                return;
            }
        };
        let context = match Context::new(window.clone()) {
            Ok(context) => context,
            Err(err) => {
                self.fatal_error = Some(format!("не удалось создать контекст softbuffer: {err}"));
                event_loop.exit();
                return;
            }
        };
        let surface = match Surface::new(&context, window.clone()) {
            Ok(surface) => surface,
            Err(err) => {
                self.fatal_error =
                    Some(format!("не удалось создать поверхность softbuffer: {err}"));
                event_loop.exit();
                return;
            }
        };

        self.last_title = title;
        self.window = Some(window.clone());
        self._context = Some(context);
        self.surface = Some(surface);
        self.presented.invalidate();
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.presented.invalidate();
                if let Some(window) = &self.window {
                    if window.fullscreen().is_none() {
                        let min_scale = window.scale_factor().ceil().max(1.0) as u32;
                        if let Some((width, height)) =
                            render::proportional_window_size(size.width, size.height, min_scale)
                        {
                            let _ = window.request_inner_size(PhysicalSize::new(width, height));
                        }
                    }
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let actions =
                        self.input
                            .handle_key(code, event.state, self.modifiers, event.repeat);
                    self.apply_actions(actions);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::DroppedFile(path) => {
                self.load_path(&path);
            }
            WindowEvent::Focused(false) => {
                let actions = self.input.focus_lost();
                self.apply_actions(actions);
                self.modifiers = ModifiersState::empty();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now_ns = self.start.elapsed().as_nanos() as u64;
        let (queued_samples, sample_rate) = match &self.audio {
            Some(audio) => (audio.buffer().len(), audio.sample_rate()),
            None => (0, 44_100),
        };
        let turbo = self.input.turbo();
        match self.pacer.step(now_ns, queued_samples, sample_rate, turbo) {
            PaceStep::Run { frames, audio } => {
                for _ in 0..frames {
                    self.session.machine_mut().run_frame();
                }
                self.session.machine_mut().take_audio(&mut self.scratch);
                if audio && let Some(output) = &self.audio {
                    let _ = output.buffer().push_mono(&self.scratch);
                }
                self.scratch.clear();
                // Лента может остановиться сама в конце, без ввода пользователя.
                self.sync_title();
                self.request_redraw_if_changed();
                event_loop.set_control_flow(ControlFlow::Poll);
            }
            PaceStep::Wait(duration) => {
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + duration));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_tracker_skips_only_unchanged_frames_and_size() {
        let mut tracker = PresentTracker::new();
        let mut frame = vec![0u32; render::FRAME_PIXELS];
        let size = (896, 624);

        // Первый кадр всегда требует отрисовки.
        assert!(tracker.needs_redraw(&frame, size));
        tracker.mark_presented(&frame, size);
        assert!(!tracker.needs_redraw(&frame, size));

        // Изменение размера требует перерисовки даже при том же кадре.
        assert!(tracker.needs_redraw(&frame, (1000, 700)));
        // Изменение содержимого кадра требует перерисовки.
        frame[0] = 0xD7D7D7;
        assert!(tracker.needs_redraw(&frame, size));
        tracker.mark_presented(&frame, size);
        assert!(!tracker.needs_redraw(&frame, size));

        // Сброс (новое окно/resume/ошибка) снова включает перерисовку.
        tracker.invalidate();
        assert!(tracker.needs_redraw(&frame, size));
    }
}
