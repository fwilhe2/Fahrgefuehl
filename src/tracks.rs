//! The circuits there are: where their roads go and what stands beside
//! them. The first is built from straights and arcs (see `circuit`), the
//! others from points a smooth curve is drawn through the neighbourhood of
//! (a closed cubic B-spline, so bends tighten and open gradually).

use bevy::prelude::*;

/// What the road lies on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bed {
    /// Level ground.
    Flat,
    /// The land rises and falls with it.
    Land,
    /// Pillars, wherever it leaves the ground.
    Pillars,
}

pub struct Track {
    pub name: &'static str,
    /// In file names.
    pub key: &'static str,
    /// Points near the middle of the road: x, z and height. None for the
    /// first circuit, which has a layout of its own.
    pub points: fn() -> Vec<Vec3>,
    pub bed: Bed,
    /// Banking: the most, in degrees, and the bend that gets it, 1/m.
    pub bank: (f32, f32),
    /// The timing line is this far along, m.
    pub line: f32,
    /// Grandstands: metres past the line of their middle, side (right 1),
    /// length.
    pub stands: &'static [(f32, f32, f32)],
    /// Billboards: metres past the line, side, and what they say.
    pub boards: &'static [(f32, f32, &'static str)],
    /// Bridges: metres past the line, and what they say.
    pub bridges: &'static [(f32, &'static str)],
}

pub const TRACKS: [Track; 1] = [
    Track {
        name: "Heimring",
        key: "heimring",
        points: Vec::new,
        bed: Bed::Flat,
        bank: (0.0, 1.0),
        line: 40.0,
        stands: &[(35.0, 1.0, 58.0), (100.0, 1.0, 58.0), (165.0, 1.0, 58.0), (1226.0, -1.0, 44.0), (-190.0, -1.0, 58.0)],
        boards: &[
            (330.0, -1.0, "FAHRGEFÜHL"),
            (420.0, 1.0, "GRIP"),
            (640.0, -1.0, "SCHWUNG"),
            (790.0, 1.0, "KURVENLAGE"),
            (980.0, 1.0, "VOLLGAS"),
            (1080.0, -1.0, "SPÄTBREMSER"),
            (1420.0, -1.0, "DRIFTWINKEL"),
            (1600.0, 1.0, "FAHRGEFÜHL"),
            (1760.0, -1.0, "QUERLAGE"),
            (1950.0, 1.0, "VOLLGAS"),
            (2120.0, -1.0, "SCHWUNG"),
        ],
        bridges: &[(270.0, "SCHWUNG HOLEN"), (1890.0, "FAHRGEFÜHL")],
    },
];

/// The closed curve near `points`, a point about every `step` metres
/// (measured level), all the same distance apart.
pub fn curve(points: &[Vec3], step: f32) -> Vec<Vec3> {
    const FINE: usize = 60;
    let n = points.len();
    let mut fine = Vec::with_capacity(n * FINE + 1);
    for i in 0..n {
        let p = |k: usize| points[(i + n + k - 1) % n];
        for j in 0..FINE {
            let t = j as f32 / FINE as f32;
            let s = 1.0 - t;
            fine.push((p(0) * s * s * s + p(1) * (3.0 * t * t * t - 6.0 * t * t + 4.0) + p(2) * (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) + p(3) * t * t * t) / 6.0);
        }
    }
    fine.push(fine[0]);
    let mut along = vec![0.0f32];
    for pair in fine.windows(2) {
        along.push(along.last().unwrap() + pair[0].xz().distance(pair[1].xz()));
    }
    let length = *along.last().unwrap();
    let count = (length / step).round() as usize;
    let mut k = 0;
    (0..count)
        .map(|i| {
            let d = i as f32 * length / count as f32;
            while along[k + 1] < d {
                k += 1;
            }
            fine[k].lerp(fine[k + 1], (d - along[k]) / (along[k + 1] - along[k]))
        })
        .collect()
}
