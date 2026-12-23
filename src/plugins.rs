// Plugins are compiled in. Contract and an example: docs/plugins-v1.md.
#[cfg(test)]
mod example;
pub mod v1;

use crate::{locale, tr};
use eframe::egui::Context;
use std::{
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use v1::{Element, Event, Message, Run};

pub const PLUGINS: &[Run] = &[];

const EXIT_TIMEOUT: Duration = Duration::from_secs(2);

/// The player's end of a running plugin.
pub struct Host {
    messages: Option<Sender<Message>>,
    events: Receiver<Event>,
    pub view: Vec<Element>,
    russian: Option<bool>,
}

impl Host {
    pub fn start(run: Run, ctx: &Context) -> Self {
        let (messages, inbox) = mpsc::channel();
        let (outbox, sent) = mpsc::channel();
        let (forward, events) = mpsc::channel();
        thread::spawn(move || run(inbox, outbox));
        // Wakes the window, so that plugins need not know about it.
        let ctx = ctx.clone();
        thread::spawn(move || {
            for event in sent {
                if forward.send(event).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            drop(forward);
            ctx.request_repaint();
        });
        Self {
            messages: Some(messages),
            events,
            view: Vec::new(),
            russian: None,
        }
    }

    pub fn send(&self, message: Message) {
        // A plugin that has already stopped is reported by poll().
        if let Some(messages) = &self.messages {
            let _ = messages.send(message);
        }
    }

    pub fn poll(&mut self) -> Vec<Event> {
        let russian = locale::russian();
        if self.russian.replace(russian) != Some(russian) {
            self.send(Message::Language {
                code: if russian { "ru" } else { "en" }.into(),
            });
        }
        let mut events = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(Event::View { elements }) => self.view = elements,
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.messages.take().is_some() {
                        self.view.clear();
                        events.push(Event::Error {
                            text: tr("A plugin has stopped", "Плагин остановился").into(),
                        });
                    }
                    break;
                }
            }
        }
        events
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // Closing the channel asks the plugin to exit, and it closes its own when done.
        self.messages.take();
        let deadline = Instant::now() + EXIT_TIMEOUT;
        while let Some(left) = deadline.checked_duration_since(Instant::now())
            && self.events.recv_timeout(left).is_ok()
        {}
    }
}

