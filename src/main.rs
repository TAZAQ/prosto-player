#![cfg_attr(windows, windows_subsystem = "windows")]

mod instance;
mod locale;
mod player;
mod plugins;
mod pulse;
mod queue;
mod ui;
mod video;

use eframe::egui::{self, Key, ViewportCommand as Cmd};
use instance::{Instance, Selection};
use locale::tr;
use player::Player;
use plugins::{
    Host,
    v1::{Event, Message},
};
use std::{
    path::PathBuf,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use video::Aspect;

fn main() {
    locale::load();
    #[cfg(target_os = "linux")]
    // Set user locales before threads start. GTK must not reset mpv's LC_NUMERIC=C later.
    unsafe {
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
        gtk_sys::gtk_disable_setlocale();
    }
    if let Err(e) = run() {
        eprintln!("{e}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Prosto Player")
            .set_description(format!(
                "{}\n{e}",
                tr(
                    "Could not start Prosto Player.",
                    "Ошибка запуска Prosto Player."
                )
            ))
            .show();
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let paths = std::env::args_os()
        .skip(1)
        .map(std::path::absolute)
        .collect::<Result<Vec<_>, _>>()?;
    let Some(instance) = Instance::start(&paths)? else {
        return Ok(());
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("prosto-player")
            .with_icon(icon.clone())
            .with_decorations(false)
            .with_inner_size([1040., 610.])
            .with_min_inner_size([480., 300.]),
        centered: true,
        // Wayland has no standard always-on-top request. Prefer XWayland if available.
        #[cfg(target_os = "linux")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            if std::env::var_os("DISPLAY").is_some_and(|s| !s.is_empty()) {
                builder.with_x11();
            }
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Prosto Player",
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            let logo = ui::setup(ctx, icon);
            let player = Player::new(ctx)?;
            let incoming = instance.listen(ctx.clone())?;
            let mut selection = Selection::default();
            selection.push(paths, Instant::now());
            Ok(Box::new(App {
                player,
                plugins: plugins::PLUGINS
                    .iter()
                    .map(|&run| Host::start(run, ctx))
                    .collect(),
                incoming,
                selection,
                logo,
                panel: None,
                pinned: false,
                fullscreen: false,
                last_input: Instant::now(),
            }))
        }),
    )?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Speed,
    Settings,
    Language,
    About,
    Aspect,
    Queue,
}

struct App {
    player: Player,
    // Fields drop in order: mpv stops reading the streams before the plugins exit.
    plugins: Vec<Host>,
    incoming: Receiver<Vec<PathBuf>>,
    selection: Selection,
    logo: egui::TextureHandle,
    panel: Option<Panel>,
    pinned: bool,
    fullscreen: bool,
    last_input: Instant,
}

impl App {
    fn open(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title(tr("Open media files", "Открыть медиафайлы"))
            .pick_files()
        {
            self.player.add(paths, true);
        }
    }

    fn toggle_panel(&mut self, panel: Panel) {
        self.panel = (self.panel != Some(panel)).then_some(panel);
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(Cmd::Fullscreen(self.fullscreen));
    }

