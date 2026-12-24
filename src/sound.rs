//! Sound, synthesised: nothing is loaded and nothing decoded. The engine,
//! the tyres, the wind and the knocks are made sample by sample from what
//! the car is doing, on the audio thread.
//!
//! The building blocks (noise, filters, glides, oscillators) and the way
//! a voice reaches Bevy's audio come from `tranquility::sound` in
//! myengine. `M` mutes. Screenshot runs and `RACING_SOUND=off` stay
//! silent.

use std::{
    f32::consts::TAU,
    sync::{Arc, Mutex},
    time::Duration,
};

use bevy::{
    audio::{AddAudioSource, ChannelCount, Decodable, SampleRate, Source, Volume},
    prelude::*,
};

use crate::{
    autobahn::Road,
    car::{CarSpec, CarState},
    controls::Player,
    game::{Game, Mode},
    race::{Phase, Race, Rival},
    weather::Weather,
};

/// Samples a second.
pub const RATE: f32 = 44_100.0;

/// Something that sounds. Called on the audio thread, once per sample.
pub trait Voice: Send + 'static {
    /// The next sample, left and right, about −1 to 1.
    fn frame(&mut self) -> [f32; 2];
}

/// A voice as an audio asset. It plays once: the first player to start it
/// takes the voice, any later one gets silence.
#[derive(Asset, TypePath)]
pub struct Synth(Mutex<Option<Box<dyn Voice>>>);

impl Synth {
    pub fn new(voice: impl Voice) -> Self {
        Self(Mutex::new(Some(Box::new(voice))))
    }
}

pub struct Stream {
    voice: Option<Box<dyn Voice>>,
    /// The right sample of a frame whose left has gone out.
    right: Option<f32>,
}

impl Iterator for Stream {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        let [left, right] = self.voice.as_mut().map_or([0.0; 2], |v| v.frame());
        self.right = Some(right);
        Some(left)
    }
}

impl Source for Stream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE as u32).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for Synth {
    type Decoder = Stream;

    fn decoder(&self) -> Stream {
        Stream { voice: self.0.lock().ok().and_then(|mut v| v.take()), right: None }
    }
}

/// Whether this run should make any sound at all.
pub fn wanted() -> bool {
    std::env::var_os("RACING_SCREENSHOT").is_none() && std::env::var_os("RACING_TOUR").is_none() && std::env::var("RACING_SOUND").map_or(true, |v| v != "off")
}

/// White noise, −1 to 1.
#[derive(Clone)]
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(747_796_405) | 1)
    }

    pub fn white(&mut self) -> f32 {
        // xorshift32
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }

    /// 0 to 1.
    pub fn unit(&mut self) -> f32 {
        self.white() * 0.5 + 0.5
    }
}

