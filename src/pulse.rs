//! Turns RMS levels from the mpv filter into the motion of the audio screen.
use std::{collections::VecDeque, time::Instant};

/// Seconds a level takes to travel from the logo to the outermost bar.
const WAVE: f64 = 0.6;

/// The output keeps the input channels bit for bit. The bass rides along in two extra
/// channels: the newest block and the one before it, which a 30 fps poll could miss.
pub fn filter(layout: &str, channels: i64, rate: i64) -> String {
    let join = |sep: &str, f: fn(i64) -> String| (0..channels).map(f).collect::<Vec<_>>().join(sep);
    // amerge reorders channels unless the layouts overlap, so reuse a channel the input has.
    let bass = if channels == 1 { "mono" } else { "FL" };
    let mix = join("+", |i| format!("c{i}"));
    let keep = join("|", |i| format!("c{i}=c{i}"));
    let block = rate * 1024 / 48000;
    // Sub bass below 80 Hz sustains between kicks in dense mixes and hides them.
    format!(
        "@v:lavfi=[asplit[a][b];\
         [b]pan={bass}|c0<{mix},highpass=f=80,highpass=f=80,lowpass=f=150,asplit[m][n];\
         [n]adelay={block}S[d];\
         [a][d][m]amerge=inputs=3,asetnsamples={block}:p=0,\
         astats=metadata=1:reset=1:measure_perchannel=RMS_level:measure_overall=none,\
         pan={layout}|{keep}]"
    )
}

/// Reads mpv's `{"lavfi.astats.1.RMS_level":"-9.1",…}` as linear loudness and
/// the bass of the previous and the newest block.
fn parse(metadata: &str) -> Option<(f64, [f64; 2])> {
    let mut levels = metadata
        .split(".RMS_level\":\"")
        .skip(1)
        .map(|s| {
            let db: f64 = s.split('"').next()?.parse().ok()?;
            // -inf becomes 0. NaN must not reach the smoothing filters.
            (!db.is_nan()).then(|| 10f64.powf(db.min(0.) / 20.))
        })
        .collect::<Option<Vec<_>>>()?;
    let bass = levels.split_off(levels.len().checked_sub(2)?);
    let power = levels.iter().map(|v| v * v).sum::<f64>() / levels.len() as f64;
    (!levels.is_empty()).then(|| (power.sqrt(), [bass[0], bass[1]]))
}

struct Hit {
    found: f64,
    /// When the bass was loudest.
    time: f64,
    bass: f64,
    /// From 0 to 1.
    strength: f64,
}

/// Finds bass hits by their rise from the last dip and moves each to its loudest block.
#[derive(Default)]
struct Beat {
    time: f64,
    average: f64,
    peak: f64,
    dip: f64,
    hits: VecDeque<Hit>,
}

impl Beat {
    fn push(&mut self, bass: f64, time: f64) {
        let dt = time - self.time;
        self.time = time;
        self.peak = bass.max(self.peak * (-dt / 6.).exp());
        // Kicks tower over the average. Noise barely does, so it fades out here.
        let punch = ((self.peak / self.average.max(1e-4) - 1.5) / 0.4).clamp(0., 1.);
        let rise = (bass - self.average) / (0.65 * self.peak.max(1e-3));
        let strength = rise.clamp(0., 1.) * punch;
        if bass > 0.003 && strength > 0.08 {
            match self.hits.back_mut() {
                Some(hit) if time - hit.found < 0.07 => {
                    if bass > hit.bass {
                        (hit.time, hit.bass, hit.strength) = (time, bass, strength);
                    }
                }
                last => {
                    if bass > self.dip * 1.5 && last.is_none_or(|hit| time - hit.found > 0.1) {
                        // The next hit needs a new dip.
                        self.dip = bass;
                        self.hits.push_back(Hit {
                            found: time,
                            time,
                            bass,
                            strength,
                        });
                    }
                }
            }
        }
        self.dip = bass.min(self.dip + (bass - self.dip) * (1. - (-dt / 0.1).exp()));
        // Over the last second, or over the whole track while it is shorter.
        self.average += (bass - self.average) * (1. - (-dt / time.clamp(dt.max(1e-3), 1.)).exp());
    }
}

struct Sample {
    time: f64,
    level: f64,
}

