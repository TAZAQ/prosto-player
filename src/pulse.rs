//! Turns RMS levels from the mpv filter into the motion of the audio screen.
use std::{collections::VecDeque, time::Instant};

/// Seconds a level takes to travel from the logo to the outermost bar.
const WAVE: f64 = 0.6;

/// How much the hardest hit enlarges the logo.
const POWER: f64 = 0.25;

/// The output keeps the input channels bit for bit. The bass rides along in extra
/// channels, kick (80 to 150 Hz) and sub (30 to 75 Hz): first the block before the newest one,
/// which one screen frame could miss, then the newest.
pub fn filter(layout: &str, channels: i64, rate: i64) -> String {
    let join = |sep: &str, f: fn(i64) -> String| (0..channels).map(f).collect::<Vec<_>>().join(sep);
    let mix = join("+", |i| format!("c{i}"));
    let keep = join("|", |i| format!("c{i}=c{i}"));
    let block = rate * 1024 / 48000;
    // aformat matters if the layout changes within a file: until the filter is rebuilt, sound is
    // mixed to the old layout instead of losing channels.
    // amerge would reorder channels, but not when the layouts overlap, as [d] and [m] do.
    // Sub bass below 80 Hz sustains between kicks in dense mixes and hides them.
    format!(
        "@v:lavfi=[aformat=channel_layouts={layout},asplit[a][b];\
         [b]pan=mono|c0<{mix},asplit[k][s];\
         [k]highpass=f=80,highpass=f=80,lowpass=f=150[kick];\
         [s]highpass=f=30,highpass=f=30,lowpass=f=75,lowpass=f=75[sub];\
         [kick][sub]amerge=inputs=2,asplit[m][n];\
         [n]adelay={block}S:all=1[d];\
         [a][d][m]amerge=inputs=3,asetnsamples={block}:p=0,\
         astats=metadata=1:reset=1:measure_perchannel=RMS_level:measure_overall=none,\
         pan={layout}|{keep}]"
    )
}

/// Reads mpv's `{"lavfi.astats.1.RMS_level":"-9.1",…}` as linear loudness and
/// the kick and sub levels of the previous and the newest block.
pub fn parse(metadata: &str) -> Option<(f64, [[f64; 2]; 2])> {
    let mut levels = metadata
        .split(".RMS_level\":\"")
        .skip(1)
        .map(|s| {
            let db: f64 = s.split('"').next()?.parse().ok()?;
            // -inf becomes 0. NaN must not reach the smoothing filters.
            (!db.is_nan()).then(|| 10f64.powf(db.min(0.) / 20.))
        })
        .collect::<Option<Vec<_>>>()?;
    let bass = levels.split_off(levels.len().checked_sub(4)?);
    let power = levels.iter().map(|v| v * v).sum::<f64>() / levels.len() as f64;
    (!levels.is_empty()).then(|| (power.sqrt(), [[bass[0], bass[1]], [bass[2], bass[3]]]))
}

struct Hit {
    found: f64,
    /// When the bass was loudest.
    time: f64,
    bass: f64,
    /// From 0 to 1.
    strength: f64,
}

/// How many blocks after a note [`Beat`] looks at before accepting it.
const AHEAD: usize = 3;

/// Finds kicks by their rise from the last dip and moves each to its loudest block.
/// Bass notes between them show up as jumps of the logarithmic sub level (spectral flux).
#[derive(Default)]
struct Beat {
    time: f64,
    average: f64,
    peak: f64,
    dip: f64,
    hits: VecDeque<Hit>,
    sub_peak: f64,
    /// Mean square of kick and sub over the last three seconds.
    power: [f64; 2],
    /// Time, logarithmic sub level and its jump for the latest blocks.
    blocks: VecDeque<(f64, f64, f64)>,
    notes: VecDeque<Hit>,
}

impl Beat {
    fn push(&mut self, [bass, sub]: [f64; 2], time: f64) {
        let dt = time - self.time;
        self.time = time;
        self.peak = bass.max(self.peak * (-dt / 6.).exp());
        // Kicks tower over the average. Noise barely does, so it fades out here.
        let punch = ((self.peak / self.average.max(1e-4) - 1.5) / 0.4).clamp(0., 1.);
        let rise = (bass - self.average) / (0.65 * self.peak.max(1e-3));
        for (power, level) in self.power.iter_mut().zip([bass, sub]) {
            *power += (level * level - *power) * (1. - (-dt / time.clamp(1e-3, 3.)).exp());
        }
        // A voice reaches the kick band but has nothing below it.
        let ratio = (self.power[1] / self.power[0].max(1e-8)).sqrt();
        let depth = ((ratio - 0.25) / 0.1).clamp(0., 1.);
        let strength = rise.clamp(0., 1.) * punch * depth;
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
        self.push_note(sub, time, dt, punch * depth);
        // Over the last second, or over the whole track while it is shorter.
        self.average += (bass - self.average) * (1. - (-dt / time.clamp(1e-3, 1.)).exp());
    }

    /// Picks the largest jump around, well above the local mean. The delay before the sound is
    /// heard leaves time to look at later blocks too.
    fn push_note(&mut self, sub: f64, time: f64, dt: f64, trust: f64) {
        self.sub_peak = sub.max(self.sub_peak * (-dt / 6.).exp());
        let reference = self.sub_peak.max(0.6 * self.peak).max(0.003);
        let level = (20. * sub / reference).ln_1p();
        let before = self.blocks.iter().nth_back(1).map_or(level, |b| b.1);
        self.blocks
            .push_back((time, level, (level - before).max(0.)));
        if self.blocks.len() > 11 + AHEAD {
            self.blocks.pop_front();
        }
        let Some(i) = self.blocks.len().checked_sub(1 + AHEAD) else {
            return;
        };
        let (time, _, jump) = self.blocks[i];
        let largest = self.blocks.range(i.saturating_sub(2)..=i + 2);
        let mean = self.blocks.iter().map(|b| b.2).sum::<f64>() / self.blocks.len() as f64;
        if sub > 0.003
            && trust > 0.2
            && jump > mean + 0.6
            && largest.fold(0., |a: f64, b| a.max(b.2)) <= jump
            && self.notes.back().is_none_or(|n| time - n.time > 0.1)
        {
            self.notes.push_back(Hit {
                found: time,
                time,
                bass: sub,
                strength: (jump / 2.).min(1.) * trust,
            });
        }
    }

