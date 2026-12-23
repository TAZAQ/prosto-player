use crate::tr;
use crate::{
    plugins::v1::{Media, Source},
    pulse::{self, Pulse},
    queue::{self, Item, Queue},
    video::{self, Aspect},
};
use eframe::egui;
use mpv_engine::{EndReason, Engine, PlaybackEvent, PropertyFormat, PropertyValue};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub struct Player {
    pub engine: Arc<Engine>,
    pub queue: Queue,
    pub paused: bool,
    pub finished: bool,
    pub duration: f64,
    pub position: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub stereo: bool,
    pub aspect: Aspect,
    pub video_ratio: Option<f32>,
    zoom: f64,
    pending_seek: Option<f64>,
    pub pending_toggle: Option<Instant>,
    pub last_toggle: Option<Instant>,
    pub toast: Option<(String, Instant)>,
    pub pulse: Pulse,
    /// Channel layout the level filter was built for.
    metered: Option<String>,
    /// The audio screen paces its own frames, so mpv events should not add more.
    paced: Arc<AtomicBool>,
    next_frame: Instant,
    /// Until then mpv may still report the previous file.
    loaded: bool,
}

fn configured() -> mpv_engine::EngineBuilder {
    Engine::video()
        // Let mpv schedule frames so the window thread never waits for the next timestamp.
        .property("video-timing-offset", "0")
        // Avoid black frames during resize on Mesa llvmpipe with mpv 0.37.
        .property("gpu-dumb-mode", "yes")
        .property("keep-open", "no")
        .property("hr-seek", "yes")
        .property("hwdec", "auto-copy")
        .property("audio-channels", "stereo")
        .property("volume", "75")
        .property("ytdl", "no")
        .property("access-references", "no")
        .property("load-scripts", "no")
        .property("osc", "no")
        .property("osd-level", "0")
}

impl Player {
    pub fn new(ctx: &egui::Context) -> mpv_engine::Result<Self> {
        let engine = configured().build()?;
        let paced = Arc::new(AtomicBool::new(false));
        video::attach(&engine, ctx, paced.clone())?;
        Ok(Self {
            paced,
            ..Self::from_engine(engine)?
        })
    }

