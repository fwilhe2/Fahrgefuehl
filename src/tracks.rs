//! The circuits there are: where their roads go and what stands beside
//! them. The first is built from straights and arcs (see `circuit`), the
//! others from points a smooth curve is drawn through the neighbourhood of
//! (a closed cubic B-spline, so bends tighten and open gradually).

use std::f32::consts::PI;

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
    /// What it is like, in the menu.
    pub words: &'static str,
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

pub const TRACKS: [Track; 5] = [
    Track {
        name: "Heimring",
        key: "heimring",
        words: "2.6 km, a bit of everything",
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
    // Two long straights and two banked bends, one wider than the other.
    Track {
        name: "Hochoval",
        key: "hochoval",
        words: "2.4 km, two long straights, two banked bends",
        points: oval,
        bed: Bed::Flat,
        bank: (26.0, 1.0 / 190.0),
        line: 120.0,
        stands: &[(35.0, 1.0, 58.0), (100.0, 1.0, 58.0), (165.0, 1.0, 58.0), (230.0, 1.0, 58.0), (1250.0, -1.0, 58.0), (1320.0, -1.0, 58.0)],
        boards: &[(330.0, 1.0, "VOLLGAS"), (420.0, -1.0, "WINDSCHATTEN"), (1120.0, -1.0, "STEILWAND"), (1500.0, 1.0, "VOLLGAS"), (1620.0, -1.0, "FAHRGEFÜHL")],
        bridges: &[(1400.0, "NICHT LUPFEN")],
    },
    // Up in hairpins, along the ridge, down in fast sweeps.
    Track {
        name: "Bergpass",
        key: "bergpass",
        words: "4.0 km, up the mountain and down again",
        points: pass,
        bed: Bed::Land,
        bank: (6.0, 1.0 / 60.0),
        line: 90.0,
        stands: &[(35.0, 1.0, 58.0), (100.0, 1.0, 58.0)],
        boards: &[(250.0, -1.0, "BERGAUF"), (1690.0, -1.0, "GIPFEL"), (1900.0, 1.0, "AUSBLICK"), (2330.0, 1.0, "SPÄTBREMSER"), (2960.0, 1.0, "TALWÄRTS"), (3400.0, -1.0, "FAHRGEFÜHL")],
        bridges: &[(1780.0, "PASSHÖHE")],
    },
    // A figure of eight on pillars that leaps over itself, twice.
    Track {
        name: "Achterbahn",
        key: "achterbahn",
        words: "2.4 km, a figure of eight over itself",
        points: eight,
        bed: Bed::Pillars,
        bank: (24.0, 1.0 / 75.0),
        line: 50.0,
        stands: &[(35.0, 1.0, 58.0), (100.0, 1.0, 58.0)],
        boards: &[(250.0, -1.0, "ANSCHNALLEN"), (300.0, 1.0, "HUI")],
        bridges: &[],
    },
    // Short and never straight for long: drift.
    Track {
        name: "Kurvenkeller",
        key: "kurvenkeller",
        words: "1.9 km, hardly a straight in it",
        points: twisty,
        bed: Bed::Flat,
        bank: (0.0, 1.0),
        line: 70.0,
        stands: &[(35.0, -1.0, 58.0), (590.0, -1.0, 40.0)],
        boards: &[(130.0, -1.0, "QUERLAGE"), (420.0, 1.0, "DRIFTWINKEL"), (820.0, 1.0, "HANDBREMSE"), (1330.0, -1.0, "RAUCHZEICHEN"), (1500.0, 1.0, "FAHRGEFÜHL")],
        bridges: &[],
    },
];

/// The start straight, heading −z from `from` in steps of `step`.
fn straight(from: f32, step: f32, count: i32) -> impl Iterator<Item = Vec3> {
    (0..count).map(move |k| at(0.0, from - step * k as f32, 0.0))
}

/// A point as listed here: x, z, height.
fn at(x: f32, z: f32, y: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn list(points: &[(f32, f32, f32)]) -> impl Iterator<Item = Vec3> {
    points.iter().map(|&(x, z, y)| at(x, z, y))
}

/// The inner points of half a circle.
fn half(x: f32, z: f32, radius: f32, from: f32) -> impl Iterator<Item = Vec3> {
    (1..6).map(move |k| {
        let a = from + PI * k as f32 / 6.0;
        at(x + radius * a.cos(), z + radius * a.sin(), 0.0)
    })
}

fn oval() -> Vec<Vec3> {
    let back = (0..7).map(|k| at(382.0 - 10.0 * k as f32, -300.0 + 100.0 * k as f32, 0.0));
    straight(300.0, 100.0, 7).chain(half(190.0, -350.0, 190.0, PI)).chain(back).chain(half(161.0, 350.0, 161.0, 0.0)).collect()
}

fn pass() -> Vec<Vec3> {
    straight(160.0, 80.0, 6)
        .chain(list(&[
            (15., -330., 3.), (80., -385., 8.), (170., -380., 14.), (250., -385., 20.), (285., -415., 24.), (285., -445., 26.),
            (250., -470., 29.), (160., -468., 34.), (80., -478., 39.), (45., -505., 42.), (45., -535., 44.), (80., -565., 47.),
            (170., -560., 53.), (250., -570., 58.), (285., -598., 61.), (285., -628., 63.), (250., -655., 66.), (150., -655., 70.),
            (30., -650., 73.), (-20., -690., 75.), (-10., -750., 76.), (80., -780., 77.), (220., -770., 78.), (360., -760., 78.),
            (460., -720., 77.), (500., -620., 73.), (490., -510., 67.), (520., -410., 60.), (590., -330., 53.), (600., -240., 46.),
            (550., -170., 40.), (460., -160., 34.), (400., -210., 29.), (340., -270., 24.), (270., -250., 20.), (240., -170., 16.),
            (290., -90., 12.), (370., -40., 9.), (410., 40., 6.), (370., 130., 4.), (290., 180., 2.), (210., 170., 1.),
            (160., 220., 0.), (110., 290., 0.), (40., 300., 0.), (0., 240., 0.),
        ]))
        .collect()
}

fn eight() -> Vec<Vec3> {
    straight(200.0, 80.0, 6)
        .chain(list(&[
            (0., -280., 2.), (30., -360., 7.), (110., -400., 11.), (185., -365., 13.), (205., -290., 11.), (180., -235., 13.),
            (150., -195., 17.), (105., -157., 13.), (60., -120., 11.), (15., -88., 15.), (-30., -55., 18.), (-75., -22., 14.),
            (-120., 10., 13.), (-165., 42., 16.), (-215., 72., 17.), (-290., 62., 13.), (-345., -10., 9.), (-330., -100., 12.),
            (-255., -145., 9.), (-185., -120., 4.), (-160., -40., 1.), (-185., 40., 1.), (-230., 130., 5.), (-225., 230., 11.),
            (-150., 295., 9.), (-60., 320., 3.), (-10., 280., 0.),
        ]))
        .collect()
}

fn twisty() -> Vec<Vec3> {
    straight(150.0, 75.0, 5)
        .chain(list(&[
            (0., -225., 0.), (30., -255., 0.), (65., -255., 0.), (90., -225., 0.), (85., -150., 0.), (70., -80., 0.),
            (75., -20., 0.), (95., 5., 0.), (125., 5., 0.), (145., -20., 0.), (145., -80., 0.), (130., -150., 0.),
            (135., -225., 0.), (165., -260., 0.), (205., -255., 0.), (225., -220., 0.), (210., -160., 0.), (215., -100., 0.),
            (265., -70., 0.), (290., -30., 0.), (270., 20., 0.), (210., 45., 0.), (130., 60., 0.), (75., 80., 0.),
            (60., 115., 0.), (80., 150., 0.), (120., 175., 0.), (125., 215., 0.), (95., 250., 0.), (45., 255., 0.), (5., 220., 0.),
        ]))
        .collect()
}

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