#[derive(Default)]
pub struct Pulse {
    /// Seconds between measuring a sound and hearing it.
    pub delay: f64,
    /// How much the hardest hit enlarges the logo.
    pub power: f64,
    /// Runs only during playback, so a pause keeps the wave in step with the audio buffer.
    clock: f64,
    tick: Option<Instant>,
    /// 0 is the still picture, 1 follows the sound.
    live: f64,
    raw: String,
    bass: f64,
    beat: Beat,
    loudest: f64,
    samples: VecDeque<Sample>,
}

impl Pulse {
    pub fn new(delay: f64) -> Self {
        Self {
            delay,
            power: 0.25,
            ..Default::default()
        }
    }

    /// Forgets the previous track.
    pub fn reset(&mut self) {
        *self = Self {
            power: self.power,
            live: self.live,
            tick: self.tick,
            ..Self::new(self.delay)
        };
    }

    /// Advances one screen frame. Returns whether another one is needed.
    pub fn advance(&mut self, playing: bool, metadata: Option<String>) -> bool {
        let now = Instant::now();
        let dt = self
            .tick
            .replace(now)
            .map_or(0., |t| (now - t).as_secs_f64());
        if playing {
            self.clock += dt;
            if let Some(raw) = metadata {
                self.measure(raw);
            }
        }
        let target = if playing && !self.samples.is_empty() {
            1.
        } else {
            0.
        };
        self.live += (target - self.live) * (1. - (-dt / 0.12).exp());
        if !playing && self.live < 0.005 {
            self.live = 0.;
            self.tick = None;
        }
        playing || self.live > 0.
    }

    fn measure(&mut self, raw: String) {
        let dt = self.clock - self.samples.back().map_or(0., |s| s.time);
        // Between audio blocks mpv repeats the last value. Digital silence repeats it too.
        if raw == self.raw && dt < 0.06 {
            return;
        }
        let Some((level, [previous, bass])) = parse(&raw) else {
            return;
        };
        self.raw = raw;
        self.loudest = level.max(self.loudest * (-dt / 6.).exp());
        let level = (level / self.loudest.max(0.003)).powi(2);
        // The previous block is news only if the last poll missed it.
        let missed = previous != self.bass;
        self.bass = bass;
        let dt = if missed { dt / 2. } else { dt };
        if missed {
            self.samples.push_back(Sample {
                time: self.clock - dt,
                level,
            });
            self.beat.push(previous, self.clock - dt);
        }
        self.samples.push_back(Sample {
            time: self.clock,
            level,
        });
        self.beat.push(bass, self.clock);
        let old = self.clock - self.delay - WAVE - 1.;
        while self.samples[0].time < old {
            self.samples.pop_front();
        }
        while self.beat.hits.front().is_some_and(|hit| hit.time < old) {
            self.beat.hits.pop_front();
        }
    }

    /// Logo size: a push, one 30 fps frame at full size, then a fall that ends before the next
    /// eighth note.
    pub fn logo(&self) -> f32 {
        // Hits are known `delay` ahead, so the push starts early and still peaks on the sound.
        const RISE: f64 = 0.066;
        const PEAK: f64 = 0.025;
        let now = self.clock - self.delay;
        let kick = self
            .beat
            .hits
            .iter()
            .map(|hit| {
                let t = now - hit.time - PEAK;
                hit.strength * (1. + t / RISE).clamp(0., 1.) * (-(t - 0.034).max(0.) / 0.06).exp()
            })
            .fold(0., f64::max);
        (1. + kick * self.power * self.live) as f32
    }

