//! What Germany looks like from the autobahn, from the coast to the Alps:
//! the regions the way leads through, each with its hills, woods, fields
//! and houses, and what stands about in them.
//!
//! One region turns into the next over a few kilometres, so a place's
//! looks are a mixture of numbers ([`Country`]), not a choice.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;

use crate::{
    landmarks,
    shapes::{Shape, srgb},
    textures::hash,
};

/// The land's character at a place.
#[derive(Clone, Copy)]
pub struct Country {
    /// How high the near country rolls, and the ridges behind it rise, m.
    pub rolling: f32,
    pub ridge: f32,
    /// Woods stand where their noise is above this: 0.44 is much, 0.66 little.
    pub wood: f32,
    /// How many of the trees are firs and pines.
    pub fir: f32,
    /// How much of the land is fields, and how many of those are something
    /// special: vineyards, orchards, pasture with cows.
    pub fields: f32,
    pub vines: f32,
    pub orchards: f32,
    pub cows: f32,
    pub hedges: f32,
    pub heather: f32,
    /// How often there are wind turbines, villages, blocks of a city.
    pub turbines: f32,
    pub villages: f32,
    pub town: f32,
    /// Houses of brick, and with timber frames; plaster is the rest.
    pub brick: f32,
    pub timber: f32,
    pub green: Vec3,
    pub dry: Vec3,
    /// The floor of the woods, and what they look like from afar.
    pub dark: Vec3,
    pub crops: [Vec3; 5],
}

pub struct Region {
    pub name: &'static str,
    /// Where it begins, km from Flensburg.
    pub from: f64,
    look: fn() -> Country,
}

/// Somewhere in the middle of Germany; the regions say how they differ.
fn plain() -> Country {
    Country {
        rolling: 40.0,
        ridge: 60.0,
        wood: 0.55,
        fir: 0.4,
        fields: 0.85,
        vines: 0.0,
        orchards: 0.0,
        cows: 0.05,
        hedges: 0.15,
        heather: 0.0,
        turbines: 0.35,
        villages: 0.5,
        town: 0.0,
        brick: 0.0,
        timber: 0.2,
        green: srgb(0.38, 0.45, 0.21),
        dry: srgb(0.55, 0.52, 0.33),
        dark: srgb(0.21, 0.27, 0.15),
        crops: [srgb(0.76, 0.66, 0.34), srgb(0.50, 0.40, 0.28), srgb(0.42, 0.52, 0.20), srgb(0.60, 0.58, 0.26), srgb(0.34, 0.44, 0.22)],
    }
}

const RAPE: Vec3 = Vec3::new(0.76, 0.60, 0.012);

