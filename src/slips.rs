//! What a slip road is built of: its asphalt, lines, rails, the covered
//! bend, and the signs before it. Where it goes is `junction`'s.

use std::f32::consts::FRAC_PI_2;

use bevy::{math::DVec3, prelude::*};

use crate::{
    junction::{CALM, GORE, Horn, LANE, OPEN, ROOFED, WIDE},
    letters,
    route::Way,
    shapes::{Shape, srgb},
    textures::fbm,
};

/// Under the roof: how high it is inside, and from outside.
const HIGH: f32 = 5.4;
const TOP: f32 = 6.0;
/// The walls' thickness, m.
const THICK: f32 = 0.5;

/// Corners and faces of something that holds a car.
pub type Faces = (Vec<Vec3>, Vec<[u32; 3]>);

/// The shapes and colliders of the piece it belongs to.
pub struct Into<'a> {
    pub asphalt: &'a mut Shape,
    /// The asphalt no rain gets to.
    pub covered: &'a mut Shape,
    pub paint: &'a mut Shape,
    pub things: &'a mut Shape,
    pub lamps: &'a mut Shape,
    pub deck: &'a mut Faces,
    pub rails: &'a mut Faces,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// From its middle to the rail or the wall.
fn wall(y: f64) -> f32 {
    if y >= OPEN { WIDE } else { Horn::half(y) as f32 + 0.7 + 0.6 * smooth(OPEN as f32 - 20.0, OPEN as f32, y as f32) }
}