    fn from_engine(engine: Engine) -> mpv_engine::Result<Self> {
        engine.observe("time-pos", PropertyFormat::Double)?;
        engine.observe("duration", PropertyFormat::Double)?;
        engine.observe("video-dec-params/aspect", PropertyFormat::Double)?;
        engine.observe("eof-reached", PropertyFormat::Flag)?;
        // Levels are measured before mpv's audio buffer. The other 20 ms were tuned by ear.
        let buffer = engine.get_property::<f64>("audio-buffer").unwrap_or(0.2);
        Ok(Self {
            pulse: Pulse::new(buffer + 0.02),
            metered: None,
            paced: Arc::default(),
            next_frame: Instant::now(),
            loaded: false,
            engine: Arc::new(engine),
            queue: Queue::default(),
            paused: true,
            finished: false,
            duration: 0.,
            position: 0.,
            volume: 75.,
            muted: false,
            speed: 1.,
            stereo: true,
            aspect: Aspect::Original,
            video_ratio: None,
            zoom: 0.,
            pending_seek: None,
            pending_toggle: None,
            last_toggle: None,
            toast: None,
        })
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    pub fn check(&mut self, result: mpv_engine::Result<()>) -> bool {
        if let Err(e) = result {
            self.notify(format!(
                "{} · {e}",
                tr("Playback error", "Ошибка воспроизведения")
            ));
            return false;
        }
        true
    }

    pub fn add(&mut self, paths: Vec<PathBuf>, play_now: bool) {
        let added = self.queue.add(paths);
        self.added(added, play_now);
    }

    /// Hands the items back if they are rejected.
    pub fn add_media(&mut self, plugin: usize, items: Vec<Media>) -> Result<(), Vec<Media>> {
        let bad = items.iter().find_map(|media| {
            let (valid, reason) = match &media.source {
                // mpv would also accept file paths and its own pseudo-protocols here.
                Source::Stream { url } => (
                    url.starts_with("http://") || url.starts_with("https://"),
                    tr("expected an HTTP address", "нужен адрес HTTP"),
                ),
                Source::File { path } => (
                    Path::new(path).is_absolute() && queue::is_media(Path::new(path)),
                    tr("file unavailable", "файл недоступен"),
                ),
            };
            (!valid).then_some((media, reason))
        });
        if let Some((media, reason)) = bad {
            self.notify(format!(
                "{} «{}»: {reason}",
                tr("Could not open", "Не удалось открыть"),
                media.title,
            ));
            return Err(items);
        }
        let first = self.queue.items.len();
        let items = items.into_iter();
        self.queue
            .items
            .extend(items.map(|media| Item::Plugin { plugin, media }));
        self.added(Ok(first), false);
        Ok(())
    }

    fn added(&mut self, added: Result<usize, String>, play_now: bool) {
        match added {
            Ok(first) if play_now || self.finished || self.queue.current.is_none() => {
                self.play(first)
            }
            Ok(first) => self.notify(format!(
                "{} · {}",
                tr("Added to playlist", "Добавлено в плейлист"),
                self.queue.items.len() - first
            )),
            Err(msg) => self.notify(msg),
        }
    }

    pub fn title(&self) -> String {
        self.queue
            .current
            .map(|i| self.queue.items[i].title())
            .unwrap_or_else(|| "Prosto Player".into())
    }

    pub fn play(&mut self, i: usize) {
        let Some(item) = self.queue.items.get(i) else {
            return;
        };
        let source = match item {
            Item::Local(path) => path.to_str(),
            Item::Plugin { media, .. } => match &media.source {
                Source::Stream { url } => Some(url.as_str()),
                Source::File { path } => Some(path.as_str()),
            },
        };
        let Some(source) = source else {
            self.notify(tr(
                "File paths must use UTF-8",
                "Путь к файлу должен быть в UTF-8",
            ));
            return;
        };
        let keep_open = if item.is_stream() { "yes" } else { "no" };
        // The next track may have other channels. The filter is rebuilt once they are known.
        let source = source.to_owned();
        self.unmeter();
        self.loaded = false;
        self.pulse.reset();
        // Set after loading: the previous stream may still be held at its end.
        let result = self
            .engine
            .load(&source)
            .and_then(|()| self.engine.set_property("keep-open", keep_open));
        if self.check(result) {
            self.pending_seek = None;
            self.queue.current = Some(i);
            self.finished = false;
            self.video_ratio = None;
            self.duration = 0.;
            self.position = 0.;
            self.pause(false);
        }
    }

    fn unmeter(&mut self) {
        if self.metered.take().is_some() {
            let _ = self.engine.set_property("af", "");
        }
    }

    /// Feeds the audio screen. Measures only while it is visible and playing.
    pub fn animate(&mut self, ctx: &egui::Context) {
        let shown = self.queue.current.is_some()
            && !self.finished
            && self.video_ratio.is_none()
            && !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if !shown {
            self.unmeter();
        }
        let playing = shown && self.loaded && !self.paused;
        let metadata = playing.then(|| self.meter()).flatten();
        let paced = self.pulse.advance(playing, metadata) && self.video_ratio.is_none();
        self.paced.store(paced, Ordering::Relaxed);
        if paced {
            const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);
            let now = Instant::now();
            // Input may draw extra frames. They must not shift the frame grid.
            if now >= self.next_frame {
                self.next_frame += FRAME;
                if self.next_frame < now {
                    self.next_frame = now + FRAME;
                }
            }
            // egui subtracts the predicted frame time from every delay.
            let early = ctx.input(|i| Duration::from_secs_f32(i.predicted_dt));
            ctx.request_repaint_after(self.next_frame - now + early);
        }
    }