    fn pin(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY").is_none_or(|s| s.is_empty()) {
            self.player.notify(tr(
                "Always on top requires X11 or XWayland",
                "Для закрепления окна нужен X11 или XWayland",
            ));
            return;
        }
        self.pinned = !self.pinned;
        ctx.send_viewport_cmd(Cmd::WindowLevel(if self.pinned {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
    }

    fn toggle_play(&mut self) {
        if self.player.queue.items.is_empty() {
            self.open();
        } else {
            self.player.toggle();
        }
    }

    fn input(&mut self, ctx: &egui::Context) {
        let paths: Vec<_> = ctx
            .input_mut(|i| std::mem::take(&mut i.raw.dropped_files))
            .into_iter()
            .filter_map(|f| f.path)
            .collect();
        if !paths.is_empty() {
            self.player.add(paths, false);
        }
        let (keys, scroll, moved) = ctx.input(|i| {
            let keys: Vec<_> = i
                .events
                .iter()
                .filter_map(|e| {
                    if let egui::Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        modifiers,
                        repeat,
                        ..
                    } = e
                    {
                        let k = physical_key.unwrap_or(*key);
                        if !repeat
                            || matches!(
                                k,
                                Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
                            )
                        {
                            return Some((k, *modifiers));
                        }
                    }
                    None
                })
                .collect();
            (
                keys,
                i.raw_scroll_delta.y,
                i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down(),
            )
        });
        if moved || !keys.is_empty() || scroll != 0. {
            self.last_input = Instant::now();
        }
        if scroll != 0. && self.panel.is_none() {
            self.player
                .set_volume(self.player.volume + scroll.signum() as f64 * 5.);
            self.player.notify(format!(
                "{}  {}%",
                tr("Volume", "Громкость"),
                self.player.volume
            ));
        }
        // Typing in a plugin's text field must not trigger player shortcuts.
        if ctx
            .memory(|m| m.focused())
            .is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some())
        {
            return;
        }
        for (key, mods) in keys {
            let p = &mut self.player;
            match key {
                Key::O if mods.command => self.open(),
                Key::Space if !ctx.wants_keyboard_input() => self.toggle_play(),
                Key::K => self.toggle_play(),
                Key::L => self.toggle_panel(Panel::Queue),
                Key::F | Key::F11 => self.toggle_fullscreen(ctx),
                Key::Escape if self.panel.is_some() => self.panel = None,
                Key::Escape if self.fullscreen => self.toggle_fullscreen(ctx),
                Key::T => self.pin(ctx),
                Key::M => p.mute(),
                Key::A => {
                    p.set_aspect(match p.aspect {
                        Aspect::Original => Aspect::Crop,
                        Aspect::Crop => Aspect::Stretch,
                        Aspect::Stretch => Aspect::Original,
                    });
                    p.notify(p.aspect.label());
                }
                Key::Period | Key::Comma if mods.shift_only() => {
                    p.set_speed(p.speed + if key == Key::Period { 0.05 } else { -0.05 });
                }
                Key::Period | Key::Comma if mods.is_none() => p.step_frame(key == Key::Period),
                Key::N => p.step(1),
                Key::P => p.step(-1),
                Key::ArrowRight | Key::ArrowLeft if !p.finished && p.queue.current.is_some() => {
                    let secs = if key == Key::ArrowRight { 5. } else { -5. };
                    p.check(p.engine.seek_relative(secs));
                }
                Key::ArrowUp => p.set_volume(p.volume + 5.),
                Key::ArrowDown => p.set_volume(p.volume - 5.),
                _ => {}
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.player.events(ctx);
        for (i, plugin) in self.plugins.iter_mut().enumerate() {
            for event in plugin.poll() {
                match event {
                    Event::Add { streams } => {
                        if let Err(rejected) = self.player.add_streams(i, streams) {
                            for stream in rejected {
                                plugin.send(Message::Removed { id: stream.id });
                            }
                        }
                    }
                    Event::Error { text } => self.player.notify(text),
                    // Host keeps the view itself.
                    Event::View { .. } => {}
                }
            }
        }
        let now = Instant::now();
        for paths in self.incoming.try_iter() {
            self.last_input = now;
            self.selection.push(paths, now);
        }
        if let Some(paths) = self.selection.take_ready(now, ctx) {
            self.player.add(paths, true);
        }
        self.input(ctx);
        self.player.animate(ctx);
        let hide = self.player.video_ratio.is_some() && self.panel.is_none() && !self.player.paused;
        let timeout = Duration::from_millis(2400);
        let visible = !hide || self.last_input.elapsed() < timeout;
        if hide && visible {
            ctx.request_repaint_after(timeout.saturating_sub(self.last_input.elapsed()));
        }
        if !visible {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                self.draw(ui, visible);
            });
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.player.engine.detach_render();
    }
}
