use crate::tr;
use crate::{
    pulse::{self, Pulse},
    queue::Queue,
    video::{self, Aspect},
};
use eframe::egui;
use mpv_engine::{EndReason, Engine, PlaybackEvent, PropertyFormat, PropertyValue};
use std::{
    path::PathBuf,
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
        match self.queue.add(paths) {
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
            .and_then(|i| self.queue.items[i].file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Prosto Player".into())
    }

    pub fn play(&mut self, i: usize) {
        let Some(path) = self.queue.items.get(i) else {
            return;
        };
        let Some(path) = path.to_str() else {
            self.notify(tr(
                "File paths must use UTF-8",
                "Путь к файлу должен быть в UTF-8",
            ));
            return;
        };
        // The next track may have other channels. The filter is rebuilt once they are known.
        let path = path.to_owned();
        self.unmeter();
        self.loaded = false;
        self.pulse.reset();
        let result = self.engine.load(&path);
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

    pub fn remove(&mut self, i: usize) {
        let active = self.queue.current == Some(i);
        self.queue.remove(i);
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
                PlaybackEvent::Failed { .. }
                | PlaybackEvent::Ended {
                    reason: EndReason::Eof,
                } => {
                    self.pending_toggle = None;
                    let Some(i) = self.queue.current else {
                        continue;
                    };
                    if matches!(event, PlaybackEvent::Failed { .. }) {
                        self.notify(format!(
                            "{} «{}»",
                            tr("Could not play", "Не удалось воспроизвести"),
                            self.title()
                        ));
                    }
                    if i + 1 < self.queue.items.len() {
                        self.play(i + 1);
                    } else {
                        self.paused = true;
                        self.finished = true;
                        self.position = self.duration;
                        self.video_ratio = None;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