    fn meter(&mut self) -> Option<String> {
        let get = |name| self.engine.get_property::<i64>(name);
        let layout = self.engine.get_property("audio-params/channels").ok()?;
        if self.metered.as_ref() != Some(&layout) {
            // The first video frame may arrive later than the audio.
            if get("current-tracks/video/id").is_ok() {
                return None;
            }
            let channels = get("audio-params/channel-count").ok()?;
            let rate = get("audio-params/samplerate").ok()?;
            let filter = pulse::filter(&layout, channels, rate);
            // Without the filter the sound plays as usual and the picture stays still.
            let _ = self.engine.command("af", &["add", &filter]);
            self.metered = Some(layout);
        }
        self.engine.get_property("af-metadata/v").ok()
    }

    pub fn remove(&mut self, i: usize) -> Option<Item> {
        let active = self.queue.current == Some(i);
        let removed = self.queue.remove(i);
        if active {
            if self.queue.items.is_empty() {
                self.pending_toggle = None;
                self.check(self.engine.stop());
                self.video_ratio = None;
                self.duration = 0.;
                self.position = 0.;
                self.finished = false;
                self.paused = true;
            } else {
                self.play(i.min(self.queue.items.len() - 1));
            }
        }
        removed
    }

    pub fn pause(&mut self, paused: bool) {
        self.pending_toggle = None;
        if self.check(self.engine.set_paused(paused)) {
            self.last_toggle =
                (self.video_ratio.is_some() && self.paused != paused).then(Instant::now);
            self.paused = paused;
        }
    }

    pub fn toggle(&mut self) {
        if self.finished {
            self.play(self.queue.current.unwrap_or(0));
        } else if self.queue.current.is_some() {
            self.pause(!self.paused);
        }
    }

    pub fn seek(&mut self, seconds: f64) {
        if self.finished
            && let Some(i) = self.queue.current
        {
            self.play(i);
            self.pending_seek = Some(seconds);
        } else {
            self.check(self.engine.seek_absolute(seconds));
        }
    }

    pub fn step_frame(&mut self, forward: bool) {
        if self.paused && self.video_ratio.is_some() && !self.finished {
            self.pending_toggle = None;
            self.last_toggle = None;
            let command = if forward {
                "frame-step"
            } else {
                "frame-back-step"
            };
            self.check(self.engine.command(command, &[]));
        }
    }

