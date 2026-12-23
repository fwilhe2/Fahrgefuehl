//! What is painted on the car: seams, lamps, windows, grille, plate and
//! stripes, all in one picture laid round the body.
//!
//! They used to be slivers of geometry a centimetre wide: from fifteen
//! metres each is thinner than a pixel, hit in one frame and missed in the
//! next, and the rivals flickered. A picture has smaller copies of itself
//! for further away, and is steady at any distance.
//!
//! Everything is drawn by its place on the car, in metres: x out from the
//! middle, y up from the road, z back from the middle of the car.

use bevy::prelude::*;

use crate::{
    letters,
    shapes::srgb,
    textures::{self, hash},
};

pub const WIDE: usize = 2048;
pub const HIGH: usize = 1024;

/// A piece of the picture, in its pixels.
#[derive(Clone, Copy)]
struct Field {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

const BODY: Field = Field { x: 0.0, y: 0.0, w: 2048.0, h: 480.0 };
const CABIN: Field = Field { x: 0.0, y: 490.0, w: 1100.0, h: 320.0 };
const NOSE: Field = Field { x: 1112.0, y: 490.0, w: 928.0, h: 264.0 };
const TAIL: Field = Field { x: 1112.0, y: 766.0, w: 928.0, h: 250.0 };
/// Pixels round each field painted like its edge, for the smaller copies.
const MARGIN: f32 = 5.0;

/// How far the body reaches along its own surface, m (see `bodywork`).
pub const REACH: f32 = 2.27;
pub const CABIN_Z: (f32, f32) = (-0.9, 1.85);
const NOSE_X: f32 = 0.86;
const NOSE_Y: (f32, f32) = (0.12, 0.62);
const TAIL_X: f32 = 0.95;
const TAIL_Y: (f32, f32) = (0.33, 1.02);

/// Metres round the body from its lower edge to each whole `k`, about.
const ROUND: [f32; 8] = [0.0, 0.07, 0.24, 0.41, 0.54, 0.65, 0.99, 1.46];
/// And round the cabin.
const OVER: [f32; 6] = [0.0, 0.17, 0.33, 0.42, 0.63, 0.92];

fn metres(knots: &[f32], k: f32) -> f32 {
    let i = (k.max(0.0) as usize).min(knots.len() - 2);
    knots[i] + (knots[i + 1] - knots[i]) * (k - i as f32)
}

fn station(knots: &[f32], m: f32) -> f32 {
    let i = knots.partition_point(|v| *v <= m).clamp(1, knots.len() - 1);
    i as f32 - 1.0 + ((m - knots[i - 1]) / (knots[i] - knots[i - 1])).clamp(0.0, 1.0)
}

impl Field {
    fn uv(self, u: f32, v: f32) -> Vec2 {
        Vec2::new((self.x + u * self.w) / WIDE as f32, (self.y + v * self.h) / HIGH as f32)
    }

    /// Where a pixel lies in it, 0 to 1 each way, if it does.
    fn within(self, x: f32, y: f32) -> Option<Vec2> {
        let (u, v) = (x - self.x, y - self.y);
        let near = u > -MARGIN && v > -MARGIN && u < self.w + MARGIN && v < self.h + MARGIN;
        near.then(|| Vec2::new((u / self.w).clamp(0.0, 1.0), (v / self.h).clamp(0.0, 1.0)))
    }
}

/// Where in the picture the body's surface is: `s` along, `k` round it.
pub fn on_body(s: f32, k: f32) -> Vec2 {
    BODY.uv(s / (2.0 * REACH) + 0.5, metres(&ROUND, k) / ROUND[7])
}

pub fn on_cabin(z: f32, k: f32) -> Vec2 {
    CABIN.uv((z - CABIN_Z.0) / (CABIN_Z.1 - CABIN_Z.0), metres(&OVER, k) / OVER[5])
}

pub fn on_nose(x: f32, y: f32) -> Vec2 {
    NOSE.uv(x / NOSE_X * 0.5 + 0.5, (NOSE_Y.1 - y) / (NOSE_Y.1 - NOSE_Y.0))
}

pub fn on_tail(x: f32, y: f32) -> Vec2 {
    TAIL.uv(x / TAIL_X * 0.5 + 0.5, (TAIL_Y.1 - y) / (TAIL_Y.1 - TAIL_Y.0))
}

/// Plain patches, for the bits that are shapes of their own.
#[derive(Clone, Copy)]
pub enum Patch {
    Paint,
    Matt,
    Metal,
    Mirror,
    Pit,
}

const PATCH: f32 = 40.0;

impl Patch {
    const ALL: [Patch; 5] = [Patch::Paint, Patch::Matt, Patch::Metal, Patch::Mirror, Patch::Pit];