pub const REGIONS: [Region; 13] = [
    Region {
        name: "SCHLESWIG-HOLSTEIN",
        from: -1.0e9,
        look: || Country {
            rolling: 15.0,
            ridge: 0.0,
            wood: 0.67,
            fir: 0.08,
            cows: 0.45,
            hedges: 1.0,
            turbines: 0.9,
            villages: 0.45,
            brick: 1.0,
            timber: 0.0,
            green: srgb(0.33, 0.50, 0.18),
            dry: srgb(0.44, 0.53, 0.25),
            crops: [srgb(0.36, 0.52, 0.18), RAPE, srgb(0.42, 0.55, 0.21), srgb(0.72, 0.66, 0.34), srgb(0.31, 0.47, 0.18)],
            ..plain()
        },
    },
    Region {
        name: "HAMBURG",
        from: 27.0,
        look: || Country { rolling: 4.0, ridge: 0.0, wood: 0.63, fir: 0.1, fields: 0.3, hedges: 0.4, turbines: 0.25, villages: 0.0, town: 1.0, brick: 0.7, timber: 0.0, green: srgb(0.33, 0.47, 0.19), ..plain() },
    },
    Region {
        name: "LÜNEBURGER HEIDE",
        from: 37.0,
        look: || Country {
            rolling: 20.0,
            ridge: 0.0,
            wood: 0.50,
            fir: 0.62,
            fields: 0.25,
            hedges: 0.0,
            heather: 1.0,
            turbines: 0.1,
            villages: 0.3,
            brick: 1.0,
            timber: 0.35,
            green: srgb(0.42, 0.45, 0.24),
            dry: srgb(0.62, 0.55, 0.38),
            crops: [srgb(0.62, 0.56, 0.34), srgb(0.50, 0.42, 0.30), srgb(0.45, 0.48, 0.24), srgb(0.36, 0.46, 0.22), srgb(0.58, 0.52, 0.30)],
            ..plain()
        },
    },
    Region {
        name: "HANNOVERSCHE BÖRDE",
        from: 55.0,
        look: || Country {
            rolling: 7.0,
            ridge: 12.0,
            wood: 0.72,
            fields: 1.0,
            hedges: 0.0,
            turbines: 1.0,
            villages: 0.7,
            town: 0.12,
            brick: 0.85,
            crops: [srgb(0.80, 0.69, 0.34), srgb(0.77, 0.65, 0.30), srgb(0.33, 0.47, 0.17), srgb(0.83, 0.73, 0.40), srgb(0.52, 0.41, 0.28)],
            ..plain()
        },
    },
    Region {
        name: "LEINEBERGLAND",
        from: 69.0,
        look: || Country {
            rolling: 62.0,
            ridge: 110.0,
            wood: 0.52,
            fir: 0.3,
            timber: 0.7,
            villages: 0.65,
            crops: [RAPE, srgb(0.76, 0.66, 0.34), srgb(0.42, 0.52, 0.20), srgb(0.50, 0.40, 0.28), srgb(0.36, 0.47, 0.20)],
            ..plain()
        },
    },
    Region {
        name: "KASSELER BERGE",
        from: 90.0,
        look: || Country { rolling: 95.0, ridge: 230.0, wood: 0.45, fir: 0.42, fields: 0.6, turbines: 0.15, villages: 0.4, timber: 0.9, green: srgb(0.34, 0.44, 0.19), dark: srgb(0.17, 0.24, 0.13), ..plain() },
    },
    Region {
        name: "RHÖN",
        from: 104.0,
        look: || Country {
            rolling: 80.0,
            ridge: 260.0,
            wood: 0.53,
            fir: 0.62,
            fields: 0.7,
            cows: 0.3,
            turbines: 0.05,
            villages: 0.5,
            timber: 0.3,
            green: srgb(0.42, 0.53, 0.21),
            dry: srgb(0.56, 0.58, 0.29),
            crops: [srgb(0.46, 0.56, 0.22), srgb(0.52, 0.58, 0.26), srgb(0.40, 0.52, 0.22), srgb(0.60, 0.60, 0.30), srgb(0.70, 0.63, 0.34)],
            ..plain()
        },
    },
    Region {
        name: "MAINFRANKEN",
        from: 124.0,
        look: || Country {
            rolling: 58.0,
            ridge: 60.0,
            wood: 0.63,
            fir: 0.15,
            vines: 0.65,
            hedges: 0.2,
            turbines: 0.4,
            villages: 0.8,
            timber: 0.55,
            green: srgb(0.47, 0.48, 0.23),
            dry: srgb(0.66, 0.58, 0.36),
            crops: [srgb(0.80, 0.68, 0.36), srgb(0.72, 0.58, 0.36), srgb(0.60, 0.48, 0.32), srgb(0.50, 0.52, 0.24), srgb(0.83, 0.74, 0.42)],
            ..plain()
        },
    },
    Region {
        name: "HOHENLOHE",
        from: 143.0,
        look: || Country { rolling: 45.0, ridge: 45.0, wood: 0.57, fir: 0.3, vines: 0.35, orchards: 0.3, villages: 0.8, timber: 0.8, turbines: 0.3, ..plain() },
    },
    Region {
        name: "STUTTGART",
        from: 157.0,
        look: || Country { rolling: 72.0, ridge: 130.0, wood: 0.54, fir: 0.25, fields: 0.5, vines: 0.45, orchards: 0.3, turbines: 0.0, villages: 0.3, town: 0.85, timber: 0.3, ..plain() },
    },
    Region {
        name: "SCHWARZWALD",
        from: 170.0,
        look: || Country {
            rolling: 85.0,
            ridge: 320.0,
            wood: 0.41,
            fir: 0.95,
            fields: 0.35,
            cows: 0.3,
            turbines: 0.05,
            villages: 0.3,
            timber: 0.5,
            green: srgb(0.33, 0.46, 0.18),
            dry: srgb(0.45, 0.50, 0.25),
            dark: srgb(0.10, 0.17, 0.10),
            crops: [srgb(0.38, 0.51, 0.20), srgb(0.44, 0.54, 0.22), srgb(0.34, 0.48, 0.19), srgb(0.52, 0.56, 0.26), srgb(0.40, 0.50, 0.20)],
            ..plain()
        },
    },
    Region {
        name: "HEGAU",
        from: 187.0,
        look: || Country { rolling: 34.0, ridge: 25.0, wood: 0.58, fir: 0.45, orchards: 0.5, cows: 0.2, turbines: 0.0, villages: 0.7, timber: 0.3, green: srgb(0.38, 0.51, 0.19), ..plain() },
    },
    Region {
        name: "BODENSEE",
        from: 198.5,
        look: || Country { rolling: 14.0, ridge: 0.0, wood: 0.62, fir: 0.2, orchards: 0.8, vines: 0.35, cows: 0.1, turbines: 0.0, villages: 0.8, timber: 0.35, green: srgb(0.36, 0.52, 0.18), dry: srgb(0.46, 0.54, 0.24), ..plain() },
    },
];