    /// Kicks and the notes that no kick covers.
    fn all(&self) -> impl Iterator<Item = &Hit> {
        let apart = |note: &&Hit| self.hits.iter().all(|h| (h.time - note.time).abs() > 0.1);
        self.hits.iter().chain(self.notes.iter().filter(apart))
    }
}

struct Sample {
    time: f64,
    level: f64,
}

#[derive(Default)]
pub struct Pulse {
    /// Seconds between measuring a sound and hearing it.
    delay: f64,
    /// Runs only during playback, so a pause keeps the wave in step with the audio buffer.
    clock: f64,
    tick: Option<Instant>,
    /// 0 is the still picture, 1 follows the sound.
    live: f64,
    raw: String,
    bass: [f64; 2],
    beat: Beat,
    loudest: f64,
    samples: VecDeque<Sample>,
}

impl Pulse {
    pub fn new(delay: f64) -> Self {
        Self {
            delay,
            ..Default::default()
        }
    }

    /// Forgets the previous track.
    pub fn reset(&mut self) {
        *self = Self {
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
        for hits in [&mut self.beat.hits, &mut self.beat.notes] {
            while hits.front().is_some_and(|hit| hit.time < old) {
                hits.pop_front();
            }
        }
    }

    /// Logo size: a push, a moment at full size, then a fall that ends before the next
    /// eighth note.
    pub fn logo(&self) -> f32 {
        // Hits are known `delay` ahead, so the push starts early and still peaks on the sound.
        const RISE: f64 = 0.066;
        const PEAK: f64 = 0.025;
        let now = self.clock - self.delay;
        let kick = self
            .beat
            .all()
            .map(|hit| {
                let t = now - hit.time - PEAK;
                hit.strength * (1. + t / RISE).clamp(0., 1.) * (-(t - 0.034).max(0.) / 0.06).exp()
            })
            .fold(0., f64::max);
        (1. + kick * POWER * self.live) as f32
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

    fn beat(levels: impl Fn(f64) -> [f64; 2]) -> Beat {
        let mut beat = Beat::default();
        for i in 1..465 {
            beat.push(levels(i as f64 * DT), i as f64 * DT);
        }
        beat
    }

    fn hits(bass: impl Fn(f64) -> f64) -> VecDeque<Hit> {
        beat(|t| [bass(t); 2]).hits
    }

    #[test]
    fn adds_bass_notes_between_kicks_but_ignores_a_voice() {
        // A kick every half second and a sub note in the middle, which the kick band misses.
        let decay = |t: f64| (-(t % 0.5) / 0.08).exp();
        let beat = beat(|t| [0.05 + 0.4 * decay(t), 0.02 + 0.3 * decay(t + 0.25)]);
        let notes: Vec<_> = beat
            .all()
            .filter(|h| (h.time % 0.5 - 0.27).abs() < 0.03)
            .collect();
        assert!(
            beat.hits.len() >= 19 && notes.len() >= 18,
            "{}",
            notes.len()
        );
        assert!(beat.all().count() <= 42);
        assert!(notes.iter().all(|n| n.strength > 0.2));
        // The same rhythm without anything below 80 Hz is a voice.
        let voice = self::beat(|t| [0.05 + 0.4 * decay(t), 0.01 + 0.08 * decay(t)]);
        assert!(voice.all().all(|h| h.time < 0.1 || h.strength == 0.));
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
    fn survives_a_long_gap_between_levels() {
        let mut beat = Beat::default();
        for time in [0., 5., 5.02, 60.] {
            beat.push([0.3, 0.3], time);
        }
        assert!(beat.average.is_finite() && beat.all().all(|h| h.strength.is_finite()));
    }

    #[test]
    fn a_block_skipped_by_the_poll_still_counts() {
        let mut pulse = Pulse::default();
        for (previous, bass) in [(-60, -60), (-60, -60), (-10, -40), (-40, -50)] {
            pulse.clock += 2. * DT;
            pulse.measure(format!(
                r#"{{"a.1.RMS_level":"-9","a.2.RMS_level":"{previous}","a.3.RMS_level":"{previous}","a.4.RMS_level":"{bass}","a.5.RMS_level":"{bass}"}}"#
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
        let raw = r#"{"lavfi.astats.1.RMS_level":"-20.0","lavfi.astats.2.RMS_level":"-20.0","lavfi.astats.3.RMS_level":"-20.0","lavfi.astats.4.RMS_level":"-40.0","lavfi.astats.5.RMS_level":"-20.0","lavfi.astats.6.RMS_level":"-inf"}"#;
        let (level, [previous, bass]) = parse(raw).unwrap();
        assert!((level - 0.1).abs() < 1e-9 && previous == [0.1, 0.01] && bass == [0.1, 0.]);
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
        let silent = r#"{"lavfi.astats.1.RMS_level":"-inf","lavfi.astats.2.RMS_level":"-inf","lavfi.astats.3.RMS_level":"-inf","lavfi.astats.4.RMS_level":"-inf","lavfi.astats.5.RMS_level":"-inf"}"#;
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