/// A second-order filter (the Audio EQ Cookbook's), one channel.
#[derive(Clone, Default)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Biquad {
    fn with(b: [f32; 3], a: [f32; 3]) -> Self {
        Self { b: b.map(|v| v / a[0]), a: [a[1] / a[0], a[2] / a[0]], ..default() }
    }

    fn turn(frequency: f32, q: f32) -> (f32, f32) {
        let w = TAU * (frequency / RATE).clamp(0.0001, 0.49);
        (w.cos(), w.sin() / (2.0 * q))
    }

    pub fn lowpass(frequency: f32, q: f32) -> Self {
        let (c, alpha) = Self::turn(frequency, q);
        Self::with([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
    }

    /// Unit gain at the centre.
    pub fn bandpass(frequency: f32, q: f32) -> Self {
        let (c, alpha) = Self::turn(frequency, q);
        Self::with([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
    }

    /// A bump (or a dip) of `gain` decibels round a frequency.
    pub fn peaking(frequency: f32, q: f32, gain: f32) -> Self {
        let (c, alpha) = Self::turn(frequency, q);
        let a = 10f32.powf(gain / 40.0);
        Self::with([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
    }

    /// The same filter somewhere else, keeping what is ringing in it: for
    /// a band that moves.
    pub fn retune(&mut self, to: Biquad) {
        (self.b, self.a) = (to.b, to.a);
    }

    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// A value that goes where it is sent with a time constant, never at once:
/// levels and pitches changed this way do not click.
#[derive(Clone, Copy, Default)]
pub struct Glide {
    pub now: f32,
    pub to: f32,
    rate: f32,
}

impl Glide {
    pub fn new(value: f32, seconds: f32) -> Self {
        Self { now: value, to: value, rate: Self::rate(seconds) }
    }

    fn rate(seconds: f32) -> f32 {
        1.0 - (-1.0 / (seconds.max(1e-4) * RATE)).exp()
    }

    pub fn send(&mut self, to: f32) {
        self.to = to;
    }

    pub fn step(&mut self) -> f32 {
        self.now += (self.to - self.now) * self.rate;
        self.now
    }
}

/// A phase that turns at a frequency that may change as it goes.
#[derive(Clone, Copy, Default)]
pub struct Wave(f32);

impl Wave {
    /// Advances; returns the phase, 0 to 1, and whether it wrapped.
    fn turn(&mut self, frequency: f32) -> (f32, bool) {
        let next = self.0 + frequency / RATE;
        self.0 = next.fract();
        (self.0, next >= 1.0)
    }

    pub fn sine(&mut self, frequency: f32) -> f32 {
        (self.turn(frequency).0 * TAU).sin()
    }
}

/// Rounds off what goes over full scale instead of clipping it.
pub fn soften(x: f32) -> f32 {
    if x.abs() < 0.6 { x } else { x.signum() * (0.6 + 0.4 * ((x.abs() - 0.6) / 0.4).tanh()) }
}

/// What the car's voice follows, written once a frame.
#[derive(Default, Clone, Copy, Debug)]
pub struct Drive {
    pub rpm: f32,
    pub redline: f32,
    pub throttle: f32,
    /// How far past grip the tyres are, 0 to 1.
    pub slide: f32,
    /// m/s.
    pub speed: f32,
    pub scraping: bool,
    pub thumps: u32,
    pub thump: f32,
    pub wall_hits: u32,
    pub wall_hit: f32,
    /// 0 to 1.
    pub boost: f32,
    /// The nearest other car: how near, 0 to 1, how far to the right,
    /// −1 to 1, its revs and throttle.
    pub near: f32,
    pub side: f32,
    pub near_rpm: f32,
    pub near_throttle: f32,
    /// Countdown tones so far; the last one of a start is higher.
    pub beeps: u32,
    pub go: bool,
    /// Bangs far off so far, and how loud the last one was.
    pub booms: u32,
    pub boom: f32,
    /// How hard it rains and how wet the road is, 0 to 1; and whether there is
    /// a roof over it all: a tunnel.
    pub rain: f32,
    pub wet: f32,
    pub roofed: bool,
    /// From the tuning panel.
    pub pitch: f32,
    pub volume: f32,
}

/// The sound's knobs on the tuning panel.
#[derive(Resource, Clone, Copy)]
pub struct SoundSettings {
    /// Engine pitch, relative to its default.
    pub pitch: f32,
    pub volume: f32,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self { pitch: 1.0, volume: 0.6 }
    }
}

/// Engine, tyres, wind and knocks.
struct CarVoice {
    shared: Arc<Mutex<Drive>>,
    drive: Drive,
    count: u32,
    noise: Noise,
    // Engine.
    fire: Wave,
    crank: Wave,
    body: Wave,
    rpm: Glide,
    throttle: Glide,
    pulse: f32,
    jitter: f32,
    tone: Biquad,
    roar: Biquad,
    crackle: f32,
    // Tyres.
    slide: Glide,
    squeal: [Biquad; 2],
    wobble: Wave,
    // Wind and road.
    speed: Glide,
    wind: Biquad,
    road: Biquad,
    // Knocks.
    thumps: u32,
    wall_hits: u32,
    thump: f32,
    thump_tone: Wave,
    thump_filter: Biquad,
    crunch: f32,
    crunch_filter: Biquad,
    scrape: Glide,
    scrape_filter: Biquad,
    // Boost: a low rush of air.
    boost: Glide,
    rush: [Biquad; 2],
    // The nearest other car's engine, darker than one's own.
    near: Glide,
    side: Glide,
    near_rpm: Glide,
    near_fire: Wave,
    near_pulse: f32,
    near_tone: Biquad,
    // The countdown.
    beeps: u32,
    beep: f32,
    beep_wave: Wave,
    // Something bursts in the distance.
    booms: u32,
    boom: f32,
    boom_filter: Biquad,
    // Rain, single drops in it, and the tyres on the wet road.
    rain: Glide,
    rain_filter: [Biquad; 2],
    drop: f32,
    drop_filter: Biquad,
    wet: Glide,
    wet_filter: [Biquad; 2],
    // What comes back from a tunnel's walls, for each ear.
    roofed: Glide,
    echo: [Vec<f32>; 2],
    late: [f32; 2],
    volume: Glide,
}

/// How loud rain and spray are beside the engine.
const RAIN: f32 = 0.38;
const SPRAY: f32 = 0.45;

impl CarVoice {
    fn new(shared: Arc<Mutex<Drive>>) -> Self {
        Self {
            shared,
            drive: Drive::default(),
            count: 0,
            noise: Noise::new(7),
            fire: Wave::default(),
            crank: Wave::default(),
            body: Wave::default(),
            rpm: Glide::new(900.0, 0.03),
            throttle: Glide::new(0.0, 0.04),
            pulse: 0.0,
            jitter: 1.0,
            tone: Biquad::lowpass(800.0, 0.8),
            roar: Biquad::peaking(400.0, 1.5, 6.0),
            crackle: 0.0,
            slide: Glide::new(0.0, 0.06),
            squeal: [Biquad::bandpass(680.0, 7.0), Biquad::bandpass(1020.0, 9.0)],
            wobble: Wave::default(),
            speed: Glide::new(0.0, 0.1),
            wind: Biquad::lowpass(600.0, 0.7),
            road: Biquad::lowpass(140.0, 0.9),
            thumps: 0,
            wall_hits: 0,
            thump: 0.0,
            thump_tone: Wave::default(),
            thump_filter: Biquad::lowpass(240.0, 0.9),
            crunch: 0.0,
            crunch_filter: Biquad::bandpass(520.0, 1.2),
            scrape: Glide::new(0.0, 0.05),
            scrape_filter: Biquad::bandpass(950.0, 3.0),
            boost: Glide::new(0.0, 0.12),
            rush: [Biquad::bandpass(200.0, 1.0), Biquad::lowpass(300.0, 0.7)],
            near: Glide::new(0.0, 0.15),
            side: Glide::new(0.0, 0.15),
            near_rpm: Glide::new(900.0, 0.05),
            near_fire: Wave::default(),
            near_pulse: 0.0,
            near_tone: Biquad::lowpass(300.0, 0.7),
            beeps: 0,
            beep: 0.0,
            beep_wave: Wave::default(),
            booms: 0,
            boom: 0.0,
            boom_filter: Biquad::lowpass(130.0, 0.8),
            rain: Glide::new(0.0, 0.5),
            rain_filter: [Biquad::bandpass(900.0, 0.6), Biquad::lowpass(1700.0, 0.7)],
            drop: 0.0,
            drop_filter: Biquad::bandpass(900.0, 1.6),
            wet: Glide::new(0.0, 0.5),
            wet_filter: [Biquad::bandpass(800.0, 0.6), Biquad::lowpass(2000.0, 0.7)],
            roofed: Glide::new(0.0, 0.12),
            echo: [0.061, 0.083].map(|seconds: f32| vec![0.0; (seconds * RATE) as usize]),
            late: [0.0; 2],
            volume: Glide::new(0.0, 0.08),
        }
    }

    /// Every block: what the car does now, and filters that move with it.
    fn update(&mut self) {
        if let Ok(drive) = self.shared.try_lock() {
            self.drive = *drive;
        }
        let d = self.drive;
        self.rpm.send(d.rpm);
        self.throttle.send(d.throttle);
        self.slide.send(d.slide);
        self.speed.send(d.speed);
        self.scrape.send(if d.scraping { (d.speed / 25.0).min(1.0) } else { 0.0 });
        self.boost.send(d.boost);
        self.near.send(d.near);
        self.side.send(d.side);
        self.near_rpm.send(d.near_rpm.max(600.0));
        self.volume.send(d.volume.clamp(0.0, 2.0));
        self.rain.send(if d.roofed { 0.0 } else { d.rain });
        self.wet.send(d.wet);
        self.roofed.send(d.roofed as i32 as f32);
        self.near_tone.retune(Biquad::lowpass(120.0 + 190.0 * d.near_throttle, 0.7));
        if d.beeps != self.beeps {
            self.beeps = d.beeps;
            self.beep = 1.0;
        }
        if d.booms != self.booms {
            self.booms = d.booms;
            self.boom = self.boom.max(d.boom.min(1.0));
        }
        let revs = (self.rpm.now / d.redline.max(1000.0)).clamp(0.0, 1.0);
        let open = self.throttle.now;
        let pitch = d.pitch.max(0.2);
        self.tone.retune(Biquad::lowpass(110.0 + 700.0 * (0.3 + 0.7 * open) * (0.3 + 0.7 * revs) * pitch, 0.8));
        self.roar.retune(Biquad::peaking(self.rpm.now / 60.0 * 4.0 * pitch, 1.0, 2.0 + 3.0 * open));
        self.wind.retune(Biquad::lowpass(300.0 + 18.0 * self.speed.now, 0.7));
        if d.thumps != self.thumps {
            self.thumps = d.thumps;
            self.thump = self.thump.max((d.thump / 6.0).min(1.0));
        }
        if d.wall_hits != self.wall_hits {
            self.wall_hits = d.wall_hits;
            self.crunch = self.crunch.max((d.wall_hit / 8.0).clamp(0.15, 1.0));
        }
    }
}

impl Voice for CarVoice {
    fn frame(&mut self) -> [f32; 2] {
        if self.count.is_multiple_of(256) {
            self.update();
        }
        self.count = self.count.wrapping_add(1);
        let rpm = self.rpm.step();
        let open = self.throttle.step();

        // Engine: firing pulses, two a turn of the crank, each a little
        // different, through a dark filter that opens with the throttle,
        // on top of a low tone at the crank's own rate.
        let pitch = self.drive.pitch.max(0.2);
        let firing = rpm / 60.0 * 2.0 * pitch;
        let (phase, fired) = self.fire.turn(firing);
        if fired {
            self.jitter = 0.85 + 0.3 * self.noise.unit();
            // Off the throttle at revs, now and then a pop.
            if open < 0.1 && rpm > 3000.0 && self.noise.unit() < 0.04 {
                self.crackle = 0.6 + 0.4 * self.noise.unit();
            }
        }
        let (crank, _) = self.crank.turn(rpm / 60.0 * pitch);
        let uneven = 1.0 + 0.3 * (crank * TAU).sin();
        let pulse = (-phase * 7.0).exp() * self.jitter * uneven - 0.14;
        self.pulse += (pulse - self.pulse) * 0.6;
        let rasp = self.noise.white() * (0.02 + 0.05 * open) * (-phase * 4.0).exp();
        let body = self.body.sine(rpm / 60.0 * pitch) * 0.35;
        let engine = (self.roar.run(self.tone.run(self.pulse + rasp)) + body) * (0.3 + 0.3 * open);
        self.crackle *= 0.9993;
        let pop = self.noise.white() * self.crackle * self.crackle * 0.5;

        // Tyres: two narrow bands of noise that wander a little.
        let slide = self.slide.step();
        let speed = self.speed.step();
        let wobble = self.wobble.sine(3.3);
        let hiss = self.noise.white();
        let squeal = (self.squeal[0].run(hiss) + 0.6 * self.squeal[1].run(hiss)) * slide * slide * (speed / 8.0).min(1.0) * (1.2 + 0.2 * wobble);

        // Wind and the road's rumble grow with speed.
        let wind = self.wind.run(self.noise.white()) * (speed / 75.0).powi(2) * 0.35;
        let road = self.road.run(self.noise.white()) * (speed / 50.0).min(1.2) * 0.25;

        // Knocks.
        self.thump *= 0.99985;
        let thump = (self.thump_tone.sine(52.0) * 0.6 + self.thump_filter.run(self.noise.white()) * 2.0) * self.thump * self.thump;
        self.crunch *= 0.99975;
        let crunch = self.crunch_filter.run(self.noise.white()) * self.crunch * 1.5;
        let scrape = self.scrape_filter.run(self.noise.white()) * self.scrape.step() * 0.5;

        let air = self.rush[0].run(self.noise.white());
        let rush = self.rush[1].run(air) * self.boost.step() * 1.3;

        // The other car, on its side.
        let (phase, _) = self.near_fire.turn(self.near_rpm.step() / 60.0 * 2.0 * pitch * 0.94);
        let near = self.near.step();
        // Its edges rounded: from outside, over there, an engine hums.
        self.near_pulse += ((-phase * 6.0).exp() - 0.166 - self.near_pulse) * 0.06;
        let other = self.near_tone.run(self.near_pulse) * near * near * 0.6;
        let side = self.side.step().clamp(-1.0, 1.0) * 0.7;

        // A soft low tone for each number, a fifth higher for go.
        self.beep *= if self.drive.go { 0.99993 } else { 0.99985 };
        let beep = self.beep_wave.sine(if self.drive.go { 294.0 } else { 196.0 }) * self.beep * 0.22;

        self.boom *= 0.99992;
        let boom = self.boom_filter.run(self.noise.white()) * self.boom * self.boom * 2.4;

        // Rain on the car: a soft rustle, and now and then one hears a drop.
        let falls = self.rain.step();
        self.drop *= 0.990;
        if self.noise.unit() < 0.0011 * falls {
            self.drop = 0.3 + 0.7 * self.noise.unit();
        }
        let rustle = self.rain_filter[0].run(self.noise.white());
        let rain = self.rain_filter[1].run(rustle) * falls * RAIN + self.drop_filter.run(self.noise.white() * self.drop) * 0.30;
        let hiss = self.wet_filter[0].run(self.noise.white());
        let spray = self.wet_filter[1].run(hiss) * self.wet.step() * (speed / 35.0).min(1.3) * SPRAY;

        let volume = self.volume.step();
        let own = engine + pop + squeal + wind + road + thump + crunch + scrape + rush + beep + boom + rain + spray;
        let inside = self.roofed.step();
        let at = self.count as usize;
        let mut ears = [own + other * (1.0 - side), own + other * (1.0 + side)];
        for ((ear, echo), late) in ears.iter_mut().zip(&mut self.echo).zip(&mut self.late) {
            // Each time round a little darker, and half as loud.
            let slot = at % echo.len();
            *late += (echo[slot] - *late) * 0.30;
            echo[slot] = *ear * inside + *late * 0.52;
            *ear += *late * 0.75;
        }
        ears.map(|ear| soften(volume * ear))
    }
}

/// Bangs far off: how many so far, and how loud the last one is, to 1.
#[derive(Resource, Default)]
pub struct Booms(pub u32, pub f32);

impl Booms {
    pub fn bang(&mut self, loud: f32) {
        (self.0, self.1) = (self.0 + 1, loud.clamp(0.0, 1.0));
    }
}

#[derive(Resource)]
struct CarSound(Arc<Mutex<Drive>>);

/// How loud it all is; `M`: sound off and on.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Loudness {
    pub off: bool,
    /// Which of [`LEVELS`] when it is on.
    pub level: usize,
}

/// What the levels are called, and how loud they are.
pub const LEVELS: [(&str, f32); 3] = [("Quiet", 0.25), ("Medium", 0.55), ("Full", 1.0)];

impl Default for Loudness {
    fn default() -> Self {
        Self { off: false, level: LEVELS.len() - 1 }
    }
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Loudness>().init_resource::<Booms>().add_systems(Update, loudness);
        if wanted() {
            app.add_audio_source::<Synth>();
            let shared = Arc::new(Mutex::new(Drive::default()));
            app.insert_resource(CarSound(shared)).add_systems(Startup, start).add_systems(Update, follow);
        }
        app.init_resource::<SoundSettings>();
    }
}

fn start(sound: Res<CarSound>, mut commands: Commands, mut synths: ResMut<Assets<Synth>>) {
    let voice = CarVoice::new(sound.0.clone());
    commands.spawn(AudioPlayer(synths.add(Synth::new(voice))));
}

fn follow(
    sound: Res<CarSound>,
    settings: Res<SoundSettings>,
    game: Res<Game>,
    race: Res<Race>,
    car: Single<(&CarSpec, &CarState, &GlobalTransform), With<Player>>,
    others: Query<(&CarState, &GlobalTransform), Or<(With<Rival>, With<crate::stadium::Striker>)>>,
    booms: Res<Booms>,
    (weather, road): (Res<Weather>, Option<Res<Road>>),
    mut beeps: Local<(u32, u32)>,
) {
    let (spec, state, transform) = *car;
    let here = transform.translation();
    let nearest = others.iter().min_by(|a, b| a.1.translation().distance_squared(here).total_cmp(&b.1.translation().distance_squared(here)));
    let (near, side, near_rpm, near_throttle) = nearest.map_or((0.0, 0.0, 900.0, 0.0), |(other, at)| {
        let to = at.translation() - here;
        ((1.0 - to.length() / 45.0).max(0.0), to.normalize_or_zero().dot(transform.right().as_vec3()), other.rpm, other.throttle)
    });
    // A tone each time the countdown reaches a number, and at go.
    let number = match race.phase {
        Phase::Countdown(left) if left <= 3.0 => left.ceil() as u32,
        Phase::Racing if race.clock < 1.0 => 0,
        _ => 99,
    };
    if number != beeps.1 {
        beeps.1 = number;
        beeps.0 += (number < 99) as u32;
    }
    // Quiet in the menu, silent in a pause.
    let level = if game.paused { 0.0 } else if game.mode == Mode::Menu { 0.35 } else { 1.0 };
    let slide = state.wheels.iter().map(|w| w.sliding(spec)).fold(0.0, f32::max);
    if let Ok(mut drive) = sound.0.lock() {
        *drive = Drive {
            rpm: state.rpm,
            redline: spec.redline_rpm,
            throttle: state.throttle,
            slide,
            speed: state.speed.abs(),
            scraping: state.on_wall,
            thumps: state.thumps,
            thump: state.thump,
            wall_hits: state.wall_hits,
            wall_hit: state.wall_hit,
            pitch: settings.pitch,
            volume: settings.volume * level,
            boost: state.boosting as i32 as f32,
            near,
            side,
            near_rpm,
            near_throttle,
            beeps: beeps.0,
            go: number == 0,
            booms: booms.0,
            boom: booms.1,
            rain: weather.rain,
            wet: weather.wet,
            roofed: road.and_then(|r| r.roof(here)).is_some_and(|r| r.covers(here)),
        };
    }
}

fn loudness(keys: Res<ButtonInput<KeyCode>>, mut loud: ResMut<Loudness>, mut sinks: Query<&mut AudioSink>) {
    if keys.just_pressed(KeyCode::KeyM) {
        loud.off = !loud.off;
    }
    for mut sink in &mut sinks {
        if loud.is_changed() || sink.is_added() {
            sink.set_volume(Volume::Linear(LEVELS[loud.level.min(LEVELS.len() - 1)].1));
            if loud.off {
                sink.mute();
            } else {
                sink.unmute();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(filter: &mut Biquad, frequency: f32) -> f32 {
        let mut wave = Wave::default();
        let mut sum = 0.0;
        for k in 0..20_000 {
            let y = filter.run(wave.sine(frequency));
            if k >= 10_000 {
                sum += y * y;
            }
        }
        (sum / 10_000.0).sqrt() * 2f32.sqrt()
    }

    #[test]
    fn filters_pass_and_stop_what_they_should() {
        assert!((level(&mut Biquad::lowpass(1000.0, 0.707), 100.0) - 1.0).abs() < 0.02);
        assert!(level(&mut Biquad::lowpass(1000.0, 0.707), 8000.0) < 0.03);
        assert!((level(&mut Biquad::bandpass(700.0, 1.0), 700.0) - 1.0).abs() < 0.02);
    }

    /// The voice stays in range however hard the car is driven.
    #[test]
    fn the_car_stays_in_range() {
        let shared = Arc::new(Mutex::new(Drive {
            rpm: 7400.0,
            redline: 7600.0,
            throttle: 1.0,
            slide: 1.0,
            speed: 70.0,
            scraping: true,
            thumps: 1,
            thump: 12.0,
            wall_hits: 1,
            wall_hit: 20.0,
            boost: 1.0,
            near: 1.0,
            side: 1.0,
            near_rpm: 7000.0,
            near_throttle: 1.0,
            beeps: 1,
            go: true,
            booms: 1,
            boom: 1.0,
            rain: 1.0,
            wet: 1.0,
            roofed: true,
            pitch: 1.0,
            volume: 1.0,
        }));
        let mut voice = CarVoice::new(shared);
        let mut peak = 0.0f32;
        let mut sum = 0.0;
        for _ in 0..RATE as usize {
            let [l, _] = voice.frame();
            assert!(l.is_finite());
            peak = peak.max(l.abs());
            sum += l * l;
        }
        let rms = (sum / RATE).sqrt();
        assert!(peak <= 1.0 && rms > 0.02, "peak {peak} rms {rms}");
    }
}

#[cfg(test)]
mod pitch {
    use super::*;

    /// Zero crossings a second of the engine alone: where most of its
    /// energy is. Low and dark, not a whine.
    fn crossings(rpm: f32, throttle: f32) -> f32 {
        let shared = Arc::new(Mutex::new(Drive { rpm, redline: 7600.0, throttle, pitch: 1.0, volume: 1.0, ..default() }));
        let mut voice = CarVoice::new(shared);
        voice.rpm = Glide::new(rpm, 0.03);
        voice.throttle = Glide::new(throttle, 0.04);
        let mut last = 0.0;
        let mut count = 0;
        for k in 0..2 * RATE as usize {
            let [l, _] = voice.frame();
            if k > RATE as usize && (l > 0.0) != (last > 0.0) {
                count += 1;
            }
            last = l;
        }
        count as f32 / 2.0
    }

    /// Loudness, and the share of it above `hz`.
    fn listen(drive: Drive, seconds: f32, hz: f32) -> (f32, f32) {
        let mut voice = CarVoice::new(Arc::new(Mutex::new(drive)));
        let mut low = [(); 3].map(|_| Biquad::lowpass(hz, 0.707));
        let (mut all, mut above) = (0.0, 0.0);
        let count = (seconds * RATE) as usize;
        for k in 0..count {
            let [l, _] = voice.frame();
            // Once leaves some of the low tones, out of phase; three times
            // doesn't.
            let high = low.iter_mut().fold(l, |x, low| x - low.run(x));
            if k > count / 5 {
                all += l * l;
                above += high * high;
            }
        }
        ((all / count as f32).sqrt(), above / all.max(1e-12))
    }

    /// What came later stays under the engine, and is not shrill.
    #[test]
    fn rivals_boost_and_countdown_are_quiet_and_low() {
        let driving = Drive { rpm: 5000.0, redline: 7600.0, throttle: 1.0, speed: 40.0, pitch: 1.0, volume: 0.6, ..default() };
        let (own, _) = listen(driving, 1.0, 1500.0);
        let still = Drive { rpm: 1.0, throttle: 0.0, speed: 0.0, ..driving };
        let (idle, hiss) = listen(still, 0.6, 1500.0);
        println!("idle alone: {:.1}% above", hiss * 100.0);
        for (what, drive) in [
            ("rival", Drive { near: 1.0, near_rpm: 6500.0, near_throttle: 1.0, ..still }),
            ("boost", Drive { boost: 1.0, ..still }),
            ("countdown", Drive { beeps: 1, ..still }),
            ("go", Drive { beeps: 1, go: true, ..still }),
        ] {
            let (loud, shrill) = listen(drive, 0.6, 1500.0);
            println!("{what}: {loud:.3} against the engine's {own:.3} (idle {idle:.3}), {:.1}% above 1.5 kHz", shrill * 100.0);
            assert!(loud < 0.8 * own, "{what} is as loud as the engine: {loud} against {own}");
            assert!(shrill < 0.05, "{what} is shrill: {shrill}");
        }
    }

    /// Rain is there but not in the way, and a tunnel makes everything louder
    /// and rings on when one is out of it.
    #[test]
    fn rain_rustles_and_a_tunnel_echoes() {
        let driving = Drive { rpm: 5000.0, redline: 7600.0, throttle: 1.0, speed: 40.0, pitch: 1.0, volume: 0.6, ..default() };
        let still = Drive { rpm: 1.0, throttle: 0.0, speed: 0.0, ..driving };
        let (own, _) = listen(driving, 1.5, 1500.0);
        let (idle, _) = listen(still, 1.5, 1500.0);
        let (rain, high) = listen(Drive { rain: 1.0, ..still }, 1.5, 4000.0);
        let (wet, _) = listen(Drive { rain: 1.0, wet: 1.0, ..driving }, 1.5, 1500.0);
        println!("engine {own:.3}, idle {idle:.3}; rain alone {rain:.3}, {:.0}% above 4 kHz; driving in it {wet:.3}", high * 100.0);
        assert!(rain > 1.6 * idle && rain < 0.35 * own && high < 0.25, "{rain} {high}");
        assert!(wet > own && wet < 1.3 * own, "{wet} against {own}");
        let [dry, rained] = [0.0, 1.0].map(|rain| listen(Drive { rain, roofed: true, ..still }, 1.5, 1500.0).0);
        assert!((dry - rained).abs() < 1e-3, "it rains in the tunnel: {rained}, not {dry}");
        let (inside, _) = listen(Drive { roofed: true, ..driving }, 1.5, 1500.0);
        println!("in a tunnel {inside:.3}");
        assert!(inside > 1.08 * own && inside < 1.7 * own, "{inside} against {own}");
        // Out of it, and the engine cut: what is left dies away.
        let shared = Arc::new(Mutex::new(Drive { roofed: true, ..driving }));
        let mut voice = CarVoice::new(shared.clone());
        for _ in 0..RATE as usize {
            voice.frame();
        }
        let late = |voice: &CarVoice| voice.echo.iter().flatten().fold(0.0f32, |m, x| m.max(x.abs()));
        let before = late(&voice);
        *shared.lock().unwrap() = still;
        for _ in 0..(1.5 * RATE) as usize {
            voice.frame();
        }
        assert!(before > 0.05 && late(&voice) < 0.02 * before, "{before} {}", late(&voice));
    }

    #[test]
    fn a_pause_is_silent() {
        let drive = Drive { rpm: 900.0, redline: 7600.0, near: 1.0, near_rpm: 3000.0, pitch: 1.0, volume: 0.0, ..default() };
        assert!(listen(drive, 1.0, 1500.0).0 < 1e-4);
    }

    #[test]
    fn the_engine_is_low() {
        for (rpm, throttle) in [(900.0, 0.0), (3000.0, 0.5), (6500.0, 1.0)] {
            let hz = crossings(rpm, throttle);
            println!("{rpm} rpm, throttle {throttle}: {hz} crossings/s");
            assert!(hz < 2.0 * rpm / 60.0 * 2.0 + 150.0, "{hz}");
        }
    }
}

/// What the game tells the voice, checked without any audio device.
#[cfg(test)]
mod following {
    use super::*;
    use crate::sky::Mood;

    fn revving(rpm: f32) -> CarState {
        let mut state = CarState::default();
        state.rpm = rpm;
        state
    }

    fn app() -> (App, Arc<Mutex<Drive>>, Entity) {
        let shared = Arc::new(Mutex::new(Drive::default()));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(CarSound(shared.clone()))
            .init_resource::<SoundSettings>()
            .init_resource::<Booms>()
            .insert_resource(Weather::still(Mood::Afternoon))
            .init_resource::<Race>()
            .insert_resource(Game { mode: Mode::Race, ..default() })
            .add_systems(Update, follow);
        let me = app.world_mut().spawn((CarSpec::default(), revving(3000.0), GlobalTransform::default(), Player)).id();
        (app, shared, me)
    }

    #[test]
    fn it_works_alone_and_hears_the_nearest_rival_on_its_side() {
        let (mut app, shared, _) = app();
        app.update();
        let alone = *shared.lock().unwrap();
        assert!(alone.rpm == 3000.0 && alone.near == 0.0 && alone.volume > 0.0);
        for (x, rpm) in [(30.0, 5000.0), (-8.0, 6000.0)] {
            app.world_mut().spawn((revving(rpm), GlobalTransform::from_xyz(x, 0.0, 0.0), Rival::default()));
        }
        app.update();
        let heard = *shared.lock().unwrap();
        assert!(heard.near > 0.7 && heard.side < -0.9 && heard.near_rpm == 6000.0, "{heard:?}");
    }

    #[test]
    fn it_counts_down_and_is_silent_in_a_pause() {
        let (mut app, shared, _) = app();
        for left in [3.6, 2.9, 2.5, 1.9, 0.9] {
            app.world_mut().resource_mut::<Race>().phase = Phase::Countdown(left);
            app.update();
        }
        app.world_mut().resource_mut::<Race>().phase = Phase::Racing;
        app.update();
        let now = *shared.lock().unwrap();
        assert!(now.beeps == 4 && now.go, "three numbers and go: {now:?}");
        app.world_mut().resource_mut::<Game>().paused = true;
        app.update();
        assert_eq!(shared.lock().unwrap().volume, 0.0);
    }
}