    fn field(self) -> Field {
        Field { x: 10.0 + (PATCH + 12.0) * self as usize as f32, y: 830.0, w: PATCH, h: PATCH }
    }

    pub fn uv(self) -> Vec2 {
        self.field().uv(0.5, 0.5)
    }

    fn dab(self) -> Dab {
        match self {
            Patch::Paint => Dab::PAINT,
            Patch::Matt => Dab::plain(srgb(0.055, 0.055, 0.058), 0.6),
            Patch::Metal => Dab { metal: 0.9, ..Dab::plain(srgb(0.62, 0.62, 0.64), 0.28) },
            Patch::Mirror => Dab { metal: 1.0, ..Dab::plain(srgb(0.80, 0.82, 0.85), 0.05) },
            Patch::Pit => Dab { shade: 0.15, ..Dab::plain(srgb(0.03, 0.03, 0.032), 0.95) },
        }
    }
}

/// One spot of the car's surface.
#[derive(Clone, Copy)]
struct Dab {
    /// How much of it is the car's paint, and of that how much a stripe.
    paint: f32,
    stripe: f32,
    /// Its colour where it is not paint, linear.
    color: Vec3,
    /// The lacquer over it.
    coat: f32,
    rough: f32,
    metal: f32,
    /// How much of the sky it sees.
    shade: f32,
    glow: f32,
}

impl Dab {
    const PAINT: Dab = Dab { paint: 1.0, stripe: 0.0, color: Vec3::ZERO, coat: 1.0, rough: 0.42, metal: 0.45, shade: 1.0, glow: 0.0 };

    fn plain(color: Vec3, rough: f32) -> Dab {
        Dab { paint: 0.0, stripe: 0.0, color, coat: 0.0, rough, metal: 0.0, shade: 1.0, glow: 0.0 }
    }

    /// Something else over it, as far as `much`.
    fn over(&mut self, much: f32, top: Dab) {
        if much <= 0.0 {
            return;
        }
        let mix = |a: f32, b: f32| a + (b - a) * much;
        *self = Dab {
            paint: mix(self.paint, top.paint),
            stripe: mix(self.stripe, top.stripe),
            color: if self.paint * (1.0 - much) + top.paint * much > 0.999 { top.color } else { self.color.lerp(top.color, if self.paint > 0.99 { 1.0 } else { much }) },
            coat: mix(self.coat, top.coat),
            rough: mix(self.rough, top.rough),
            metal: mix(self.metal, top.metal),
            shade: mix(self.shade, top.shade * self.shade.max(0.5)),
            glow: mix(self.glow, top.glow),
        };
    }

    /// A gap between two panels, `d` metres off: dark, its edges bevelled.
    fn seam(&mut self, d: f32) {
        self.shade *= 1.0 - 0.35 * (-(d / 0.012).powi(2)).exp();
        self.over(0.92 * cover(d - 0.0030), Dab::plain(srgb(0.03, 0.03, 0.03), 0.8));
    }
}

/// How much of a pixel lies inside an edge `d` metres out (negative: in).
fn cover(d: f32) -> f32 {
    (0.5 - d / 0.0032).clamp(0.0, 1.0)
}

fn segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (ap, ab) = (p - a, b - a);
    (ap - ab * (ap.dot(ab) / ab.length_squared()).clamp(0.0, 1.0)).length()
}

/// Along a line of points.
fn along(p: Vec2, points: &[(f32, f32)]) -> f32 {
    points.windows(2).map(|w| segment(p, w[0].into(), w[1].into())).fold(f32::MAX, f32::min)
}