pub fn build(w: &Way, horn: &Horn, local: &dyn Fn(DVec3) -> Vec3, to: Into) {
    // The side of it away from the road, looking outward: 1 right, −1 left.
    let m = (horn.side * horn.out) as f32;
    // `x` is right of its middle, looking outward.
    let spot = |y: f64, x: f32, lift: f32| local(horn.beside(w, y, (x * m) as f64)) + Vec3::Y * lift;
    let turned = |y: f64, d: f32| Transform::default().looking_to(horn.at(w, y).1.as_vec3() * d, Vec3::Y).rotation;
    let open: Vec<f64> = (0..9).map(|i| i as f64 * GORE / 9.0).chain((0..=9).map(|i| GORE + (OPEN - GORE) * i as f64 / 9.0)).collect();
    let roofed: Vec<f64> = (0..=40).map(|i| OPEN + ROOFED * i as f64 / 40.0).collect();
    // The edge toward the road: up to the gore it is that road's.
    let inner = |y: f64| if y <= GORE { (15.99 - Horn::off(y)) as f32 } else { -Horn::half(y) as f32 };

    let row = |y: f64, a: f32, b: f32| -> Vec<(Vec3, Vec3, Vec2)> {
        let (a, b) = if m > 0.0 { (a, b) } else { (-b, -a) };
        (0..=6)
            .map(|c| {
                let x = a + (b - a) * c as f32 / 6.0;
                let worn = (-(((x.abs()) - 0.8) / 0.5).powi(2)).exp();
                let shade = (0.92 + 0.22 * (fbm(x * 0.2, y as f32 * 0.03, 0, 3, 61) - 0.5)) * (1.0 - 0.12 * worn);
                (spot(y, x, 0.0), Vec3::splat(shade), Vec2::new(x / 5.0, y as f32 / 4.923))
            })
            .collect()
    };
    to.asphalt.ribbon(&open.iter().map(|&y| row(y, inner(y), Horn::half(y) as f32)).collect::<Vec<_>>(), false);
    to.covered.ribbon(&roofed.iter().map(|&y| row(y, -WIDE - 0.1, WIDE + 0.1)).collect::<Vec<_>>(), false);

    let white = srgb(0.93, 0.93, 0.90);
    let mut line = |ys: &[f64], x: &dyn Fn(f64) -> f32| {
        let rows: Vec<_> = ys.iter().map(|&y| [-0.12f32, 0.12].map(|e| (spot(y, x(y) * m + e, 0.016), white, Vec2::new(e + 0.12, y as f32 / 2.0))).to_vec()).collect();
        to.paint.ribbon(&rows, false);
    };
    let edge = |y: f64| Horn::half(y) as f32 - 0.25;
    // Beside the lane that leads to it, too.
    let before: Vec<f64> = (0..=25).map(|i| -LANE * (1.0 - i as f64 / 25.0)).collect();
    line(&before, &edge);
    line(&open, &edge);
    line(&roofed, &|_| 3.35);
    line(&roofed, &|_| -3.35);
    let apart: Vec<f64> = open.iter().copied().filter(|y| *y >= 32.0).collect();
    line(&apart, &|y| -edge(y));
    // Between the two ways nobody drives: slanted bars.
    for i in 0..4 {
        let y = 45.0 + 8.0 * i as f64;
        let (a, b) = ((13.1 - Horn::off(y)) as f32 * m, (-edge(y) - 0.2) * m);
        let slant = 2.0 + 0.4 * i as f64;
        let quad = [spot(y, a, 0.015), spot(y + 1.0, a, 0.015), spot(y + 1.0 - slant, b, 0.015), spot(y - slant, b, 0.015)];
        to.paint.quad(if m > 0.0 { [quad[0], quad[3], quad[2], quad[1]] } else { quad }, white);
    }

    // Rails on the open curve: away from the road all along, toward it from
    // where the road's own begins again.
    let steel = srgb(0.62, 0.65, 0.68);
    let gore: Vec<f64> = open.iter().copied().filter(|y| *y >= GORE - 0.01).collect();
    for (s, ys) in [(m, &open), (-m, &gore)] {
        let beam = [(0.0, 0.38), (0.05, 0.44), (0.05, 0.50), (0.0, 0.56), (0.05, 0.62), (0.05, 0.68), (0.0, 0.74)];
        for pair in beam.windows(2) {
            for back in [false, true] {
                let rows: Vec<_> = ys
                    .iter()
                    .map(|&y| {
                        let p = |(u, high): (f32, f32)| (spot(y, s * (wall(y) + u + if back { 0.02 } else { 0.0 }), high), steel * (0.75 + 4.0 * u), Vec2::ZERO);
                        if (s > 0.0) != back { vec![p(pair[0]), p(pair[1])] } else { vec![p(pair[1]), p(pair[0])] }
                    })
                    .collect();
                to.things.ribbon(&rows, false);
            }
        }
        let mut y = ys[0];
        while y < OPEN {
            to.things.cuboid(Transform::from_translation(spot(y, s * (wall(y) + 0.12), 0.1)).with_rotation(turned(y, 1.0)), Vec3::new(0.10, 1.2, 0.12), steel * 0.7);
            y += 4.0;
        }
    }

    // The roof and its walls.
    let (tile, dark, concrete) = (srgb(0.80, 0.80, 0.74), srgb(0.34, 0.34, 0.33), srgb(0.62, 0.61, 0.57));
    let (a, b) = (WIDE, WIDE + THICK);
    let around = [
        ((a, -0.2), (a, 2.4), tile),
        ((a, 2.4), (a, HIGH), dark),
        ((a, HIGH), (-a, HIGH), dark * 0.9),
        ((-a, HIGH), (-a, 2.4), dark),
        ((-a, 2.4), (-a, -0.2), tile),
        ((-b, -2.0), (-b, TOP), concrete),
        ((-b, TOP), (b, TOP), concrete * 0.85),
        ((b, TOP), (b, -2.0), concrete),
    ];
    for (from, till, color) in around {
        let rows: Vec<_> = roofed.iter().map(|&y| [from, till].map(|(x, high): (f32, f32)| (spot(y, x, high), color, Vec2::ZERO)).to_vec()).collect();
        to.things.ribbon(&rows, false);
    }
    let end = OPEN + ROOFED;
    for (y, thick) in [(OPEN, 0.8f32), (end, 0.5)] {
        let mut put = |x: f32, high: f32, size: Vec3| to.things.cuboid(Transform::from_translation(spot(y, x, high)).with_rotation(turned(y, 1.0)), size, concrete);
        if y == end {
            put(0.0, 2.0, Vec3::new(2.0 * b, 8.0, thick));
            continue;
        }
        put(0.0, HIGH + 0.65, Vec3::new(2.0 * b + 0.5, 1.3, thick));
        for s in [-1.0f32, 1.0] {
            put(s * (WIDE + 0.4), 2.2, Vec3::new(0.8, HIGH + 3.0, thick));
        }
    }
    for i in 0..26 {
        let y = OPEN + 5.0 + 10.0 * i as f64;
        let turn = turned(y, 1.0);
        to.lamps.cuboid(Transform::from_translation(spot(y, 0.0, HIGH - 0.08)).with_rotation(turn), Vec3::new(0.45, 0.12, 3.4), Vec3::new(1.0, 0.90, 0.70) * 2.2);
        if i % 2 == 1 {
            continue;
        }
        // Red arrows on the outer wall: it goes on bending.
        let face = Transform::from_translation(spot(y, -m * (WIDE - 0.04), 1.55)).looking_to(horn.from_road(horn.at(w, y).1).as_vec3() * -1.0, Vec3::Y);
        to.things.cuboid(face, Vec3::new(2.2, 1.0, 0.05), srgb(0.72, 0.03, 0.04));
        for x in [-0.55f32, 0.15] {
            for up in [-1.0f32, 1.0] {
                let bar = face * Transform::from_xyz(x + 0.17, 0.17 * up, 0.035).with_rotation(Quat::from_rotation_z(-0.785 * up));
                to.things.cuboid(bar, Vec3::new(0.62, 0.17, 0.03), white);
            }
        }
    }

    // What holds the car up, and what holds it in.
    let mut deck = |ys: &[f64], a: &dyn Fn(f64) -> f32, b: &dyn Fn(f64) -> f32| {
        let first = to.deck.0.len() as u32;
        for &y in ys {
            let (a, b) = if m > 0.0 { (a(y), b(y)) } else { (-b(y), -a(y)) };
            to.deck.0.extend([spot(y, a, 0.0), spot(y, b, 0.0)]);
        }
        for i in 0..ys.len() as u32 - 1 {
            let i = first + 2 * i;
            to.deck.1.extend([[i, i + 1, i + 2], [i + 1, i + 3, i + 2]]);
        }
    };
    deck(&open, &|y| inner(y) - if y <= GORE { 1.0 } else { 0.8 }, &|y| Horn::half(y) as f32 + 1.4);
    deck(&roofed, &|_| -WIDE - 0.3, &|_| WIDE + 0.3);
    let all: Vec<f64> = open.iter().chain(&roofed[1..]).copied().collect();
    let (corners, faces) = to.rails;
    for (s, ys) in [(m, &all[..]), (-m, &all[open.len() - gore.len()..])] {
        let first = corners.len() as u32;
        for &y in ys {
            corners.extend([spot(y, s * wall(y), -0.6), spot(y, s * wall(y), if y >= OPEN { HIGH } else { 0.9 })]);
        }
        for i in 0..ys.len() as u32 - 1 {
            let (a, b) = (first + 2 * i, first + 2 * i + 2);
            let quad = [[a, a + 1, b], [b, a + 1, b + 1]];
            // Facing the lane.
            faces.extend(if s < 0.0 { quad.map(|[x, y, z]| [x, z, y]) } else { quad });
        }
    }
    let first = corners.len() as u32;
    corners.extend([spot(end, -WIDE, -0.6), spot(end, WIDE, -0.6), spot(end, WIDE, HIGH), spot(end, -WIDE, HIGH)]);
    faces.extend([[0, 1, 2], [0, 2, 3]].map(|f: [u32; 3]| f.map(|i| i + first)));
}