/// Over how many km either side of its border a region mixes with the next.
const BLEND: f64 = 1.3;

/// The region `km` lies in.
pub fn region(km: f64) -> usize {
    REGIONS.partition_point(|r| r.from <= km).max(1) - 1
}

/// What the land is like there.
pub fn country(km: f64) -> Country {
    let i = region(km);
    let look = |i: usize| (REGIONS[i].look)();
    // Nearer to the border behind or to the one ahead?
    let into = km - REGIONS[i].from;
    let left = REGIONS.get(i + 1).map_or(f64::MAX, |r| r.from - km);
    if into < BLEND {
        look(i - 1).mix(&look(i), smooth(0.5 + 0.5 * (into / BLEND) as f32))
    } else if left < BLEND {
        look(i).mix(&look(i + 1), smooth(0.5 - 0.5 * (left / BLEND) as f32))
    } else {
        look(i)
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

impl Country {
    fn mix(&self, b: &Self, f: f32) -> Self {
        let m = |x: f32, y: f32| x + (y - x) * f;
        let mut crops = self.crops;
        for (c, d) in crops.iter_mut().zip(b.crops) {
            *c = c.lerp(d, f);
        }
        Self {
            rolling: m(self.rolling, b.rolling),
            ridge: m(self.ridge, b.ridge),
            wood: m(self.wood, b.wood),
            fir: m(self.fir, b.fir),
            fields: m(self.fields, b.fields),
            vines: m(self.vines, b.vines),
            orchards: m(self.orchards, b.orchards),
            cows: m(self.cows, b.cows),
            hedges: m(self.hedges, b.hedges),
            heather: m(self.heather, b.heather),
            turbines: m(self.turbines, b.turbines),
            villages: m(self.villages, b.villages),
            town: m(self.town, b.town),
            brick: m(self.brick, b.brick),
            timber: m(self.timber, b.timber),
            green: self.green.lerp(b.green, f),
            dry: self.dry.lerp(b.dry, f),
            dark: self.dark.lerp(b.dark, f),
            crops,
        }
    }

    /// What grows on a field, by the numbers it was given: 0 to 1 each.
    pub fn crop(&self, r: f32, s: f32) -> Vec3 {
        self.crops[(r * 4.99) as usize] * (0.9 + 0.2 * s)
    }

    /// What is special about a field, if anything.
    pub fn growing(&self, s: f32) -> Growing {
        // The last number again, stirred.
        let s = (s * 97.0).fract();
        if s < self.vines {
            Growing::Vines
        } else if s < self.vines + self.orchards {
            Growing::Fruit
        } else if s < self.vines + self.orchards + self.cows {
            Growing::Cows
        } else {
            Growing::Corn
        }
    }

    /// A house as they are built there.
    pub fn house(&self, shape: &mut Shape, at: Transform, size: Vec3, seed: u32) {
        let r = |k: i32| hash(k, 9, seed);
        let (red, dark) = (srgb(0.55, 0.23, 0.15), srgb(0.27, 0.25, 0.25));
        if r(0) < self.brick {
            let wall = srgb(0.56, 0.27, 0.20).lerp(srgb(0.66, 0.38, 0.27), r(1));
            landmarks::house_of(shape, at, size, wall, if r(2) < 0.5 { red } else { dark });
        } else if r(0) < self.brick + self.timber {
            let wall = srgb(0.93, 0.91, 0.84);
            let wood = [srgb(0.22, 0.14, 0.09), srgb(0.38, 0.17, 0.11)][(r(1) * 1.99) as usize];
            landmarks::house_of(shape, at, size, wall, red.lerp(srgb(0.40, 0.22, 0.17), r(2)));
            let (w, h, d) = (size.x, size.y, size.z);
            for side in [-1.0f32, 1.0] {
                let face = at * Transform::from_xyz(0.0, 0.0, side * (d / 2.0 + 0.03));
                for y in [0.15, h * 0.5, h - 0.4] {
                    shape.cuboid(face * Transform::from_xyz(0.0, y, 0.0), Vec3::new(w, 0.22, 0.08), wood);
                }
                let n = (w / 2.6) as i32;
                for k in 0..=n {
                    let x = (k as f32 / n as f32 - 0.5) * (w - 0.2);
                    shape.cuboid(face * Transform::from_xyz(x, h / 2.0, 0.0), Vec3::new(0.2, h, 0.08), wood);
                }
                for x in [-1.0f32, 1.0] {
                    let brace = face * Transform::from_xyz(x * (w / 2.0 - 0.9), h * 0.25, 0.0) * Transform::from_rotation(Quat::from_rotation_z(x * 0.62));
                    shape.cuboid(brace, Vec3::new(0.18, h * 0.52, 0.07), wood);
                }
                // The gable end.
                let end = at * Transform::from_xyz(side * (w / 2.0 + 0.03), 0.0, 0.0);
                for (y, long) in [(h * 0.5, d), (h, d), (h + d * 0.2, d * 0.52)] {
                    shape.cuboid(end * Transform::from_xyz(0.0, y, 0.0), Vec3::new(0.08, 0.2, long), wood);
                }
                for z in [-0.5f32, -0.17, 0.17, 0.5] {
                    shape.cuboid(end * Transform::from_xyz(0.0, h / 2.0, z * (d - 0.2)), Vec3::new(0.08, h, 0.2), wood);
                }
            }
        } else {
            landmarks::house(shape, at, size, seed);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Growing {
    Corn,
    Vines,
    Fruit,
    Cows,
}

/// A cow, black and white, grazing or not.
pub fn cow(shape: &mut Shape, at: Transform, seed: u32) {
    let r = |k: i32| hash(k, 14, seed);
    let (white, black) = (srgb(0.90, 0.88, 0.84), srgb(0.08, 0.07, 0.07));
    let mut put = |x: f32, y: f32, z: f32, size: Vec3, color: Vec3| shape.cuboid(at * Transform::from_xyz(x, y, z), size, color);
    put(0.0, 1.05, 0.0, Vec3::new(0.68, 0.72, 0.85), black);
    put(0.0, 1.05, 0.68, Vec3::new(0.66, 0.70, 0.55), white);
    put(0.0, 1.07, -0.65, Vec3::new(0.62, 0.66, 0.50), if r(0) > 0.5 { white } else { black });
    let head = if r(1) > 0.4 { 0.35 } else { 1.30 };
    put(0.0, (head + 1.2) / 2.0, -0.98, Vec3::new(0.30, 0.34 + (1.2f32 - head).abs() * 0.7, 0.34), black);
    put(0.0, head, -1.22, Vec3::new(0.28, 0.32, 0.52), if r(2) > 0.5 { white } else { black });
    for (x, z) in [(-0.24, -0.72), (0.24, -0.72), (-0.24, 0.80), (0.24, 0.80)] {
        put(x, 0.36, z, Vec3::new(0.13, 0.74, 0.14), white);
    }
}

/// A block of flats or offices, standing on `at`.
pub fn block(shape: &mut Shape, at: Transform, size: Vec3, brick: f32, seed: u32) {
    let r = |k: i32| hash(k, 15, seed);
    let wall = if r(0) < brick { srgb(0.55, 0.30, 0.23) } else { [srgb(0.80, 0.78, 0.73), srgb(0.68, 0.70, 0.72), srgb(0.86, 0.80, 0.68), srgb(0.60, 0.58, 0.55)][(r(1) * 3.99) as usize] };
    let glass = srgb(0.17, 0.22, 0.28);
    shape.cuboid(at * Transform::from_xyz(0.0, size.y / 2.0 - 2.0, 0.0), size + Vec3::Y * 4.0, wall);
    let floors = (size.y / 3.1) as i32;
    for floor in 0..floors {
        let y = (floor as f32 + 0.55) * size.y / floors as f32;
        shape.cuboid(at * Transform::from_xyz(0.0, y, 0.0), Vec3::new(size.x * 0.94, 1.35, size.z + 0.08), glass);
        shape.cuboid(at * Transform::from_xyz(0.0, y, 0.0), Vec3::new(size.x + 0.08, 1.35, size.z * 0.90), glass);
    }
    shape.cuboid(at * Transform::from_xyz(size.x * 0.2 * (r(2) - 0.5), size.y + 1.0, 0.0), Vec3::new(size.x * 0.3, 2.4, size.z * 0.4), wall * 0.8);
}

/// Where a pylon's six wires hang, from its foot: aside and up.
const WIRES: [(f32, f32); 6] = [(-7.5, 33.0), (7.5, 33.0), (-10.5, 25.5), (10.5, 25.5), (-4.5, 25.5), (4.5, 25.5)];

/// A pylon of a power line running along `turn`'s −z.
pub fn pylon(shape: &mut Shape, foot: Vec3, turn: Quat) {
    let at = Transform::from_translation(foot).with_rotation(turn);
    let steel = srgb(0.52, 0.56, 0.55);
    for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let (from, to) = (Vec3::new(x * 2.9, -1.0, z * 2.9), Vec3::new(x * 0.7, 26.0, z * 0.7));
        let lean = Quat::from_rotation_arc(Vec3::Y, (to - from).normalize());
        shape.cuboid(at * Transform::from_translation((from + to) / 2.0).with_rotation(lean), Vec3::new(0.26, from.distance(to), 0.26), steel);
    }
    shape.cuboid(at * Transform::from_xyz(0.0, 31.5, 0.0), Vec3::new(1.0, 12.0, 1.0), steel);
    for (y, wide) in [(6.0, 4.9), (12.0, 3.9), (18.0, 2.9)] {
        for side in [-1.0f32, 1.0] {
            shape.cuboid(at * Transform::from_xyz(0.0, y, side * wide / 2.0), Vec3::new(wide, 0.16, 0.16), steel);
            shape.cuboid(at * Transform::from_xyz(side * wide / 2.0, y, 0.0), Vec3::new(0.16, 0.16, wide), steel);
        }
    }
    shape.cuboid(at * Transform::from_xyz(0.0, 34.6, 0.0), Vec3::new(15.6, 0.5, 0.6), steel);
    shape.cuboid(at * Transform::from_xyz(0.0, 27.1, 0.0), Vec3::new(21.6, 0.5, 0.6), steel);
}

/// The wires from one pylon to the next, hanging.
pub fn wires(shape: &mut Shape, a: Vec3, b: Vec3, turn: Quat) {
    const PARTS: usize = 7;
    for (x, y) in WIRES {
        let hook = turn * Vec3::X * x + Vec3::Y * y;
        let p = |i: usize| {
            let f = i as f32 / PARTS as f32;
            a.lerp(b, f) + hook - Vec3::Y * 26.0 * f * (1.0 - f)
        };
        for i in 0..PARTS {
            let (p, q) = (p(i), p(i + 1));
            let along = Transform::from_translation((p + q) / 2.0).looking_to(q - p, Vec3::Y);
            shape.cuboid(along, Vec3::new(0.07, 0.07, p.distance(q)), srgb(0.13, 0.13, 0.14));
        }
    }
}

/// A round bale of straw.
pub fn bale(shape: &mut Shape, at: Vec3, turn: f32) {
    let lying = Quat::from_rotation_y(turn) * Quat::from_rotation_z(-FRAC_PI_2);
    shape.round(Transform::from_translation(at + Vec3::Y * 0.75).with_rotation(lying), 0.75, 0.75, 1.3, 12, srgb(0.80, 0.68, 0.36));
}

/// A row of vines from one post to the next.
pub fn vine(shape: &mut Shape, a: Vec3, b: Vec3, tint: f32) {
    let across = (b - a).cross(Vec3::Y).normalize_or(Vec3::X) * 0.32;
    let up = Vec3::Y * 1.75;
    let low = Vec3::Y * 0.35;
    let (side, top) = (srgb(0.25, 0.40, 0.13) * tint, srgb(0.42, 0.55, 0.18) * tint);
    shape.quad([a + across + low, b + across + low, b + across * 0.6 + up, a + across * 0.6 + up], side);
    shape.quad([b - across + low, a - across + low, a - across * 0.6 + up, b - across * 0.6 + up], side);
    shape.quad([a + across * 0.6 + up, b + across * 0.6 + up, b - across * 0.6 + up, a - across * 0.6 + up], top);
}

/// A direction by chance.
pub fn any(r: f32) -> Quat {
    Quat::from_rotation_y(r * TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No borders to be seen: the land changes a little at a time.
    #[test]
    fn regions_blend() {
        assert!(REGIONS.windows(2).all(|r| r[1].from - r[0].from > 2.0 * BLEND));
        let mut before = country(-5.0);
        for i in 0..4200 {
            let now = country(-5.0 + i as f64 * 0.05);
            assert!((now.rolling - before.rolling).abs() < 5.0 && (now.wood - before.wood).abs() < 0.02 && now.green.distance(before.green) < 0.02, "a jump at step {i}");
            before = now;
        }
    }
}