    pub fn step(&mut self, delta: isize) {
        if let Some(i) = self.queue.current {
            self.play(i.saturating_add_signed(delta));
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        let volume = volume.clamp(0., 100.);
        if self.check(self.engine.set_volume(volume)) {
            self.volume = volume;
            if self.muted {
                self.mute();
            }
        }
    }

    pub fn mute(&mut self) {
        if self.check(self.engine.set_muted(!self.muted)) {
            self.muted = !self.muted;
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        let speed = (speed.clamp(0.25, 3.) * 20.).round() / 20.;
        if self.check(self.engine.set_speed(speed)) {
            self.speed = speed;
        }
    }

    pub fn set_stereo(&mut self, stereo: bool) {
        let channels = if stereo { "stereo" } else { "auto-safe" };
        if self.check(self.engine.set_property("audio-channels", channels)) {
            self.stereo = stereo;
        }
    }

    pub fn set_aspect(&mut self, aspect: Aspect) {
        let ratio = if aspect == Aspect::Stretch {
            "21:9"
        } else {
            "-1"
        };
        if self.check(self.engine.set_property("video-aspect-override", ratio)) {
            self.aspect = aspect;
        }
    }

    pub fn draw_video(&mut self, ui: &egui::Ui, ratio: f32) {
        let window = ui.max_rect();
        let (frame, zoom) = if self.aspect == Aspect::Crop {
            video::crop(window, ratio)
        } else {
            (window, 0.)
        };
        if self.zoom != zoom && self.check(self.engine.set_property("video-zoom", zoom)) {
            self.zoom = zoom;
        }
        video::paint(ui, self.engine.clone());
        if frame != window {
            for (a, b) in [
                (window.left_top(), frame.left_bottom()),
                (frame.right_top(), window.right_bottom()),
                (window.left_top(), frame.right_top()),
                (frame.left_bottom(), window.right_bottom()),
            ] {
                ui.painter()
                    .rect_filled(egui::Rect::from_two_pos(a, b), 0, egui::Color32::BLACK);
            }
        }
    }

    // mpv reports a lost connection as a normal end. keep-open holds a stream there,
    // so the position can be compared with the duration.
    fn stream_ended(&mut self) {
        if !self.engine.get_property("eof-reached").unwrap_or(false) {
            return;
        }
        self.position = self.engine.position().unwrap_or(self.position);
        self.ended(self.duration - self.position > 5.);
        if self.finished {
            self.check(self.engine.stop());
        }
    }

    fn ended(&mut self, failed: bool) {
        self.pending_toggle = None;
        let Some(i) = self.queue.current else {
            return;
        };
        if failed {
            self.notify(format!(
                "{} «{}»",
                tr("Could not play", "Не удалось воспроизвести"),
                self.title()
            ));
        }
        // Stay on a broken stream so that the user can retry it.
        let hold = failed && self.queue.items[i].is_stream();
        if !hold && i + 1 < self.queue.items.len() {
            self.play(i + 1);
        } else {
            self.paused = true;
            self.finished = true;
            if !hold {
                self.position = self.duration;
            }
            self.video_ratio = None;
        }
    }

    pub fn events(&mut self, ctx: &egui::Context) {
        for event in self.engine.pump_events() {
            match event {
                PlaybackEvent::PropertyChanged {
                    name,
                    value: PropertyValue::Double(value),
                    ..
                } => match name.as_str() {
                    "duration" => self.duration = value,
                    "time-pos" => self.position = value,
                    "video-dec-params/aspect" if value > 0. => {
                        self.video_ratio = Some(value as f32)
                    }
                    _ => {}
                },
                PlaybackEvent::Loaded => {
                    self.loaded = true;
                    self.video_ratio = self
                        .engine
                        .get_property::<f64>("video-dec-params/aspect")
                        .ok()
                        .filter(|&v| v > 0.)
                        .map(|v| v as f32);
                    self.duration = self.engine.duration().unwrap_or_default();
                    if let Some(seconds) = self.pending_seek.take() {
                        self.check(self.engine.seek_absolute(seconds));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                        "{} — Prosto Player",
                        self.title()
                    )));
                }
                PlaybackEvent::PropertyChanged {
                    name,
                    value: PropertyValue::Flag(true),
                    ..
                } if name == "eof-reached" => self.stream_ended(),
                PlaybackEvent::Failed { .. } => self.ended(true),
                PlaybackEvent::Ended {
                    reason: EndReason::Eof,
                } => self.ended(false),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, TcpListener},
        thread,
        time::Duration,
    };

    pub fn headless() -> Player {
        let engine = configured()
            .property("ao", "null")
            .property("vo", "null")
            .build()
            .unwrap();
        Player::from_engine(engine).unwrap()
    }

    /// A WAV with a bass hit every half a second.
    pub fn beats(seconds: u32) -> Vec<u8> {
        const RATE: u32 = 8000;
        let size = RATE * seconds;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        // PCM, mono, 8 bits per sample.
        for field in [1u16, 1] {
            wav.extend(field.to_le_bytes());
        }
        for field in [RATE, RATE] {
            wav.extend(field.to_le_bytes());
        }
        for field in [1u16, 8] {
            wav.extend(field.to_le_bytes());
        }
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.extend((0..size).map(|n| {
            let t = (n % (RATE / 2)) as f64 / RATE as f64;
            let tone = |hz: f64| (t * hz * std::f64::consts::TAU).sin();
            (128. + 60. * (-t * 15.).exp() * (tone(50.) + tone(100.))) as u8
        }));
        wav
    }

    /// Serves a WAV of the given length but drops the connection after `sent` seconds.
    pub fn serve(seconds: u32, sent: u32) -> String {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for mut socket in listener.incoming().flatten() {
                let _ = socket.read(&mut [0; 4096]);
                let body = beats(seconds);
                let _ = write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(&body[..44 + 8000 * sent as usize]);
            }
        });
        url
    }

    fn media(title: &str, source: Source) -> Media {
        Media {
            id: String::new(),
            title: title.into(),
            source,
        }
    }

    pub fn stream(url: String) -> Media {
        media("Поток", Source::Stream { url })
    }

    fn file(path: &Path) -> Media {
        let path = path.to_str().unwrap().into();
        media("Файл плагина", Source::File { path })
    }

    pub fn wait(p: &mut Player, done: impl Fn(&Player) -> bool) {
        let ctx = egui::Context::default();
        let start = Instant::now();
        while !done(p) {
            assert!(start.elapsed().as_secs() < 15, "timed out: {:?}", p.toast);
            p.events(&ctx);
            p.animate(&ctx);
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn broken_streams_stay_current_and_can_be_retried() {
        let refused = {
            let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            format!("http://{}", socket.local_addr().unwrap())
        };
        for (url, played) in [(refused, 0.), (serve(20, 1), 0.5)] {
            let mut p = headless();
            assert!(
                p.add_media(0, vec![stream(url), stream(serve(1, 1))])
                    .is_ok()
            );
            for _ in 0..2 {
                wait(&mut p, |p| p.finished);
                assert_eq!(p.queue.current, Some(0));
                assert!(p.paused && p.position >= played && p.position < 5.);
                assert!(p.toast.take().unwrap().0.contains("Поток"));
                p.toggle();
                assert!(!p.finished);
            }
        }
    }

    #[test]
    fn plugins_add_only_http_streams() {
        let mut p = headless();
        for url in ["", "/a.mkv", "file:///a.mkv", "edl://a.mkv", "magnet:?xt=a"] {
            let streams = vec![stream("http://a".into()), stream(url.into())];
            assert_eq!(p.add_media(0, streams).unwrap_err().len(), 2);
            assert!(p.queue.items.is_empty() && p.toast.take().is_some());
        }
        // Everything outside plugins still treats an address as a missing local file.
        p.add(vec!["http://127.0.0.1/a".into()], true);
        assert!(p.queue.items.is_empty() && p.toast.is_some());
    }

    #[test]
    fn plugin_audio_moves_the_screen() {
        let path = std::env::temp_dir().join(format!("prosto-beats-{}.wav", std::process::id()));
        std::fs::write(&path, beats(20)).unwrap();
        let mut p = headless();
        let items = vec![stream(serve(20, 20)), file(&path)];
        assert!(p.add_media(0, items).is_ok());
        for i in 0..2 {
            wait(&mut p, |p| p.pulse.logo() > 1.05 && p.pulse.bar(0.) != 1.);
            assert!(p.queue.current == Some(i) && p.toast.is_none());
            p.step(1);
            assert_eq!(p.metered.is_none(), i == 0);
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn plugins_add_only_single_absolute_files() {
        let dir = std::env::temp_dir().join(format!("prosto-media-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let good = dir.join("Готовое видео.mkv");
        let playlist = dir.join("list.m3u8");
        for path in [&good, &playlist] {
            std::fs::write(path, "").unwrap();
        }
        // Tests run in the package folder, so this relative path does exist.
        let relative = Path::new("Cargo.toml");
        assert!(relative.is_file());
        let uri = PathBuf::from(format!("file://{}", good.display()));
        let missing = dir.join("missing.mkv");
        let mut p = headless();
        for bad in [&dir, &playlist, relative, &uri, &missing, Path::new("")] {
            let rejected = p.add_media(0, vec![file(&good), file(bad)]).unwrap_err();
            assert_eq!(rejected.len(), 2);
            assert!(p.queue.items.is_empty() && p.toast.take().is_some());
        }
        assert!(p.add_media(0, vec![file(&good)]).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn plugin_files_play_like_local_files() {
        let dir = std::env::temp_dir().join(format!("prosto-files-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let [broken, gone, good] = ["broken.mkv", "gone.wav", "good.wav"].map(|f| dir.join(f));
        std::fs::write(&broken, "not a video").unwrap();
        for path in [&gone, &good] {
            std::fs::write(path, beats(1)).unwrap();
        }
        let mut p = headless();
        let items = vec![
            stream(serve(1, 1)),
            file(&broken),
            file(&gone),
            file(&good),
            stream(serve(1, 1)),
        ];
        assert!(p.add_media(0, items).is_ok());
        std::fs::remove_file(gone).unwrap();
        for skipped in [1, 2] {
            wait(&mut p, |p| p.queue.current == Some(skipped + 1));
            assert!(p.toast.take().unwrap().0.contains("Файл плагина"));
        }
        wait(&mut p, |p| p.position > 0.);
        let keep_open = p.engine.get_property::<String>("keep-open").unwrap();
        assert_eq!(keep_open, "no");
        wait(&mut p, |p| p.finished);
        assert!(p.queue.current == Some(4) && p.toast.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn seeking_to_the_end_of_a_stream_is_not_a_failure() {
        for key in [false, true] {
            let mut p = headless();
            let streams = vec![stream(serve(20, 20)), stream(serve(20, 20))];
            assert!(p.add_media(0, streams).is_ok());
            wait(&mut p, |p| p.position > 0.);
            if key {
                p.engine.seek_relative(30.).unwrap();
            } else {
                p.seek(20.);
            }
            p.toast = None;
            wait(&mut p, |p| p.finished || p.queue.current == Some(1));
            assert!(!p.finished && p.toast.is_none());
        }
    }

    #[test]
    fn streams_end_normally_while_the_window_is_blocked() {
        let mut p = headless();
        assert!(p.add_media(0, vec![stream(serve(7, 7))]).is_ok());
        wait(&mut p, |p| p.position > 0.);
        // For example, by a file dialog.
        thread::sleep(Duration::from_secs(8));
        wait(&mut p, |p| p.finished);
        assert!(p.toast.is_none());
    }

    #[test]
    fn finished_streams_and_broken_files_advance() {
        let file = std::env::temp_dir().join(format!("prosto-broken-{}.mkv", std::process::id()));
        std::fs::write(&file, "not a video").unwrap();
        let mut p = headless();
        assert!(p.add_media(0, vec![stream(serve(1, 1))]).is_ok());
        p.add(vec![file.clone()], false);
        assert!(p.add_media(0, vec![stream(serve(1, 1))]).is_ok());
        p.toast = None;
        wait(&mut p, |p| p.queue.current == Some(1));
        assert!(p.toast.is_none());
        wait(&mut p, |p| p.queue.current == Some(2));
        assert!(p.toast.take().unwrap().0.contains("prosto-broken"));
        wait(&mut p, |p| p.finished);
        assert!(p.toast.is_none());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn mpv_accepts_player_options() {
        let engine = configured()
            .property("ao", "null")
            .property("vo", "null")
            .build()
            .unwrap();
        assert_eq!(
            engine.get_property::<f64>("video-timing-offset").unwrap(),
            0.
        );
        engine.set_property("audio-channels", "auto-safe").unwrap();
        engine.set_property("audio-channels", "stereo").unwrap();
        engine
            .set_property("video-aspect-override", "21:9")
            .unwrap();
        engine.set_property("video-aspect-override", "-1").unwrap();
        engine.set_speed(1.35).unwrap();
        assert_eq!(engine.speed(), Some(1.35));
    }

    #[test]
    fn level_filter_leaves_the_sound_untouched() {
        let dir = std::env::temp_dir().join(format!("prosto-filter-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for channels in [1u16, 2, 6] {
            // Every channel carries its own tone, so a swap or a leak shows up too.
            const RATE: u32 = 48000;
            let samples: Vec<u8> = (0..RATE * 20)
                .flat_map(|n| (0..channels).map(move |c| (n, c)))
                .flat_map(|(n, c)| {
                    {
                        let phase = n as f64 / RATE as f64 * (100 + 70 * c) as f64;
                        ((phase * std::f64::consts::TAU).sin() * 9000.) as i16
                    }
                    .to_le_bytes()
                })
                .collect();
            let frame = channels * 2;
            let mut wav = Vec::from(*b"RIFF");
            wav.extend((36 + samples.len() as u32).to_le_bytes());
            wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
            wav.extend(channels.to_le_bytes());
            wav.extend(RATE.to_le_bytes());
            wav.extend((RATE * frame as u32).to_le_bytes());
            wav.extend(frame.to_le_bytes());
            wav.extend(b"\x10\0data");
            wav.extend((samples.len() as u32).to_le_bytes());
            wav.extend(samples);
            let input = dir.join("tones.wav");
            std::fs::write(&input, wav).unwrap();

            let output = dir.join("out.pcm");
            let open = |ao: &str| {
                let engine = configured()
                    .property("vo", "null")
                    .property("ao", ao)
                    .property("ao-pcm-waveheader", "no")
                    .property("ao-pcm-file", output.to_str().unwrap())
                    .property("pause", "yes")
                    .build()
                    .unwrap();
                engine.load(input.to_str().unwrap()).unwrap();
                Player::from_engine(engine).unwrap()
            };
            let wait = |done: &mut dyn FnMut() -> bool| {
                let start = Instant::now();
                while !done() {
                    assert!(start.elapsed().as_secs() < 20, "{channels}");
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            let play = |filtered: bool| {
                let mut p = open("pcm");
                wait(&mut || {
                    p.engine
                        .get_property::<i64>("audio-params/samplerate")
                        .is_ok()
                });
                if filtered {
                    p.meter();
                    let af = p.engine.get_property::<String>("af").unwrap();
                    assert!(af.contains("astats"), "{channels}: {af}");
                }
                p.engine.set_paused(false).unwrap();
                wait(&mut || p.engine.is_idle());
                drop(p);
                std::fs::read(&output).unwrap()
            };
            let (plain, filtered) = (play(false), play(true));
            // mpv may round the end of the stream by a few samples of silence.
            let len = plain.len().min(filtered.len());
            assert!(len > RATE as usize * 20 && plain.len().abs_diff(filtered.len()) < 64);
            assert!(plain[..len] == filtered[..len], "{channels}");
            // The null output plays in real time, so the levels stay up long enough to read.
            let mut p = open("null");
            p.engine.set_paused(false).unwrap();
            wait(&mut || p.meter().is_some_and(|m| pulse::parse(&m).is_some()));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "generates a 5.1 fixture with ffmpeg"]
    fn downmix_and_advance_queue() {
        let dir = std::env::temp_dir().join(format!("prosto-audio-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let audio = dir.join("Шесть каналов.flac");
        let playlist = dir.join("Два трека.m3u8");
        assert!(
            std::process::Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440",
                    "-ac",
                    "6",
                    "-t",
                    "1.2"
                ])
                .arg(&audio)
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(&playlist, "Шесть каналов.flac\nШесть каналов.flac\n").unwrap();
        let engine = configured()
            .property("ao", "null")
            .property("vo", "null")
            .build()
            .unwrap();
        let ctx = egui::Context::default();
        let mut p = Player::from_engine(engine).unwrap();
        p.add(vec![playlist], true);
        let start = Instant::now();
        let mut heard = [false; 2];
        while !p.finished && start.elapsed().as_secs() < 6 {
            p.events(&ctx);
            if p.position > 0.1
                && !p.finished
                && let Ok(input) = p.engine.get_property::<i64>("audio-params/channel-count")
                && let Ok(count) = p
                    .engine
                    .get_property::<i64>("audio-out-params/channel-count")
            {
                assert_eq!(input, 6);
                assert_eq!(count, 2);
                heard[p.queue.current.unwrap()] = true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(p.finished);
        assert!(p.toast.is_none(), "{:?}", p.toast);
        assert_eq!(heard, [true, true]);
        p.seek(0.5);
        while p.position < 0.5 && start.elapsed().as_secs() < 8 {
            p.events(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!p.finished && p.position >= 0.5 && p.toast.is_none());
        drop(p);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