#[cfg(test)]
mod tests {
    use super::{example, v1::*, *};
    use crate::{
        App, Panel,
        instance::Selection,
        player::tests::{self as player, headless, serve},
        queue::Item,
        ui,
    };
    use eframe::{
        App as _,
        egui::{self, Context, Key, Modifiers, PointerButton, Shape},
    };
    use std::sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering::Relaxed},
    };

    fn app(ctx: &Context, run: Run) -> App {
        let icon = include_bytes!("../assets/icon.png");
        App {
            logo: ui::setup(ctx, eframe::icon_data::from_png_bytes(icon).unwrap()),
            player: headless(),
            plugins: vec![Host::start(run, ctx)],
            incoming: mpsc::channel().1,
            selection: Selection::default(),
            panel: None,
            pinned: false,
            fullscreen: false,
            last_input: Instant::now(),
        }
    }

    const MINIMIZED: &str = "minimized";

    fn frame(app: &mut App, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1040., 610.),
            )),
            events,
            ..Default::default()
        };
        let window = input.viewports.get_mut(&input.viewport_id).unwrap();
        window.minimized = ctx.data(|d| d.get_temp(MINIMIZED.into()));
        ctx.run(input, |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    }

    fn locate(output: &egui::FullOutput, text: &str) -> Option<egui::Pos2> {
        output.shapes.iter().rev().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
    }

    fn click(app: &mut App, ctx: &Context, text: &str) {
        let pos = locate(&frame(app, ctx, vec![]), text)
            .unwrap_or_else(|| panic!("no «{text}» on screen"));
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
            frame(app, ctx, vec![event]);
        }
    }

    fn find(app: &mut App, ctx: &Context, link: &str) {
        app.panel = Some(Panel::Queue);
        click(app, ctx, "Link");
        // The letters M and L are also player shortcuts.
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let text = egui::Event::Text(link.into());
        frame(app, ctx, vec![key(Key::M), key(Key::L), text]);
        assert!(!app.player.muted && app.panel == Some(Panel::Queue));
        click(app, ctx, "Find");
        app.panel = None;
    }

    /// Like a real window, draws only the frames that somebody has requested.
    struct Window {
        app: App,
        ctx: Context,
        due: Arc<Mutex<Option<Instant>>>,
    }

    impl Window {
        fn new(run: Run) -> Self {
            let ctx = Context::default();
            let due = Arc::new(Mutex::new(None));
            let next = due.clone();
            ctx.set_request_repaint_callback(move |info| {
                let at = Instant::now() + info.delay;
                let mut next = next.lock().unwrap();
                *next = Some(next.map_or(at, |old: Instant| old.min(at)));
            });
            Self {
                app: app(&ctx, run),
                ctx,
                due,
            }
        }

        fn wait(&mut self, done: impl Fn(&App, &egui::FullOutput) -> bool) {
            let start = Instant::now();
            let mut output = frame(&mut self.app, &self.ctx, vec![]);
            while !done(&self.app, &output) {
                assert!(start.elapsed().as_secs() < 2, "no wakeup");
                let mut due = self.due.lock().unwrap();
                let ready = due.take_if(|at| *at <= Instant::now()).is_some();
                drop(due);
                if ready {
                    output = frame(&mut self.app, &self.ctx, vec![]);
                }
                thread::sleep(Duration::from_millis(5));
            }
        }

        fn wait_for(&mut self, text: &str) {
            self.wait(|_, output| locate(output, text).is_some());
        }

        fn click(&mut self, text: &str) {
            click(&mut self.app, &self.ctx, text);
        }

        fn find(&mut self, link: &str) {
            self.app.panel = Some(Panel::Queue);
            self.wait_for("Find");
            find(&mut self.app, &self.ctx, link);
        }
    }

    #[test]
    fn plugin_adds_streams_reports_errors_and_releases_them() {
        let mut w = Window::new(example::run);
        w.find(&serve(20, 20));
        w.app.panel = Some(Panel::Queue);
        w.wait_for("Серия 2");
        w.click("Серия 2");
        w.click("Add");
        w.app.panel = None;
        w.wait(|app, _| !app.player.queue.items.is_empty());
        let titles: Vec<_> = w.app.player.queue.items.iter().map(Item::title).collect();
        assert_eq!(titles, ["Серия 1", "Серия 3"]);
        assert_eq!(w.app.player.queue.current, Some(0));

        w.app.panel = Some(Panel::Queue);
        w.wait_for("Files in use: 2");
        // The last cross on screen removes the last playlist item.
        w.click("×");
        w.wait_for("Files in use: 1");
        w.click("×");
        w.wait(|_, output| locate(output, "Files in use: 1").is_none());
        assert!(w.app.player.queue.items.is_empty());

        w.app.player.toast = None;
        w.find("magnet:");
        w.wait(|app, _| app.player.toast.is_some());
        assert!(w.app.panel.is_none());
        assert_eq!(w.app.player.toast.take().unwrap().0, "Unsupported link");
    }

    #[test]
    fn rejected_streams_are_released() {
        fn run(messages: Receiver<Message>, events: Sender<Event>) {
            let url = "file:///a.mkv".into();
            let item = Media {
                id: "released".into(),
                title: "Файл".into(),
                source: Source::Stream { url },
            };
            let items = vec![item];
            events.send(Event::Add { items }).unwrap();
            for message in messages {
                if let Message::Removed { id: text } = message {
                    // Let the window go idle, so that only this event can wake it.
                    thread::sleep(Duration::from_millis(500));
                    let elements = vec![Element::Text { text }];
                    events.send(Event::View { elements }).unwrap();
                }
            }
        }
        let mut w = Window::new(run);
        w.app.panel = Some(Panel::Queue);
        w.wait_for("released");
        assert!(w.app.player.toast.is_some());
    }

    #[test]
    fn plugin_file_plays_and_is_released_but_not_deleted() {
        fn path() -> std::path::PathBuf {
            std::env::temp_dir().join(format!("prosto-plugin-{}.wav", std::process::id()))
        }
        std::fs::write(path(), player::beats(20)).unwrap();
        let mut w = Window::new(|messages, events| {
            let path = path().to_str().unwrap().into();
            let item = Media {
                id: "released".into(),
                title: "Готовое видео".into(),
                source: Source::File { path },
            };
            let items = vec![item];
            events.send(Event::Add { items }).unwrap();
            for message in messages {
                if let Message::Removed { id: text } = message {
                    let elements = vec![Element::Text { text }];
                    events.send(Event::View { elements }).unwrap();
                }
            }
        });
        w.wait(|app, _| app.player.queue.current == Some(0));
        player::wait(&mut w.app.player, |p| p.position > 0.);
        assert_eq!(w.app.player.title(), "Готовое видео");
        w.app.panel = Some(Panel::Queue);
        w.click("×");
        w.wait_for("released");
        assert!(w.app.player.queue.items.is_empty() && path().is_file());
        std::fs::remove_file(path()).unwrap();
    }

    #[test]
    fn stopped_and_hung_plugins_do_not_block_the_player() {
        fn show(events: &Sender<Event>) {
            let text = "alive".into();
            let elements = vec![Element::Text { text }];
            events.send(Event::View { elements }).unwrap();
        }
        let mut w = Window::new(|messages, events| {
            show(&events);
            // Wait for the language and one more message.
            messages.iter().nth(1);
        });
        w.app.panel = Some(Panel::Queue);
        w.wait_for("alive");
        w.app.plugins[0].send(Message::Click { id: "stop".into() });
        w.wait(|_, output| locate(output, "alive").is_none());
        assert_eq!(w.app.player.toast.take().unwrap().0, "A plugin has stopped");

        let mut w = Window::new(|_messages, events| {
            show(&events);
            thread::sleep(Duration::from_secs(60));
        });
        w.app.panel = Some(Panel::Queue);
        w.wait_for("alive");
        let start = Instant::now();
        drop(w);
        assert!(start.elapsed() < EXIT_TIMEOUT * 2);
    }

    #[test]
    fn plugin_events_arrive_whatever_the_audio_screen_does() {
        let mut w = Window::new(|messages, events| {
            for message in messages {
                if let Message::Click { id: text } = message {
                    // Let the window go idle, so that only this event can wake it.
                    thread::sleep(Duration::from_millis(500));
                    events.send(Event::Error { text }).unwrap();
                }
            }
        });
        let items = vec![player::stream(serve(20, 20))];
        assert!(w.app.player.add_media(0, items).is_ok());
        let filter = |app: &App| app.player.engine.get_property::<String>("af").unwrap();
        for state in ["playing", "paused", "minimized"] {
            w.ctx
                .data_mut(|d| d.insert_temp(MINIMIZED.into(), state == "minimized"));
            w.app.player.pause(state == "paused");
            w.app.plugins[0].send(Message::Click { id: state.into() });
            w.wait(|app, _| app.player.toast.as_ref().is_some_and(|t| t.0 == state));
            assert_eq!(filter(&w.app).is_empty(), state == "minimized", "{state}");
        }
    }

    #[test]
    fn exit_stops_mpv_and_then_waits_for_plugins() {
        static ENGINE: OnceLock<Weak<mpv_engine::Engine>> = OnceLock::new();
        static CLEAN: AtomicBool = AtomicBool::new(false);
        let mut w = Window::new(|messages, _events| {
            for _ in messages {}
            let stopped = ENGINE.get().unwrap().upgrade().is_none();
            thread::sleep(Duration::from_millis(100));
            CLEAN.store(stopped, Relaxed);
        });
        let engine = Arc::downgrade(&w.app.player.engine);
        ENGINE.set(engine).unwrap();
        let items = vec![player::stream(serve(20, 20))];
        assert!(w.app.player.add_media(0, items).is_ok());
        // Exit in the middle of a stream with the level filter on.
        player::wait(&mut w.app.player, |p| p.pulse.bar(0.) != 1.);
        drop(w);
        assert!(CLEAN.load(Relaxed));
    }

    #[test]
    fn documentation_shows_the_tested_code() {
        let doc = include_str!("../docs/plugins-v1.md");
        for code in [
            include_str!("plugins/v1.rs").split_once("use ").unwrap().1,
            include_str!("plugins/example.rs"),
        ] {
            assert!(doc.contains(code), "update docs/plugins-v1.md");
        }
    }
}