/// A round white sign with a red rim.
pub fn disc(things: &mut Shape, at: Transform, limit: u32) {
    let (white, black) = (srgb(0.93, 0.93, 0.91), srgb(0.03, 0.03, 0.035));
    let disc = at * Transform::from_rotation(Quat::from_rotation_x(FRAC_PI_2));
    things.round(disc * Transform::from_xyz(0.0, -0.04, 0.0), 0.66, 0.66, 0.04, 32, srgb(0.78, 0.04, 0.05));
    things.round(disc * Transform::from_xyz(0.0, -0.05, 0.0), 0.66, 0.66, 0.01, 32, srgb(0.56, 0.58, 0.60));
    things.round(disc, 0.50, 0.50, 0.02, 32, white);
    things.text(at * Transform::from_xyz(0.0, 0.0, 0.035), &limit.to_string(), if limit > 99 { 0.40 } else { 0.52 }, black);
}

/// The signs before the exits, those that stand between `from` and `till`.
pub fn signs(w: &Way, from: f64, till: f64, road: &dyn Fn(f64, f32, f32) -> Vec3, things: &mut Shape) {
    let (white, blue, steel) = (srgb(0.93, 0.93, 0.91), srgb(0.02, 0.16, 0.52), srgb(0.50, 0.53, 0.56));
    for horn in &w.horns {
        let side = horn.side as f32;
        let facing = |t: f64, u: f32, high: f32| Transform::from_translation(road(t, u, high)).looking_to(w.forward(t).as_vec3() * side, Vec3::Y);
        let here = |y: f64| Some(horn.nose + horn.out * y).filter(|t| (from..till).contains(t));
        // How fast one should go round, whichever way.
        for (y, exit) in [(20.0, true), (OPEN - 6.0, true)] {
            if horn.exit != exit {
                continue;
            }
            if let Some(t) = here(y) {
                let at = facing(t, side * (Horn::off(y) + Horn::half(y) + 1.7) as f32, 0.0);
                things.cuboid(at * Transform::from_xyz(0.0, 1.0, -0.10), Vec3::new(0.09, 4.6, 0.09), steel);
                disc(things, at * Transform::from_xyz(0.0, 2.7, 0.0), CALM);
            }
        }
        if !horn.exit {
            continue;
        }
        let plate = |things: &mut Shape, at: Transform, wide: f32, high: f32| {
            things.cuboid(at * Transform::from_xyz(0.0, 0.0, -0.01), Vec3::new(wide, high, 0.10), white);
            things.back(at, wide, high, 0.07);
            things.cuboid(at * Transform::from_xyz(0.0, 0.0, 0.02), Vec3::new(wide - 0.14, high - 0.14, 0.10), blue);
        };
        let write = |things: &mut Shape, at: Transform, text: &str, high: f32, room: f32| {
            let high = high * (room / letters::width(text, high)).min(1.0);
            things.text(at * Transform::from_xyz(0.0, 0.0, 0.085), text, high, white);
        };
        // Up and to the right.
        let arrow = |things: &mut Shape, at: Transform, long: f32| {
            let at = at * Transform::from_xyz(0.0, 0.0, 0.085).with_rotation(Quat::from_rotation_z(-0.785));
            things.cuboid(at, Vec3::new(0.16 * long, long, 0.02), white);
            for x in [-1.0f32, 1.0] {
                things.cuboid(at * Transform::from_xyz(0.17 * long * x, 0.34 * long, 0.0).with_rotation(Quat::from_rotation_z(0.785 * x)), Vec3::new(0.15 * long, 0.52 * long, 0.02), white);
            }
        };
        // What to follow: the other way's number and cities, or the exit's name.
        let lines: Vec<&str> = if horn.turns { horn.name.split(' ').collect() } else { horn.toward.iter().map(String::as_str).collect() };
        // Over the lane, where it begins.
        if let Some(t) = here(-LANE + 6.0) {
            things.cuboid(facing(t, side * 18.6, 4.0), Vec3::new(0.45, 9.6, 0.45), steel);
            things.cuboid(facing(t, side * 14.2, 8.6), Vec3::new(9.2, 0.5, 0.4), steel);
            let at = facing(t, side * 13.6, 7.5) * Transform::from_xyz(0.0, 0.0, 0.35);
            plate(things, at, 7.6, 3.4);
            arrow(things, at * Transform::from_xyz(2.9, 0.0, 0.0), 1.7);
            for (n, line) in lines.iter().take(2).enumerate() {
                write(things, at * Transform::from_xyz(-0.95, 0.12 - 0.98 * n as f32, 0.0), line, 0.70, 5.2);
            }
            let tab = at * Transform::from_xyz(-2.6, 1.12, 0.0);
            things.cuboid(tab * Transform::from_xyz(0.0, 0.0, 0.07), Vec3::new(letters::width(&horn.number, 0.55) + 0.5, 0.80, 0.02), white);
            things.text(tab * Transform::from_xyz(0.0, 0.0, 0.085), &horn.number, 0.55, blue);
        }
        let stand = |t: f64, wide: f32| facing(t, side * (20.0 + wide / 2.0), 0.0);
        let legs = |things: &mut Shape, at: Transform, wide: f32| {
            for x in [-1.0f32, 1.0] {
                things.cuboid(at * Transform::from_xyz(x * wide * 0.36, 1.2, -0.12), Vec3::new(0.16, 5.4, 0.16), steel);
            }
        };
        // Beside the road, 300 m before that.
        if let Some(t) = here(-LANE - 300.0) {
            let text = format!("{}  {}", horn.number, lines.join(" "));
            let wide = (letters::width(&text, 0.62) + 1.2).max(4.0);
            let at = stand(t, wide);
            legs(things, at, wide);
            plate(things, at * Transform::from_xyz(0.0, 3.2, 0.0), wide, 2.3);
            write(things, at * Transform::from_xyz(0.0, 3.68, 0.0), &text, 0.62, wide);
            write(things, at * Transform::from_xyz(0.0, 2.68, 0.0), "300 M", 0.62, wide);
        }
        // The junction's name, a kilometre before the first of its exits.
        let first = !w.horns.iter().any(|h| h.exit && h.side == horn.side && h.name == horn.name && (h.nose - horn.nose) * horn.out < 0.0 && (h.nose - horn.nose).abs() < 1000.0);
        if let Some(t) = here(-LANE - 800.0).filter(|_| first && !horn.turns) {
            let wide = letters::width(&horn.name, 0.72) + 3.6;
            let at = stand(t, wide);
            legs(things, at, wide);
            plate(things, at * Transform::from_xyz(0.0, 3.4, 0.0), wide, 2.5);
            write(things, at * Transform::from_xyz(1.1, 3.9, 0.0), &horn.name, 0.72, wide);
            write(things, at * Transform::from_xyz(1.1, 2.8, 0.0), "1000 M", 0.62, wide);
            // Two roads that cross.
            for turn in [0.75f32, -0.75] {
                things.cuboid(at * Transform::from_xyz(1.45 - wide / 2.0, 3.4, 0.08).with_rotation(Quat::from_rotation_z(turn)), Vec3::new(0.20, 1.35, 0.02), white);
            }
        }
        // And where the two part.
        if let Some(t) = here(GORE + 14.0) {
            let at = facing(t, side * 18.0, 0.0);
            things.cuboid(at * Transform::from_xyz(0.0, 1.0, -0.12), Vec3::new(0.14, 4.0, 0.14), steel);
            plate(things, at * Transform::from_xyz(0.0, 2.6, 0.0), 2.9, 1.5);
            write(things, at * Transform::from_xyz(-0.35, 2.6, 0.0), "AUSFAHRT", 0.34, 1.9);
            arrow(things, at * Transform::from_xyz(1.0, 2.6, 0.0), 0.75);
        }
    }
}