    /// Height factor of a bar at `t` from the logo (0) to the edge (1).
    pub fn bar(&self, t: f32) -> f32 {
        let time = self.clock - self.delay - t as f64 * WAVE;
        let next = self.samples.partition_point(|s| s.time <= time);
        let level = match (next.checked_sub(1), self.samples.get(next)) {
            (Some(i), Some(b)) => {
                let a = &self.samples[i];
                a.level + (b.level - a.level) * (time - a.time) / (b.time - a.time)
            }
            (Some(i), None) => self.samples[i].level,
            // The wave has not reached this bar yet.
            (None, _) => return 1.,
        };
        (1. + (0.15 + 1.1 * level - 1.) * self.live) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1024. / 48000.;

    fn hits(bass: impl Fn(f64) -> f64) -> VecDeque<Hit> {
        let mut beat = Beat::default();
        for i in 1..465 {
            beat.push(bass(i as f64 * DT), i as f64 * DT);
        }
        beat.hits
    }

    #[test]
    fn finds_kicks_but_not_hum_or_silence() {
        // Eighth notes at 138 BPM over a bass line, every other one weaker, loud and quiet.
        const NOTE: f64 = 60. / 138. / 2.;
        for gain in [1., 0.05] {
            let found = hits(|t| {
                let accent = if ((t / NOTE) as usize).is_multiple_of(2) {
                    0.4
                } else {
                    0.25
                };
                // The bass swells for 40 ms, so the first loud block is not the loudest.
                let t = t % NOTE;
                gain * (0.05 + accent * (t / 0.04).min(1.) * (-(t - 0.04).max(0.) / 0.04).exp())
            });
            assert_eq!(found.len(), (464. * DT / NOTE) as usize + 1);
            for (i, hit) in found.iter().enumerate().skip(10) {
                let late = hit.time - i as f64 * NOTE - 0.04;
                assert!(late.abs() < DT, "{i} {late}");
                assert_eq!(
                    hit.strength > 0.8,
                    i.is_multiple_of(2),
                    "{i} {}",
                    hit.strength
                );
            }
        }
        // A steady hum may only count once, when it starts.
        assert_eq!(hits(|_| 0.5).len(), 1);
        assert!(hits(|_| 0.).is_empty());
        // Ripple of a noisy but steady bass.
        let noise = hits(|t| 0.1 + 0.03 * (t * 31.).sin());
        assert!(noise.iter().skip(1).all(|hit| hit.time < 1.));
    }

    #[test]
    fn a_block_skipped_by_the_poll_still_counts() {
        let mut pulse = Pulse::default();
        for (previous, bass) in [(-60, -60), (-60, -60), (-10, -40), (-40, -50)] {
            pulse.clock += 2. * DT;
            pulse.measure(format!(
                r#"{{"a.1.RMS_level":"-9","a.2.RMS_level":"{previous}","a.3.RMS_level":"{bass}"}}"#
            ));
        }
        assert_eq!(pulse.beat.hits.len(), 1);
    }

    #[test]
    fn logo_rises_over_several_frames_and_peaks_after_the_hit() {
        let mut pulse = Pulse::new(0.22);
        pulse.live = 1.;
        pulse.beat.hits.push_back(Hit {
            found: 1.,
            time: 1.,
            bass: 1.,
            strength: 1.,
        });
        let mut at = |t: f64| {
            pulse.clock = 1.22 + t;
            pulse.logo()
        };
        assert_eq!(at(-0.05), 1.);
        assert!((at(0.04) - 1.25).abs() < 1e-6);
        // Deflated before the next eighth note at 138 BPM starts to push.
        assert!(at(0.04 + 0.217 - 0.066) < 1.03);
        for ms in -100..300 {
            let t = ms as f64 / 1000.;
            assert!((at(t + 1. / 30.) - at(t)).abs() < 0.13, "{ms}");
        }
    }

    #[test]
    fn parses_levels() {
        let raw = r#"{"lavfi.astats.1.RMS_level":"-20.0","lavfi.astats.2.RMS_level":"-20.0","lavfi.astats.3.RMS_level":"-20.0","lavfi.astats.4.RMS_level":"-inf"}"#;
        let (level, [previous, bass]) = parse(raw).unwrap();
        assert!((level - 0.1).abs() < 1e-9 && previous == 0.1 && bass == 0.);
        for bad in [
            "",
            "{}",
            &raw.replace("-inf", "nan"),
            &raw.replace("-inf", "x"),
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn silence_stays_finite_and_still() {
        let mut pulse = Pulse::default();
        let silent = r#"{"lavfi.astats.1.RMS_level":"-inf","lavfi.astats.2.RMS_level":"-inf","lavfi.astats.3.RMS_level":"-inf"}"#;
        pulse.live = 1.;
        for _ in 0..100 {
            pulse.clock += DT;
            pulse.measure(silent.into());
        }
        assert_eq!(pulse.logo(), 1.);
        assert_eq!(pulse.bar(0.), 0.15);
        assert_eq!(pulse.bar(0.9), 0.15);
    }
}