/// From the edge of a shape; negative inside.
fn within(p: Vec2, corners: &[(f32, f32)]) -> f32 {
    let n = corners.len();
    let (mut d, mut inside) = (f32::MAX, false);
    for i in 0..n {
        let (a, b): (Vec2, Vec2) = (corners[i].into(), corners[(i + 1) % n].into());
        d = d.min(segment(p, a, b));
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}

fn bar(p: Vec2, middle: (f32, f32), half: (f32, f32), round: f32) -> f32 {
    let q = (p - Vec2::from(middle)).abs() - Vec2::from(half) + round;
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - round
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn black() -> Dab {
    Dab { coat: 1.0, ..Dab::plain(srgb(0.05, 0.05, 0.055), 0.3) }
}

fn dark_plastic() -> Dab {
    Dab::plain(srgb(0.075, 0.075, 0.08), 0.62)
}

fn glass() -> Dab {
    Dab { coat: 0.6, ..Dab::plain(srgb(0.075, 0.09, 0.095), 0.06) }
}

/// Where the wheels are, for what is drawn round them.
#[derive(Clone, Copy)]
pub struct Wheels {
    pub front: f32,
    pub rear: f32,
    pub radius: f32,
    pub arch: f32,
}

/// The number plate, `q` from its middle.
fn plate(dab: &mut Dab, q: Vec2) {
    let d = bar(q, (0.0, 0.0), (0.262, 0.057), 0.008);
    dab.shade *= 1.0 - 0.4 * (-(d.max(0.0) / 0.02).powi(2)).exp();
    dab.over(cover(d), Dab { coat: 0.25, ..Dab::plain(srgb(0.90, 0.90, 0.88), 0.45) });
    let ink = Dab::plain(srgb(0.03, 0.03, 0.03), 0.5);
    dab.over(cover((d + 0.004).abs() - 0.0016), ink);
    dab.over(cover(bar(q, (-0.238, 0.0), (0.019, 0.050), 0.004)), Dab { coat: 0.25, ..Dab::plain(srgb(0.0, 0.16, 0.55), 0.45) });
    let ring = (q - Vec2::new(-0.238, 0.018)).length();
    dab.over(cover((ring - 0.010).abs() - 0.0018), Dab::plain(srgb(0.95, 0.80, 0.10), 0.5));
    dab.over(letters::ink("D", q - Vec2::new(-0.238, -0.026), 0.024), Dab::plain(srgb(0.95, 0.95, 0.95), 0.5));
    dab.over(letters::ink("FG-H 19", q - Vec2::new(0.022, 0.0), 0.076), ink);
}

/// The nose, seen from in front.
fn nose(dab: &mut Dab, x: f32, y: f32) {
    let q = Vec2::new(x.abs(), y);
    // A wide mouth with a mesh in it, an intake either side.
    let mouth = within(q, &[(-0.1, 0.408), (0.40, 0.398), (0.475, 0.345), (0.43, 0.262), (-0.1, 0.252)]) - 0.004;
    let cheek = within(q, &[(0.545, 0.392), (0.70, 0.415), (0.735, 0.335), (0.70, 0.268), (0.575, 0.262)]) - 0.006;
    let hole = mouth.min(cheek);
    dab.shade *= 1.0 - 0.45 * (-(hole.max(0.0) / 0.025).powi(2)).exp();
    dab.over(cover(hole - 0.007), black());
    let mesh = {
        // Slanted wires, six to the ten centimetres.
        let (a, b) = ((x + 0.6 * y) / 0.017, (x - 0.6 * y) / 0.017);
        let off = |t: f32| (t - t.round()).abs();
        (1.0 - off(a).min(off(b)) / 0.16).clamp(0.0, 1.0)
    };
    let depth = Dab { shade: 0.25, ..Dab::plain(srgb(0.02, 0.02, 0.022).lerp(srgb(0.16, 0.16, 0.17), mesh), 0.6) };
    dab.over(cover(hole), depth);
    // A lamp low in the outer intakes.
    let fog = (q - Vec2::new(0.655, 0.335)).length();
    dab.over(cover(fog - 0.034), Dab { metal: 0.9, ..Dab::plain(srgb(0.55, 0.56, 0.58), 0.25) });
    dab.over(cover(fog - 0.028), Dab { coat: 1.0, ..Dab::plain(srgb(0.42, 0.44, 0.46) * (0.35 + 0.65 * smooth(0.0, 0.028, fog)), 0.15) });
    // The lip.
    dab.over(cover(y - 0.232), dark_plastic());
    let badge = (q - Vec2::new(0.0, 0.452)).length();
    dab.over(cover(badge - 0.027), Dab { metal: 0.95, coat: 1.0, ..Dab::plain(srgb(0.75, 0.75, 0.77), 0.2) });
    dab.over(cover((badge - 0.017).abs() - 0.003), black());
    // Read by someone who looks back at it.
    plate(dab, Vec2::new(-x, y - 0.328));
}

/// The tail, seen from behind.
fn tail(dab: &mut Dab, x: f32, y: f32) {
    let q = Vec2::new(x.abs(), y);
    // A dark band across, lamps at its ends, a line of light between them.
    let band = within(q, &[(-0.1, 0.880), (0.72, 0.880), (0.90, 0.865), (0.90, 0.775), (0.72, 0.748), (-0.1, 0.752)]) - 0.004;
    dab.seam(band - 0.004);
    dab.over(cover(band), black());
    let lens = within(q, &[(0.33, 0.868), (0.71, 0.868), (0.89, 0.856), (0.89, 0.786), (0.71, 0.762), (0.37, 0.764)]) - 0.002;
    if lens < 0.01 {
        // Red glass over ribs, a bright line round the edge.
        let rib = 0.75 + 0.25 * (q.x * 420.0).sin();
        let tube = (-((lens + 0.017) / 0.0055).powi(2)).exp();
        let inner = 0.10 * rib * smooth(-0.017, -0.026, lens);
        let red = srgb(0.42, 0.02, 0.02) * (0.5 + 0.5 * rib) + srgb(0.9, 0.1, 0.08) * tube * 0.6;
        dab.over(cover(lens), Dab { coat: 1.0, glow: tube + inner, ..Dab::plain(red, 0.15) });
        let white = bar(q, (0.425, 0.815), (0.034, 0.016), 0.005);
        dab.over(cover(white), Dab { coat: 1.0, glow: 0.0, ..Dab::plain(srgb(0.70, 0.70, 0.72) * rib, 0.2) });
    }
    let strip = bar(q, (0.0, 0.853), (0.33, 0.004), 0.003);
    dab.over(cover(strip), Dab { coat: 1.0, glow: 0.8, ..Dab::plain(srgb(0.6, 0.03, 0.03), 0.2) });
    let name = letters::ink("FAHRGEFÜHL", Vec2::new(x, y - 0.800), 0.030);
    dab.over(name, Dab { metal: 0.9, coat: 1.0, ..Dab::plain(srgb(0.72, 0.72, 0.74), 0.22) });
    // The plate in a hollow of its own.
    let hollow = bar(q, (0.0, 0.655), (0.315, 0.078), 0.03);
    dab.shade *= 1.0 - 0.45 * smooth(0.012, -0.05, hollow) * (0.45 + 0.55 * smooth(0.62, 0.73, y));
    dab.seam(hollow.abs() + 0.0015);
    plate(dab, Vec2::new(x, y - 0.652));
    // The bumper's joint, the dark apron under it, reflectors.
    dab.seam((y - 0.568).abs().max(0.35 - q.x));
    let apron = y - 0.505 - 0.05 * smooth(0.52, 0.86, q.x);
    dab.over(cover(apron), dark_plastic());
    dab.shade *= 1.0 - 0.5 * smooth(0.49, 0.36, y);
    let tunnel = within(q, &[(-0.1, 0.472), (0.40, 0.472), (0.47, 0.30), (-0.1, 0.30)]);
    dab.over(cover(tunnel), Dab { shade: 0.3, ..Dab::plain(srgb(0.035, 0.035, 0.037), 0.7) });
    dab.over(cover(bar(q, (0.70, 0.532), (0.07, 0.010), 0.004)), Dab { coat: 1.0, ..Dab::plain(srgb(0.45, 0.02, 0.02), 0.2) });
}

/// The body from the side and from above: `p` on it, `k` round it.
fn body(p: Vec3, k: f32, wheels: Wheels) -> Dab {
    let mut dab = Dab::PAINT;
    let side = Vec2::new(p.z, p.y);
    let top = Vec2::new(p.x, p.z);
    // The lower the less sky, and less again round the wheels.
    dab.shade = 0.62 + 0.38 * smooth(0.18, 0.62, p.y);
    if k < 5.2 {
        for wheel in [wheels.front, wheels.rear] {
            let d = side.distance(Vec2::new(wheel, wheels.radius)) - wheels.arch;
            dab.shade *= 1.0 - 0.45 * (-(d.max(0.0) / 0.022).powi(2)).exp();
        }
    }
    if k > 4.4 {
        // Where the cabin stands on it.
        let foot = 0.60 * smooth(-0.95, -0.4, p.z) * smooth(1.85, 1.2, p.z) + 0.16;
        let off = (p.x - foot).max(-0.95 - p.z).max(p.z - 1.75);
        dab.shade *= 1.0 - 0.45 * (-(off.max(0.0) / 0.05).powi(2)).exp();
    }
    // Two stripes over everything.
    if k > 5.0 {
        dab.stripe = cover((p.x - 0.18).abs() - 0.09);
    }

    if k < 5.0 && p.z.abs() < 2.12 {
        let door = [(-0.565, 0.90), (-0.585, 0.62), (-0.60, 0.33), (-0.55, 0.262), (0.40, 0.262), (0.50, 0.32), (0.575, 0.50), (0.60, 0.66), (0.565, 0.95)];
        dab.seam(along(side, &door));
        // The handle lies in a hollow.
        let hollow = bar(side, (0.40, 0.757), (0.082, 0.021), 0.018);
        dab.shade *= 1.0 - 0.5 * cover(hollow) * smooth(0.735, 0.775, p.y);
        dab.seam(bar(side, (0.40, 0.757), (0.074, 0.010), 0.008).abs() + 0.001);
        // Air out behind the front wheel and in before the rear one.
        let out = within(side, &[(-0.80, 0.60), (-0.665, 0.60), (-0.70, 0.40), (-0.755, 0.40)]) - 0.004;
        dab.shade *= 1.0 - 0.3 * (-(out.max(0.0) / 0.015).powi(2)).exp();
        dab.over(cover(out), Dab { shade: 0.35, ..Dab::plain(srgb(0.03, 0.03, 0.032), 0.7) });
        dab.over(cover(along(side, &[(-0.785, 0.515), (-0.690, 0.515)]) - 0.0045), Dab { metal: 0.9, ..Dab::plain(srgb(0.70, 0.70, 0.72), 0.25) });
        let scoop = within(side, &[(0.665, 0.70), (0.86, 0.735), (0.90, 0.70), (0.885, 0.50), (0.80, 0.47)]) - 0.006;
        dab.shade *= 1.0 - 0.35 * (-(scoop.max(0.0) / 0.02).powi(2)).exp();
        dab.over(cover(scoop), Dab { shade: 0.3, ..Dab::plain(srgb(0.03, 0.03, 0.032).lerp(srgb(0.11, 0.11, 0.12), (0.5 + 0.5 * (p.y * 330.0).sin()).powi(3)), 0.7) });
        // Joints of the bumpers, the tank's lid.
        dab.seam(along(side, &[(-1.655, 0.36), (-1.69, 0.50), (-1.74, 0.62)]));
        dab.seam(along(side, &[(1.755, 0.40), (1.80, 0.60), (1.99, 0.735)]));
        dab.seam(((side - Vec2::new(1.38, 0.855)).length() - 0.062).abs() + 0.001);
        dab.over(cover(bar(side, (-1.93, 0.475), (0.045, 0.011), 0.005)), Dab { coat: 1.0, ..Dab::plain(srgb(0.85, 0.38, 0.03), 0.2) });
        // The dark skirt, higher up at the back.
        dab.over(cover(p.y - 0.228 - 0.05 * smooth(-1.7, -2.0, p.z)), dark_plastic());
        dab.over(cover(p.y - 0.30 - 0.225 * smooth(1.86, 2.08, p.z)) * smooth(1.72, 1.74, p.z), dark_plastic());
    }
    if k > 4.0 && p.z < -0.8 {
        // The bonnet: its joint, and slots for the heat.
        dab.seam(along(top, &[(-0.1, -2.05), (0.22, -2.04), (0.42, -1.99), (0.505, -1.90), (0.60, -1.40), (0.655, -0.95)]));
        let slots = within(top, &[(0.20, -1.60), (0.40, -1.56), (0.43, -1.28), (0.25, -1.30)]) - 0.008;
        dab.shade *= 1.0 - 0.25 * (-(slots.max(0.0) / 0.02).powi(2)).exp();
        let slat = smooth(0.25, 0.75, ((p.z + 0.12 * p.x) / 0.055).rem_euclid(1.0));
        dab.over(cover(slots), Dab { shade: 0.45, ..Dab::plain(srgb(0.03, 0.03, 0.032).lerp(srgb(0.13, 0.13, 0.135), slat), 0.55) });
        // Under the wipers.
        dab.over(cover(within(top, &[(-0.1, -0.985), (0.45, -0.965), (0.70, -0.90), (0.70, -0.75), (-0.1, -0.75)])), Dab { shade: 0.6, ..dark_plastic() });
    }
    if k > 3.4 && p.z < -1.5 {
        // The headlamps, swept back over the shoulder.
        let lamp = within(top, &[(0.475, -2.065), (0.60, -2.105), (0.76, -2.06), (0.875, -1.90), (0.885, -1.66), (0.80, -1.70), (0.66, -1.90)]) - 0.006;
        dab.seam(lamp - 0.003);
        if lamp < 0.01 {
            let mut inside = Dab { coat: 1.0, ..Dab::plain(srgb(0.10, 0.10, 0.11), 0.2) };
            for (at, r) in [(Vec2::new(0.745, -1.925), 0.062), (Vec2::new(0.615, -2.020), 0.050)] {
                let d = top.distance(at);
                inside.over(cover(d - r - 0.008), Dab { metal: 0.95, coat: 1.0, ..Dab::plain(srgb(0.74, 0.75, 0.77), 0.18) });
                let bowl = srgb(0.30, 0.32, 0.35) * (0.25 + 0.75 * (d / r).powi(2)) + srgb(0.8, 0.85, 0.9) * (1.0 - smooth(0.0, 0.35 * r, (top - at - Vec2::new(-0.2, 0.25) * r).length()));
                inside.over(cover(d - r), Dab { coat: 1.0, glow: 0.35 * smooth(r, 0.2 * r, d), ..Dab::plain(bowl, 0.08) });
            }
            let line = along(top, &[(0.50, -2.058), (0.605, -2.085), (0.745, -2.042), (0.850, -1.895), (0.862, -1.72)]);
            inside.over(cover(line - 0.0065), Dab { coat: 1.0, glow: 1.0, ..Dab::plain(srgb(0.9, 0.92, 0.95), 0.2) });
            dab.over(cover(lamp), inside);
        }
    }
    if k > 4.0 && p.z > 1.4 {
        dab.seam(along(top, &[(0.60, 1.55), (0.655, 1.80), (0.66, 2.02), (0.60, 2.065), (-0.1, 2.085)]));
    }
    // Round the corners the two ends go on.
    if p.z < -2.09 && k < 6.6 {
        nose(&mut dab, p.x, p.y);
    }
    if p.z > 2.05 {
        tail(&mut dab, p.x, p.y);
    } else if p.z > 1.86 && k < 5.0 {
        // The lamps reach round the corner.
        let lens = within(side, &[(1.90, 0.845), (2.3, 0.858), (2.3, 0.784), (1.955, 0.79)]) - 0.004;
        dab.seam(lens - 0.004);
        dab.over(cover(lens), Dab { coat: 1.0, glow: (-((lens + 0.014) / 0.005).powi(2)).exp(), ..Dab::plain(srgb(0.42, 0.02, 0.02), 0.15) });
    }
    dab
}

fn cabin(p: Vec3, k: f32) -> Dab {
    let mut dab = Dab::PAINT;
    let side = Vec2::new(p.z, p.y);
    let top = Vec2::new(p.x, p.z);
    dab.stripe = if k > 2.6 { cover((p.x - 0.18).abs() - 0.09) } else { 0.0 };
    let seal = Dab::plain(srgb(0.035, 0.035, 0.037), 0.55);
    if k < 2.1 {
        let window = within(side, &[(-0.585, 0.925), (-0.42, 0.995), (-0.16, 1.098), (0.12, 1.150), (0.50, 1.158), (0.80, 1.112), (1.03, 1.020), (1.10, 0.950), (1.06, 0.918), (0.2, 0.905), (-0.5, 0.905)]) - 0.006;
        dab.over(cover(window - 0.013), seal);
        let mut pane = glass();
        // Seats and the far window show through a little.
        let head = bar(side, (0.16, 1.03), (0.055, 0.045), 0.03).min(bar(side, (0.20, 0.94), (0.10, 0.09), 0.04));
        pane.color *= 1.0 + 0.9 * smooth(1.0, 1.13, p.y) - 0.6 * smooth(0.012, -0.012, head);
        dab.over(cover(window), pane);
        dab.over(cover(window).min(cover((p.z - 0.545 + 0.25 * (p.y - 0.9)).abs() - 0.030)), black());
        dab.shade *= 0.72 + 0.28 * smooth(0.86, 0.96, p.y);
    } else {
        // Windscreen and rear window, wide at the foot.
        let front = within(top, &[(-0.1, -0.165), (0.40, -0.175), (0.520, -0.215), (0.655, -0.70), (0.69, -0.90), (-0.1, -1.0)]) - 0.008;
        let back = within(top, &[(-0.1, 1.000), (0.36, 1.010), (0.455, 1.050), (0.470, 1.35), (0.43, 1.60), (0.36, 1.66), (-0.1, 1.68)]) - 0.008;
        let edge = front.min(back);
        dab.shade *= 1.0 - 0.3 * (-(edge.max(0.0) / 0.015).powi(2)).exp();
        dab.over(cover(edge - 0.012), seal);
        let mut pane = glass();
        // Dark at the top against the sun, the dashboard at the foot.
        pane.color *= 0.55 + 0.9 * smooth(-0.24, -0.5, p.z) * smooth(-0.86, -0.62, p.z);
        if p.z > 0.0 {
            // The heater's wires.
            pane.color = glass().color * (0.8 + 0.5 * (1.0 - ((p.z / 0.042).fract() - 0.5).abs() / 0.06).clamp(0.0, 1.0));
        }
        dab.over(cover(edge), pane);
        // A black border baked into the glass, fading out in dots.
        dab.over(cover(edge) * smooth(-0.035, -0.012, edge), black());
        let wiper = along(top, &[(0.02, -0.80), (0.52, -0.735)]).min(along(Vec2::new(-top.x, top.y), &[(-0.42, -0.815), (0.05, -0.79)]));
        dab.over(cover(wiper - 0.006), Dab::plain(srgb(0.03, 0.03, 0.03), 0.6));
    }
    dab
}

/// The whole surface, for any colour of paint: a spot's own colour (sRGB),
/// how much of it is paint, how much stripe, how much lacquer.
pub struct Skin(Vec<[u8; 6]>);

fn encode(v: f32) -> f32 {
    if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

impl Skin {
    /// `body_at` and `cabin_at`: the place on the car of a point of either
    /// surface, by how far along and round it is. With it come two pictures
    /// that are the same for every colour: sky seen, roughness and metal; and
    /// what glows.
    pub fn new(body_at: impl Fn(f32, f32) -> Vec3, cabin_at: impl Fn(f32, f32) -> Vec3, wheels: Wheels) -> (Skin, Image, Image) {
        // The surfaces are slow to work out and smooth: by a grid.
        const COLUMNS: usize = 360;
        const ROWS: usize = 90;
        let grid = |at: &dyn Fn(Vec2) -> Vec3| -> Vec<Vec3> {
            (0..(COLUMNS + 1) * (ROWS + 1)).map(|i| at(Vec2::new((i % (COLUMNS + 1)) as f32 / COLUMNS as f32, (i / (COLUMNS + 1)) as f32 / ROWS as f32))).collect()
        };
        let round = |v: f32| station(&ROUND, v * ROUND[7]);
        let over = |v: f32| station(&OVER, v * OVER[5]);
        let bodies = grid(&|t| body_at((t.x - 0.5) * 2.0 * REACH, round(t.y)));
        let cabins = grid(&|t| cabin_at(CABIN_Z.0 + t.x * (CABIN_Z.1 - CABIN_Z.0), over(t.y)));
        let look = |points: &[Vec3], t: Vec2| {
            let (x, y) = (t.x * COLUMNS as f32, t.y * ROWS as f32);
            let (i, j) = ((x as usize).min(COLUMNS - 1), (y as usize).min(ROWS - 1));
            let (fx, fy) = (x - i as f32, y - j as f32);
            let at = |i: usize, j: usize| points[j * (COLUMNS + 1) + i];
            at(i, j).lerp(at(i + 1, j), fx).lerp(at(i, j + 1).lerp(at(i + 1, j + 1), fx), fy)
        };
        let paint = |x: f32, y: f32| -> Dab {
            if let Some(t) = BODY.within(x, y) {
                return body(look(&bodies, t), round(t.y), wheels);
            }
            if let Some(t) = CABIN.within(x, y) {
                return cabin(look(&cabins, t), over(t.y));
            }
            if let Some(t) = NOSE.within(x, y) {
                let mut dab = Dab { shade: 0.62 + 0.38 * smooth(0.18, 0.55, NOSE_Y.1 - t.y * (NOSE_Y.1 - NOSE_Y.0)), ..Dab::PAINT };
                let (x, y) = ((t.x - 0.5) * 2.0 * NOSE_X, NOSE_Y.1 - t.y * (NOSE_Y.1 - NOSE_Y.0));
                dab.stripe = cover((x.abs() - 0.18).abs() - 0.09);
                nose(&mut dab, x, y);
                return dab;
            }
            if let Some(t) = TAIL.within(x, y) {
                let mut dab = Dab::PAINT;
                let (x, y) = ((t.x - 0.5) * 2.0 * TAIL_X, TAIL_Y.1 - t.y * (TAIL_Y.1 - TAIL_Y.0));
                dab.stripe = cover((x.abs() - 0.18).abs() - 0.09) * cover(0.74 - y);
                tail(&mut dab, x, y);
                return dab;
            }
            Patch::ALL.into_iter().find(|p| p.field().within(x, y).is_some()).map_or(Dab::PAINT, |p| p.dab())
        };
        let mut dabs = vec![Dab::PAINT; WIDE * HIGH];
        let rows = HIGH.div_ceil(4);
        std::thread::scope(|scope| {
            for (part, dabs) in dabs.chunks_mut(rows * WIDE).enumerate() {
                let paint = &paint;
                scope.spawn(move || {
                    for (i, dab) in dabs.iter_mut().enumerate() {
                        *dab = paint((i % WIDE) as f32 + 0.5, (part * rows + i / WIDE) as f32 + 0.5);
                    }
                });
            }
        });
        // Paint has a little grain: flakes that catch the light.
        let grain = |i: usize| 0.03 * (hash((i % WIDE) as i32, (i / WIDE) as i32, 77) - 0.5);
        let surface = textures::picture(WIDE, HIGH, false, dabs.iter().enumerate().map(|(i, d)| [d.shade, d.rough + d.paint * grain(i), d.metal, 1.0]).collect());
        let glow = textures::picture(WIDE, HIGH, false, dabs.iter().map(|d| [d.glow, d.glow, d.glow, 1.0]).collect());
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let small = |d: &Dab| [byte(encode(d.color.x)), byte(encode(d.color.y)), byte(encode(d.color.z)), byte(d.paint), byte(d.stripe), byte(d.coat)];
        (Skin(dabs.iter().map(small).collect()), surface, glow)
    }

    /// The colours, for this paint; how much lacquer there is, in place of
    /// alpha. `small`: half the size, for cars that are never as near.
    pub fn colors(&self, paint: Vec3, stripes: Option<Vec3>, small: bool) -> Image {
        let part = |b: u8| b as f32 / 255.0;
        let linear: Vec<f32> = (0..=255).map(|b| Color::srgb_u8(b, 0, 0).to_linear().red).collect();
        let whole = |v: Vec3| [encode(v.x), encode(v.y), encode(v.z)];
        let plain = whole(paint);
        let texel = |&[r, g, b, much, stripe, coat]: &[u8; 6]| -> [f32; 4] {
            // Most of it is one or the other.
            let [r, g, b] = match (much, stripe) {
                (0, _) => [part(r), part(g), part(b)],
                (255, 0) => plain,
                _ => {
                    let own = Vec3::new(linear[r as usize], linear[g as usize], linear[b as usize]);
                    let color = stripes.map_or(paint, |s| paint.lerp(s, part(stripe)));
                    whole(own.lerp(color, part(much)))
                }
            };
            [r, g, b, part(coat)]
        };
        if !small {
            return textures::picture(WIDE, HIGH, true, self.0.iter().map(texel).collect());
        }
        let half = (0..WIDE / 2 * HIGH / 2).map(|i| {
            let k = 2 * (i / (WIDE / 2)) * WIDE + 2 * (i % (WIDE / 2));
            let four = [k, k + 1, k + WIDE, k + WIDE + 1].map(|k| texel(&self.0[k]));
            std::array::from_fn(|c| four.iter().map(|t| t[c]).sum::<f32>() / 4.0)
        });
        textures::picture(WIDE / 2, HIGH / 2, true, half.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_and_metres_agree() {
        for k in 0..70 {
            let k = k as f32 / 10.0;
            assert!((station(&ROUND, metres(&ROUND, k)) - k).abs() < 1e-3, "{k}");
        }
    }

    #[test]
    fn shapes_know_their_inside() {
        let square = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        assert!((within(Vec2::splat(0.5), &square) + 0.5).abs() < 1e-5);
        assert!((within(Vec2::new(1.5, 0.5), &square) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn nothing_overlaps_in_the_picture() {
        let mut fields = vec![BODY, CABIN, NOSE, TAIL];
        fields.extend(Patch::ALL.map(|p| p.field()));
        for (i, a) in fields.iter().enumerate() {
            assert!(a.x + a.w <= WIDE as f32 && a.y + a.h <= HIGH as f32, "field {i} sticks out");
            for (j, b) in fields.iter().enumerate().skip(i + 1) {
                let apart = a.x + a.w + MARGIN < b.x || b.x + b.w + MARGIN < a.x || a.y + a.h + MARGIN < b.y || b.y + b.h + MARGIN < a.y;
                assert!(apart, "fields {i} and {j}");
            }
        }
    }
}
